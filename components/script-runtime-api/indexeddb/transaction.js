// IDBTransaction (https://w3c.github.io/IndexedDB/#transaction) and its
// lifecycle: the active flag, the request list, delivering each result in a
// task, autocommit at the microtask checkpoint, commit and abort.
//
// A request's operation runs against the service as soon as its transaction
// has started, in request order; its result waits in the request list and is
// delivered by its own task. Abort drops every write (the service keeps them
// in the transaction until commit), so running early is not observable.
(function() {
  'use strict';
  var idb = globalThis.__idbPrivate;
  var call = idb.call, dom = idb.dom;
  var NativeString = String, create = Object.create;
  var WeakMapCtor = WeakMap, weakGet = WeakMap.prototype.get, weakSet = WeakMap.prototype.set;

  var txns = new WeakMapCtor();
  var txnState = idb.brandCheck(txns, 'IDBTransaction');
  var byId = create(null);   // 'handle:txn' -> IDBTransaction
  var cleanupList = [];      // created since the last microtask checkpoint

  function IDBTransaction() { idb.illegal(); }
  var proto = idb.defineInterface('IDBTransaction', IDBTransaction, null);

  function make(db, dbs, id, mode, scope, durability) {
    var txn = create(proto);
    call(EventTarget, txn);
    call(weakSet, txns, txn, {
      db: db, dbs: dbs, id: id, mode: mode, scope: scope, durability: durability,
      state: 'active', started: false, finished: false, commitRequested: false,
      requests: [], error: null, stores: create(null), openRequest: null, snapshot: null
    });
    byId[dbs.handle + ':' + id] = txn;
    return txn;
  }
  function stateOf(txn) { return call(weakGet, txns, txn); }

  idb.beginTransaction = function(db, dbs, mode, scope, durability) {
    var ids = [];
    for (var i = 0; i < scope.length; i++) ids[i] = scope[i].id;
    var reply = idb.sendRaw({ op: 'begin', db: dbs.handle, conn: dbs.conn, stores: ids, readwrite: mode === 'readwrite' });
    if (reply.err !== undefined) { idb.events(reply); throw idb.failure(reply); }
    var txn = make(db, dbs, reply.ok, mode, scope, durability);
    deactivateAtCheckpoint(txn);
    idb.events(reply);
    return txn;
  };

  // The upgrade transaction of an open request. It starts inactive; the
  // upgradeneeded dispatch is its active period.
  idb.upgradeTransaction = function(db, dbs, id, request) {
    var txn = make(db, dbs, id, 'versionchange', dbs.stores, 'default');
    var t = stateOf(txn);
    t.state = 'inactive'; t.started = true; t.openRequest = request;
    var snapshot = [];
    for (var i = 0; i < dbs.stores.length; i++) {
      var meta = dbs.stores[i], indexes = [];
      for (var j = 0; j < meta.indexes.length; j++) indexes[j] = { meta: meta.indexes[j], name: meta.indexes[j].name };
      snapshot[i] = { meta: meta, name: meta.name, indexes: indexes, list: meta.indexes };
    }
    t.snapshot = snapshot;
    return txn;
  };
  idb.runUpgrade = function(txn, request, oldVersion, newVersion) {
    var t = stateOf(txn);
    if (t.finished) return;
    t.state = 'active';
    var out = idb.fire(request, idb.versionEvent('upgradeneeded', oldVersion, newVersion));
    deactivateAtCheckpoint(txn);
    if (out.threw) abort(txn, dom('AbortError', 'An upgradeneeded listener threw.'));
  };

  idb.startTransaction = function(handle, id) {
    var txn = byId[handle + ':' + id];
    if (!txn) return;
    stateOf(txn).started = true;
    execute(txn);
    checkCommit(txn);
  };

  // Queue a request: its operation `run` returns the service's result, and
  // `convert` turns that into the request's result at delivery.
  idb.addRequest = function(txn, request, run, convert) {
    var t = stateOf(txn);
    t.requests[t.requests.length] = { request: request, run: run, convert: convert, executed: false, cancelled: false };
    if (t.started) execute(txn);
    return request;
  };
  // A cursor's request goes back on the list for each iteration.
  idb.reopenRequest = function(request) {
    var r = idb.requestOf(request);
    r.done = false; r.result = undefined; r.error = null;
  };

  function execute(txn) {
    var t = stateOf(txn);
    for (var i = 0; i < t.requests.length; i++) {
      var rec = t.requests[i];
      if (rec.executed) continue;
      if (t.finished) return;
      rec.executed = true;
      try { rec.reply = { ok: rec.run() }; } catch (error) { rec.reply = { error: error }; }
      deliverLater(txn, rec);
    }
  }
  function deliverLater(txn, rec) { idb.queueTask(function() { deliver(txn, rec); }); }

  function deliver(txn, rec) {
    if (rec.cancelled) return;
    var t = stateOf(txn);
    // A failed request of a committing transaction aborts it instead.
    if (rec.reply.error && t.state === 'committing') { abort(txn, rec.reply.error); return; }
    var at = t.requests.indexOf(rec);
    if (at !== -1) t.requests.splice(at, 1);
    var r = idb.requestOf(rec.request);
    var failed = rec.reply.error, value;
    if (!failed) {
      try { value = rec.convert ? rec.convert(rec.reply.ok) : rec.reply.ok === null ? undefined : rec.reply.ok; } catch (error) { failed = error; }
    }
    r.done = true;
    if (t.state === 'inactive') t.state = 'active';
    var out;
    if (failed) {
      r.result = undefined; r.error = failed;
      out = idb.fire(rec.request, idb.makeEvent('error', true, true), [txn, t.db]);
    } else {
      r.result = value; r.error = null;
      out = idb.fire(rec.request, idb.makeEvent('success', false, false), [txn, t.db]);
    }
    // Only now put the delivering transaction on the cleanup list. It
    // stays active across the listeners' checkpoints; transactions created
    // inside them are cleaned up separately as each listener returns.
    deactivateAtCheckpoint(txn);
    // A transaction that commit() or abort() moved on is past these checks.
    if (t.state !== 'active') return;
    if (out.threw) abort(txn, dom('AbortError', 'A request listener threw.'));
    else if (failed && !out.canceled) abort(txn, failed);
  }

  // Autocommit, or an explicit commit() whose requests have all delivered.
  function checkCommit(txn) {
    var t = stateOf(txn);
    if (t.finished || !t.started || t.requests.length) return;
    if (t.doomed) { if (t.state !== 'active') abort(txn, t.doomed); return; }
    if (t.state === 'inactive' || (t.commitRequested && t.state === 'committing')) commit(txn);
  }
  function deactivateAtCheckpoint(txn) {
    cleanupList[cleanupList.length] = txn;
    idb.markCheckpoint();
  }
  idb.checkCommit = checkCommit;

  function commit(txn) {
    var t = stateOf(txn);
    t.state = 'committing';
    var reply = idb.sendRaw({ op: 'finish', db: t.dbs.handle, txn: t.id, commit: true });
    if (reply.err !== undefined) {
      abort(txn, idb.failure(reply));
      idb.events(reply);
      return;
    }
    t.finished = true; t.state = 'finished';
    delete byId[t.dbs.handle + ':' + t.id];
    idb.queueTask(function() {
      // The connection stops running the upgrade as the transaction is
      // reported finished; the open request keeps it through the event.
      if (t.dbs.upgrade === txn) t.dbs.upgrade = null;
      idb.fire(txn, idb.makeEvent('complete', false, false), [t.db]);
      if (t.openRequest) idb.requestOf(t.openRequest).transaction = null;
    });
    idb.events(reply);
  }

  function abort(txn, error) {
    var t = stateOf(txn);
    if (t.finished) return;
    t.finished = true; t.state = 'finished';
    delete byId[t.dbs.handle + ':' + t.id];
    if (error) t.error = error;
    if (t.snapshot) revertUpgrade(t);
    var pending = t.requests;
    t.requests = [];
    for (var i = 0; i < pending.length; i++) {
      pending[i].cancelled = true;
      abortRequestLater(txn, t, pending[i].request);
    }
    var reply = idb.sendRaw({ op: 'finish', db: t.dbs.handle, txn: t.id, commit: false });
    idb.queueTask(function() {
      if (t.dbs.upgrade === txn) t.dbs.upgrade = null;
      idb.fire(txn, idb.makeEvent('abort', true, false), [t.db]);
      if (t.openRequest) idb.requestOf(t.openRequest).transaction = null;
    });
    idb.events(reply);
  }
  idb.abortTransaction = abort;
  function abortRequestLater(txn, t, request) {
    var r = idb.requestOf(request);
    r.done = true; r.result = undefined; r.error = dom('AbortError', 'The transaction was aborted.');
    idb.queueTask(function() { idb.fire(request, idb.makeEvent('error', true, true), [txn, t.db]); });
  }

  // An aborted upgrade leaves the connection as it was: its version, its
  // stores and their names, and each store's indexes.
  function revertUpgrade(t) {
    var dbs = t.dbs, snapshot = t.snapshot, kept = [], original = create(null);
    for (var i = 0; i < snapshot.length; i++) original['$' + snapshot[i].meta.id] = true;
    // A store this upgrade created is gone, and left with no indexes.
    var made = t.created || [];
    for (var c = 0; c < made.length; c++) {
      if (original['$' + made[c].id]) continue;
      idb.removeStore(dbs, made[c]);
      made[c].indexes = [];
    }
    for (var s = 0; s < snapshot.length; s++) {
      var entry = snapshot[s], meta = entry.meta, keepIndexes = create(null);
      meta.name = entry.name; meta.deleted = false;
      for (var j = 0; j < entry.indexes.length; j++) {
        var index = entry.indexes[j].meta;
        index.name = entry.indexes[j].name; index.deleted = false;
        keepIndexes['$' + index.id] = true;
      }
      for (var k = 0; k < meta.indexes.length; k++) {
        if (!keepIndexes['$' + meta.indexes[k].id]) meta.indexes[k].deleted = true;
      }
      var restored = [];
      for (var x = 0; x < entry.indexes.length; x++) restored[x] = entry.indexes[x].meta;
      meta.indexes = restored;
      kept[s] = meta;
    }
    dbs.stores = kept;
    dbs.version = dbs.oldVersion;
    dbs.closePending = true;
  }

  globalThis.__idbCleanup = function() {
    var steps = idb.checkpointSteps;
    idb.checkpointSteps = [];
    for (var s = 0; s < steps.length; s++) steps[s]();
    var list = cleanupList;
    cleanupList = [];
    for (var i = 0; i < list.length; i++) {
      var t = stateOf(list[i]);
      if (t.state === 'active') t.state = 'inactive';
      checkCommit(list[i]);
    }
  };

  // ---- the interface ----
  idb.getter(proto, 'objectStoreNames', function() {
    var t = txnState(this, 'objectStoreNames');
    return idb.makeStringList(idb.sortedNames(t.mode === 'versionchange' ? t.dbs.stores : t.scope));
  });
  idb.getter(proto, 'mode', function() { return txnState(this, 'mode').mode; });
  idb.getter(proto, 'durability', function() { return txnState(this, 'durability').durability; });
  idb.getter(proto, 'db', function() { return txnState(this, 'db').db; });
  idb.getter(proto, 'error', function() { return txnState(this, 'error').error; });
  idb.method(proto, 'objectStore', 1, function objectStore(name) {
    var t = txnState(this, 'objectStore');
    idb.requireArgs(arguments, 1, 'IDBTransaction.objectStore');
    name = NativeString(name);
    if (t.finished) throw dom('InvalidStateError', 'The transaction has finished.');
    var meta = idb.findByName(t.mode === 'versionchange' ? t.dbs.stores : t.scope, name);
    if (!meta || meta.deleted) throw dom('NotFoundError', "No objectStore named '" + name + "' in this transaction.");
    return idb.storeFor(this, meta);
  });
  idb.method(proto, 'commit', 0, function commitMethod() {
    var t = txnState(this, 'commit');
    if (t.state !== 'active') throw dom('InvalidStateError', 'The transaction is not active.');
    t.commitRequested = true;
    t.state = 'committing';
    checkCommit(this);
  });
  idb.method(proto, 'abort', 0, function abortMethod() {
    var t = txnState(this, 'abort');
    if (t.finished || t.state === 'committing') throw dom('InvalidStateError', 'The transaction has finished or is committing.');
    t.state = 'inactive';
    abort(this, null);
  });
  idb.handlerAttribute(proto, 'abort', txnState);
  idb.handlerAttribute(proto, 'complete', txnState);
  idb.handlerAttribute(proto, 'error', txnState);

  idb.txnOf = stateOf;
  idb.txnId = function(txn) { return stateOf(txn).id; };
  idb.isActive = function(txn) { return stateOf(txn).state === 'active'; };
  idb.isFinished = function(txn) { return stateOf(txn).finished; };
  idb.noteCreatedStore = function(txn, meta) {
    var t = stateOf(txn);
    if (!t.created) t.created = [];
    t.created[t.created.length] = meta;
  };
  idb.noteDeletedStore = function() {};
})();
