// IDBCursor, IDBCursorWithValue (https://w3c.github.io/IndexedDB/#cursor-interface)
// and IDBRecord. A cursor keeps its position as encoded keys; each step is a
// stateless seek from there, so writes between steps are seen.
(function() {
  'use strict';
  var idb = globalThis.__idbPrivate;
  var call = idb.call, dom = idb.dom, create = Object.create;
  var NativeTypeError = TypeError;
  var WeakMapCtor = WeakMap, weakSet = WeakMap.prototype.set;

  var cursors = new WeakMapCtor();
  var cursorState = idb.brandCheck(cursors, 'IDBCursor');
  function IDBCursor() { idb.illegal(); }
  var cursorProto = idb.defineInterface('IDBCursor', IDBCursor, null);
  Object.setPrototypeOf(cursorProto, Object.prototype);
  Object.setPrototypeOf(IDBCursor, Function.prototype);
  function IDBCursorWithValue() { idb.illegal(); }
  var valueProto = idb.defineInterface('IDBCursorWithValue', IDBCursorWithValue, IDBCursor);
  function withValue(value, what) {
    var c = cursorState(value, what);
    if (c.keyOnly) throw new NativeTypeError('IDBCursorWithValue.' + what + ': Illegal invocation');
    return c;
  }

  idb.openCursor = function(source, t, query, direction, keyOnly) {
    var range = idb.toRange(query, false);
    var cursor = create(keyOnly ? cursorProto : valueProto);
    var c = {
      cursor: cursor, source: source, txn: source.txn, direction: direction, range: idb.wireRange(range),
      keyOnly: keyOnly, position: null, objectStorePosition: null, key: null, primaryKey: null,
      value: undefined, gotValue: false, request: null, keyCache: undefined, primaryCache: undefined
    };
    call(weakSet, cursors, cursor, c);
    c.request = idb.makeRequest(source.handle, source.txn, false);
    iterate(c, t, null, null, 1);
    return c.request;
  };

  function iterate(c, t, target, targetPrimary, count) {
    var command = idb.sourceCommand(c.source, t, 'cursor');
    command.range = c.range; command.dir = c.direction; command.values = !c.keyOnly;
    command.posKey = c.position; command.posPrimary = c.objectStorePosition;
    command.target = target; command.targetPrimary = targetPrimary; command.count = count;
    idb.addRequest(c.txn, c.request, function() { return idb.send(command); }, function(found) {
      c.keyCache = undefined; c.primaryCache = undefined;
      if (found === null) {
        c.key = null; c.value = undefined;
        if (c.source.kind === 'index') c.objectStorePosition = null;
        return null;
      }
      c.position = found.key; c.objectStorePosition = found.primary;
      c.key = found.key; c.primaryKey = found.primary;
      if (!c.keyOnly) c.value = idb.valueOf(found.value);
      c.gotValue = true;
      return c.cursor;
    });
  }

  function effectiveStore(c) { return c.source.kind === 'index' ? c.source.store.meta : c.source.meta; }
  function stepCheck(c) {
    var t = idb.txnOf(c.txn);
    if (t.state !== 'active') throw dom('TransactionInactiveError', 'The transaction is not active.');
    if (idb.sourceDeleted(c.source)) throw dom('InvalidStateError', "The cursor's source or object store has been deleted.");
    return t;
  }
  function restart(c) {
    c.gotValue = false;
    idb.reopenRequest(c.request);
  }

  idb.getter(cursorProto, 'source', function() { return cursorState(this, 'source').source.handle; });
  idb.getter(cursorProto, 'direction', function() { return cursorState(this, 'direction').direction; });
  idb.getter(cursorProto, 'key', function() {
    var c = cursorState(this, 'key');
    if (c.key === null) return undefined;
    if (c.keyCache === undefined) c.keyCache = { value: idb.fromKey(c.key) };
    return c.keyCache.value;
  });
  idb.getter(cursorProto, 'primaryKey', function() {
    var c = cursorState(this, 'primaryKey');
    if (c.primaryKey === null) return undefined;
    if (c.primaryCache === undefined) c.primaryCache = { value: idb.fromKey(c.primaryKey) };
    return c.primaryCache.value;
  });
  idb.getter(cursorProto, 'request', function() { return cursorState(this, 'request').request; });
  idb.getter(valueProto, 'value', function() { return withValue(this, 'value').value; });

  idb.method(cursorProto, 'advance', 1, function advance(count) {
    var c = cursorState(this, 'advance');
    idb.requireArgs(arguments, 1, 'IDBCursor.advance');
    count = idb.enforceRange(count, 4294967295, 'count');
    if (count === 0) throw new NativeTypeError('IDBCursor.advance: count must be greater than 0.');
    var t = stepCheck(c);
    if (!c.gotValue) throw dom('InvalidStateError', 'The cursor is being iterated or has iterated past its end.');
    restart(c);
    iterate(c, t, null, null, count);
  });
  idb.method(cursorProto, 'continue', 0, function continueMethod(key) {
    var c = cursorState(this, 'continue');
    var t = stepCheck(c);
    if (!c.gotValue) throw dom('InvalidStateError', 'The cursor is being iterated or has iterated past its end.');
    var target = null;
    if (key !== undefined) {
      target = idb.requireKey(key);
      var forward = c.direction === 'next' || c.direction === 'nextunique';
      if (forward ? target <= c.position : target >= c.position) {
        throw dom('DataError', 'The parameter is not past the cursor position.');
      }
    }
    restart(c);
    iterate(c, t, target, null, 1);
  });
  idb.method(cursorProto, 'continuePrimaryKey', 2, function continuePrimaryKey(key, primaryKey) {
    var c = cursorState(this, 'continuePrimaryKey');
    idb.requireArgs(arguments, 2, 'IDBCursor.continuePrimaryKey');
    var t = stepCheck(c);
    if (c.source.kind !== 'index') throw dom('InvalidAccessError', "The cursor's source is not an index.");
    if (c.direction !== 'next' && c.direction !== 'prev') throw dom('InvalidAccessError', "The cursor's direction is not 'next' or 'prev'.");
    if (!c.gotValue) throw dom('InvalidStateError', 'The cursor is being iterated or has iterated past its end.');
    var k = idb.requireKey(key), pk = idb.requireKey(primaryKey);
    var before = c.direction === 'next'
      ? k < c.position || (k === c.position && pk <= c.objectStorePosition)
      : k > c.position || (k === c.position && pk >= c.objectStorePosition);
    if (before) throw dom('DataError', 'The parameters are not past the cursor position.');
    restart(c);
    iterate(c, t, k, pk, 1);
  });

  function writeCheck(c) {
    var t = idb.txnOf(c.txn);
    if (t.state !== 'active') throw dom('TransactionInactiveError', 'The transaction is not active.');
    if (t.mode === 'readonly') throw dom('ReadOnlyError', 'The transaction is read-only.');
    if (idb.sourceDeleted(c.source)) throw dom('InvalidStateError', "The cursor's source or object store has been deleted.");
    if (!c.gotValue) throw dom('InvalidStateError', 'The cursor is being iterated or has iterated past its end.');
    if (c.keyOnly) throw dom('InvalidStateError', 'The cursor is a key cursor.');
    return t;
  }
  idb.method(cursorProto, 'update', 1, function update(value) {
    var c = cursorState(this, 'update');
    idb.requireArgs(arguments, 1, 'IDBCursor.update');
    var t = writeCheck(c), store = effectiveStore(c);
    var record = idb.cloneForStorage(t, value);
    var command = { op: 'put', db: t.dbs.handle, txn: t.id, store: store.id, value: record, add: false };
    if (store.keyPath !== null) {
      var extracted = idb.send({ op: 'prepare', db: t.dbs.handle, txn: t.id, store: store.id, value: record });
      if (extracted !== c.primaryKey) throw dom('DataError', "The effective object store uses in-line keys and the key does not match the cursor's primary key.");
    } else {
      command.key = c.primaryKey;
    }
    return idb.sourceRequest(c.source, command, idb.fromKey, this);
  });
  idb.method(cursorProto, 'delete', 0, function deleteMethod() {
    var c = cursorState(this, 'delete');
    var t = writeCheck(c), store = effectiveStore(c);
    var command = { op: 'remove', db: t.dbs.handle, txn: t.id, store: store.id,
      range: { lo: c.primaryKey, hi: c.primaryKey, loOpen: false, hiOpen: false } };
    return idb.sourceRequest(c.source, command, undefined, this);
  });

  // ---- IDBRecord ----
  var records = new WeakMapCtor();
  var recordState = idb.brandCheck(records, 'IDBRecord');
  function IDBRecord() { idb.illegal(); }
  var recordProto = idb.defineInterface('IDBRecord', IDBRecord, null);
  Object.setPrototypeOf(recordProto, Object.prototype);
  Object.setPrototypeOf(IDBRecord, Function.prototype);
  idb.getter(recordProto, 'key', function() { return recordState(this, 'key').key; });
  idb.getter(recordProto, 'primaryKey', function() { return recordState(this, 'primaryKey').primaryKey; });
  idb.getter(recordProto, 'value', function() { return recordState(this, 'value').value; });
  idb.makeRecord = function(key, primaryKey, value) {
    var record = create(recordProto);
    call(weakSet, records, record, { key: key, primaryKey: primaryKey, value: value });
    return record;
  };
})();
