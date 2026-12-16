// IDBDatabase (https://w3c.github.io/IndexedDB/#database-interface) and the
// router for the service's connection events: versionchange, blocked,
// upgradeneeded, open and delete results, and transaction starts.
(function() {
  'use strict';
  var idb = globalThis.__idbPrivate;
  var call = idb.call, dom = idb.dom, isObject = idb.isObject;
  var NativeTypeError = TypeError, NativeString = String;
  var WeakMapCtor = WeakMap, weakGet = WeakMap.prototype.get, weakSet = WeakMap.prototype.set;
  var arraySort = Array.prototype.sort, arrayPush = Array.prototype.push;
  var SymbolIterator = typeof Symbol === 'function' ? Symbol.iterator : undefined;
  var create = Object.create;

  var dbs = new WeakMapCtor();
  var dbState = idb.brandCheck(dbs, 'IDBDatabase');
  var connections = create(null);   // 'handle:conn' -> IDBDatabase
  var openRequests = create(null);  // request id -> IDBOpenDBRequest
  var nextRequest = 0;

  // A store's schema as the binding mirrors it: {id, name, keyPath, auto,
  // indexes: [{id, name, keyPath, unique, multi}]}.
  function copySchema(stores) {
    var out = [];
    for (var i = 0; i < stores.length; i++) {
      var s = stores[i], indexes = [];
      for (var j = 0; j < s.indexes.length; j++) {
        var x = s.indexes[j];
        indexes[j] = { id: x.id, name: x.name, keyPath: x.keyPath, unique: x.unique, multi: x.multi, deleted: false };
      }
      out[i] = { id: s.id, name: s.name, keyPath: s.keyPath, auto: s.auto, indexes: indexes, deleted: false };
    }
    return out;
  }
  function sortedNames(list) {
    var names = [];
    for (var i = 0; i < list.length; i++) names[i] = list[i].name;
    return call(arraySort, names);
  }
  function findByName(list, name) {
    for (var i = 0; i < list.length; i++) if (list[i].name === name) return list[i];
    return null;
  }

  function IDBDatabase() { idb.illegal(); }
  var proto = idb.defineInterface('IDBDatabase', IDBDatabase, null);
  function makeConnection(handle, conn, name, version, schema) {
    var db = create(proto);
    call(EventTarget, db);
    call(weakSet, dbs, db, {
      handle: handle, conn: conn, name: name, version: version,
      stores: copySchema(schema ? schema.stores : []), closePending: false, upgrade: null
    });
    connections[handle + ':' + conn] = db;
    return db;
  }

  idb.getter(proto, 'name', function() { return dbState(this, 'name').name; });
  idb.getter(proto, 'version', function() { return dbState(this, 'version').version; });
  idb.getter(proto, 'objectStoreNames', function() {
    return idb.makeStringList(sortedNames(dbState(this, 'objectStoreNames').stores));
  });

  function toNames(value) {
    var names = [];
    if (isObject(value) && SymbolIterator && typeof value[SymbolIterator] === 'function') {
      var iterator = value[SymbolIterator](), step;
      while (!(step = iterator.next()).done) call(arrayPush, names, NativeString(step.value));
    } else {
      names[0] = NativeString(value);
    }
    return names;
  }
  idb.toNames = toNames;
  var MODES = { readonly: 1, readwrite: 1, versionchange: 1 };
  var DURABILITY = { 'default': 1, strict: 1, relaxed: 1 };
  idb.method(proto, 'transaction', 1, function transaction(storeNames, mode, options) {
    var s = dbState(this, 'transaction');
    idb.requireArgs(arguments, 1, 'IDBDatabase.transaction');
    var names = toNames(storeNames);
    mode = mode === undefined ? 'readonly' : NativeString(mode);
    if (!MODES[mode]) throw new NativeTypeError("The provided value '" + mode + "' is not a valid IDBTransactionMode.");
    if (options !== undefined && options !== null && !isObject(options)) {
      throw new NativeTypeError('IDBDatabase.transaction: options is not an object.');
    }
    var durability = options && options.durability !== undefined ? NativeString(options.durability) : 'default';
    if (!DURABILITY[durability]) throw new NativeTypeError("The provided value '" + durability + "' is not a valid IDBTransactionDurability.");
    if (s.upgrade && !idb.isFinished(s.upgrade)) throw dom('InvalidStateError', 'A version change transaction is running.');
    if (s.closePending) throw dom('InvalidStateError', 'The database connection is closing.');
    var scope = [], seen = create(null);
    for (var i = 0; i < names.length; i++) {
      if (seen['$' + names[i]]) continue;
      seen['$' + names[i]] = true;
      var meta = findByName(s.stores, names[i]);
      if (!meta) throw dom('NotFoundError', "No objectStore named '" + names[i] + "' in this database.");
      scope[scope.length] = meta;
    }
    if (!scope.length) throw dom('InvalidAccessError', 'The transaction scope is empty.');
    if (mode !== 'readonly' && mode !== 'readwrite') throw new NativeTypeError("The mode '" + mode + "' is not allowed here.");
    return idb.beginTransaction(this, s, mode, scope, durability);
  });

  idb.method(proto, 'close', 0, function close() {
    var s = dbState(this, 'close');
    if (s.closePending) return;
    s.closePending = true;
    delete connections[s.handle + ':' + s.conn];
    idb.send({ op: 'close', db: s.handle, conn: s.conn });
  });

  // createObjectStore and deleteObjectStore run only inside upgradeneeded.
  function upgradeFor(s, what) {
    var txn = s.upgrade;
    if (!txn) throw dom('InvalidStateError', what + ' is only allowed in a version change transaction.');
    if (!idb.isActive(txn)) throw dom('TransactionInactiveError', 'The version change transaction is not active.');
    return txn;
  }
  idb.method(proto, 'createObjectStore', 1, function createObjectStore(name, options) {
    var s = dbState(this, 'createObjectStore');
    idb.requireArgs(arguments, 1, 'IDBDatabase.createObjectStore');
    name = NativeString(name);
    if (options !== undefined && options !== null && !isObject(options)) {
      throw new NativeTypeError('IDBDatabase.createObjectStore: options is not an object.');
    }
    var auto = !!(options && options.autoIncrement);
    var keyPath = options ? options.keyPath : undefined;
    var txn = upgradeFor(s, 'createObjectStore');
    keyPath = keyPath === undefined || keyPath === null ? null : idb.toKeyPath(keyPath);
    var id = idb.send({ op: 'createStore', db: s.handle, txn: idb.txnId(txn), name: name, keyPath: keyPath, auto: auto });
    var meta = { id: id, name: name, keyPath: keyPath, auto: auto, indexes: [], deleted: false };
    s.stores[s.stores.length] = meta;
    idb.noteCreatedStore(txn, meta);
    return idb.storeFor(txn, meta);
  });
  idb.method(proto, 'deleteObjectStore', 1, function deleteObjectStore(name) {
    var s = dbState(this, 'deleteObjectStore');
    idb.requireArgs(arguments, 1, 'IDBDatabase.deleteObjectStore');
    name = NativeString(name);
    var txn = upgradeFor(s, 'deleteObjectStore');
    var meta = findByName(s.stores, name);
    if (!meta) throw dom('NotFoundError', "No objectStore named '" + name + "' in this database.");
    idb.send({ op: 'deleteStore', db: s.handle, txn: idb.txnId(txn), store: meta.id });
    removeStore(s, meta);
    idb.noteDeletedStore(txn, meta);
  });
  function removeStore(s, meta) {
    var kept = [];
    for (var i = 0; i < s.stores.length; i++) if (s.stores[i] !== meta) kept[kept.length] = s.stores[i];
    s.stores = kept;
    meta.deleted = true;
    for (var j = 0; j < meta.indexes.length; j++) meta.indexes[j].deleted = true;
    // A deleted store's handles show no indexes; an abort restores them.
    meta.indexes = [];
  }
  idb.handlerAttribute(proto, 'abort', dbState);
  idb.handlerAttribute(proto, 'close', dbState);
  idb.handlerAttribute(proto, 'error', dbState);
  idb.handlerAttribute(proto, 'versionchange', dbState);

  // ---- service events ----
  function openRequest(req) { return openRequests[req]; }
  function settle(req, result, error) {
    var request = openRequest(req);
    delete openRequests[req];
    var r = idb.requestOf(request);
    r.done = true; r.result = result; r.error = error;
    return request;
  }
  idb.onServiceEvent = function(e) {
    var db = e.db !== undefined && e.conn !== undefined ? connections[e.db + ':' + e.conn] : undefined;
    switch (e.t) {
      case 'versionchange':
        idb.queueTask(function() {
          var s = db && call(weakGet, dbs, db);
          if (s && !s.closePending) idb.fire(db, idb.versionEvent('versionchange', e.old, e['new']));
          // After the listeners' microtasks, which may close the connection.
          idb.atCheckpoint(function() { idb.send({ op: 'ack', db: e.db, conn: e.conn }); });
        });
        return;
      case 'blocked':
        idb.queueTask(function() {
          var request = openRequest(e.req);
          if (request) idb.fire(request, idb.versionEvent('blocked', e.old, e['new']));
        });
        return;
      case 'upgrade': {
        var request = openRequest(e.req);
        var name = idb.requestOf(request).dbName;
        var conn = makeConnection(e.db, e.conn, name, e['new'], e.schema);
        var s = call(weakGet, dbs, conn);
        s.oldVersion = e.old;
        var txn = idb.upgradeTransaction(conn, s, e.txn, request);
        s.upgrade = txn;
        idb.queueTask(function() {
          var r = idb.requestOf(request);
          r.result = conn; r.transaction = txn; r.done = true;
          idb.runUpgrade(txn, request, e.old, e['new']);
        });
        return;
      }
      case 'opened': {
        var existing = connections[e.db + ':' + e.conn];
        var opened = existing || makeConnection(e.db, e.conn, idb.requestOf(openRequest(e.req)).dbName, e.version, e.schema);
        idb.queueTask(function() {
          var request = settle(e.req, opened, null);
          idb.requestOf(request).transaction = null;
          idb.fire(request, idb.makeEvent('success', false, false));
        });
        return;
      }
      case 'deleted':
        idb.queueTask(function() {
          idb.fire(settle(e.req, undefined, null), idb.versionEvent('success', e.old, null));
        });
        return;
      case 'failed':
        idb.queueTask(function() {
          var request = settle(e.req, undefined, dom(e.err, e.err));
          idb.requestOf(request).transaction = null;
          idb.fire(request, idb.makeEvent('error', true, true));
        });
        return;
      case 'started':
        idb.startTransaction(e.db, e.txn);
        return;
    }
  };

  // IDBFactory's open and deleteDatabase.
  idb.openRequest = function(command, name) {
    var request = idb.makeRequest(null, null, true);
    var id = ++nextRequest;
    openRequests[id] = request;
    idb.requestOf(request).dbName = name;
    command.req = id;
    try { idb.send(command); } catch (e) { delete openRequests[id]; throw e; }
    return request;
  };
  idb.dbState = function(db) { return call(weakGet, dbs, db); };
  idb.findByName = findByName;
  idb.sortedNames = sortedNames;
  idb.copySchema = copySchema;
  idb.removeStore = removeStore;
})();
