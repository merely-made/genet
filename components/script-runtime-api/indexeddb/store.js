// IDBObjectStore and IDBIndex (https://w3c.github.io/IndexedDB/#object-store-interface,
// #index-interface). Both are sources: the read operations they share take a
// source state {kind, handle, txn, store, meta}.
(function() {
  'use strict';
  var idb = globalThis.__idbPrivate;
  var call = idb.call, dom = idb.dom, isObject = idb.isObject;
  var NativeTypeError = TypeError, NativeString = String, create = Object.create;
  var isArray = Array.isArray;
  var WeakMapCtor = WeakMap, weakGet = WeakMap.prototype.get, weakSet = WeakMap.prototype.set;
  var SymbolIterator = typeof Symbol === 'function' ? Symbol.iterator : undefined;

  // A borrowed method may survive the iframe that created it. Route
  // through the receiver's private implementation, never the page-visible
  // prototype. Only the dispatch table is agent-shared: the owner's
  // transactions, requests, task queue and storage authority stay local.
  var Core = globalThis.__streamsFetch.core;
  var owners = Core.sharedMap('idb.sourceOwners');
  var storeOps = { kind: 'store', methods: create(null) };
  var indexOps = { kind: 'index', methods: create(null) };
  function operation(proto, key, fn) {
    var ops = proto === storeProto ? storeOps : indexOps;
    ops.methods[key] = fn;
    return function () {
      var owner = Core.get(owners, this);
      if (!owner || owner.kind !== ops.kind) throw new NativeTypeError('Illegal invocation');
      return Core.call(owner.methods[key], this, arguments);
    };
  }
  function method(proto, key, length, fn) {
    idb.method(proto, key, length, operation(proto, key, fn));
  }
  function getter(proto, key, fn) {
    idb.getter(proto, key, operation(proto, 'get ' + key, fn));
  }
  function nameAttribute(proto, get, set) {
    var read = operation(proto, 'get name', get), write = operation(proto, 'set name', set);
    Core.define(write, 'length', { value: 1 });
    Core.define(proto, 'name', { enumerable: true, configurable: true, get: read, set: write });
  }
  var sources = new WeakMapCtor();
  var storeState = idb.brandCheck(sources, 'IDBObjectStore');
  var indexState = idb.brandCheck(sources, 'IDBIndex');

  function IDBObjectStore() { idb.illegal(); }
  var storeProto = idb.defineInterface('IDBObjectStore', IDBObjectStore, null);
  function IDBIndex() { idb.illegal(); }
  var indexProto = idb.defineInterface('IDBIndex', IDBIndex, null);
  // Neither is an EventTarget.
  Object.setPrototypeOf(storeProto, Object.prototype);
  Object.setPrototypeOf(indexProto, Object.prototype);
  Object.setPrototypeOf(IDBObjectStore, Function.prototype);
  Object.setPrototypeOf(IDBIndex, Function.prototype);
  function storeOf(value, what) {
    var s = storeState(value, what);
    if (s.kind !== 'store') throw new NativeTypeError('IDBObjectStore.' + what + ': Illegal invocation');
    return s;
  }
  function indexOf(value, what) {
    var s = indexState(value, what);
    if (s.kind !== 'index') throw new NativeTypeError('IDBIndex.' + what + ': Illegal invocation');
    return s;
  }

  // [SameObject] per transaction: one handle per store.
  idb.storeFor = function(txn, meta) {
    var t = idb.txnOf(txn), key = '$' + meta.id;
    if (t.stores[key]) return t.stores[key];
    var handle = create(storeProto);
    Core.set(owners, handle, storeOps);
    call(weakSet, sources, handle, { kind: 'store', handle: handle, txn: txn, meta: meta, indexes: create(null), keyPath: undefined });
    t.stores[key] = handle;
    return handle;
  };
  function indexFor(store, meta) {
    var key = '$' + meta.id;
    if (store.indexes[key]) return store.indexes[key];
    var handle = create(indexProto);
    Core.set(owners, handle, indexOps);
    call(weakSet, sources, handle, { kind: 'index', handle: handle, txn: store.txn, store: store, meta: meta, keyPath: undefined });
    store.indexes[key] = handle;
    return handle;
  }

  // "Convert a value to a key path": a DOMString or a sequence of them.
  idb.toKeyPath = function(value) {
    if (isObject(value) && SymbolIterator && typeof value[SymbolIterator] === 'function') return idb.toNames(value);
    return NativeString(value);
  };
  function keyPathValue(s) {
    var path = s.meta.keyPath;
    if (!isArray(path)) return path;
    if (s.keyPath === undefined) {
      s.keyPath = [];
      for (var i = 0; i < path.length; i++) s.keyPath[i] = path[i];
    }
    return s.keyPath;
  }

  function sourceDeleted(s) { return s.meta.deleted || (s.kind === 'index' && s.store.meta.deleted); }
  // The checks every request method opens with.
  function usable(s, write) {
    var t = idb.txnOf(s.txn);
    if (sourceDeleted(s)) throw dom('InvalidStateError', 'The object store or index has been deleted.');
    if (t.state !== 'active') throw dom('TransactionInactiveError', 'The transaction is not active.');
    if (write && t.mode === 'readonly') throw dom('ReadOnlyError', 'The transaction is read-only.');
    return t;
  }
  function upgradeOnly(s, t) {
    if (t.mode !== 'versionchange') throw dom('InvalidStateError', 'Only allowed in a version change transaction.');
    if (sourceDeleted(s)) throw dom('InvalidStateError', 'The object store or index has been deleted.');
    if (t.state !== 'active') throw dom('TransactionInactiveError', 'The transaction is not active.');
  }
  function wireRange(range) {
    if (range === null) return null;
    return { lo: range.lower, hi: range.upper, loOpen: range.lowerOpen, hiOpen: range.upperOpen };
  }
  function command(s, t, op) {
    var c = { op: op, db: t.dbs.handle, txn: t.id };
    if (s.kind === 'index') { c.index = s.meta.id; c.store = s.store.meta.id; } else c.store = s.meta.id;
    return c;
  }
  idb.sourceCommand = command;
  idb.wireRange = wireRange;
  idb.sourceDeleted = sourceDeleted;
  function request(s, c, convert, source) {
    var req = idb.makeRequest(source || s.handle, s.txn, false);
    return idb.addRequest(s.txn, req, function() { return idb.send(c); }, convert);
  }
  idb.sourceRequest = request;
  function value(record) { return record === null ? undefined : idb.deserialize(record); }
  function key(encoded) { return encoded === null ? undefined : idb.fromKey(encoded); }
  idb.valueOf = value;

  // StructuredSerializeForStorage, with the transaction inactive meanwhile.
  function clone(t, input) {
    t.state = 'inactive';
    try { return idb.serialize(input); } finally { if (!t.finished && t.state === 'inactive') t.state = 'active'; }
  }
  idb.cloneForStorage = clone;

  function addOrPut(handle, input, keyArg, noOverwrite, what, args) {
    var s = storeOf(handle, what);
    idb.requireArgs(args, 1, 'IDBObjectStore.' + what);
    var t = usable(s, true), meta = s.meta, hasKey = args.length > 1 && keyArg !== undefined;
    if (meta.keyPath !== null && hasKey) throw dom('DataError', 'The object store uses in-line keys and the key parameter was provided.');
    if (meta.keyPath === null && !meta.auto && !hasKey) throw dom('DataError', 'The object store uses out-of-line keys and has no key generator and the key parameter was not provided.');
    var k = hasKey ? idb.requireKey(keyArg) : null;
    var record = clone(t, input);
    var c = command(s, t, 'put');
    c.value = record; c.key = k; c.add = noOverwrite;
    if (meta.keyPath !== null) {
      var check = command(s, t, 'prepare');
      check.value = record;
      idb.send(check);
    }
    return request(s, c, idb.fromKey);
  }
  method(storeProto, 'put', 1, function put(input, key) { return addOrPut(this, input, key, false, 'put', arguments); });
  method(storeProto, 'add', 1, function add(input, key) { return addOrPut(this, input, key, true, 'add', arguments); });
  method(storeProto, 'delete', 1, function deleteRecords(query) {
    var s = storeOf(this, 'delete');
    idb.requireArgs(arguments, 1, 'IDBObjectStore.delete');
    var t = usable(s, true), c = command(s, t, 'remove');
    c.range = wireRange(idb.toRange(query, true));
    return request(s, c);
  });
  method(storeProto, 'clear', 0, function clear() {
    var s = storeOf(this, 'clear'), t = usable(s, true);
    return request(s, command(s, t, 'clear'));
  });

  // ---- shared reads ----
  function getOne(s, query, op, convert, what) {
    var t = usable(s, false), c = command(s, t, op);
    c.range = wireRange(idb.toRange(query, true));
    return request(s, c, convert);
  }
  var DIRECTIONS = { next: 1, nextunique: 1, prev: 1, prevunique: 1 };
  function toDirection(value) {
    var d = value === undefined ? 'next' : NativeString(value);
    if (!DIRECTIONS[d]) throw new NativeTypeError("The provided value '" + d + "' is not a valid IDBCursorDirection.");
    return d;
  }
  idb.toDirection = toDirection;
  function potentiallyRange(input) {
    return idb.isRange(input) || idb.keyLikeType(input);
  }
  // getAll / getAllKeys / getAllRecords: a query and count, or an options
  // dictionary {count, direction, query}.
  function getMany(s, args, kind, what, optionsOnly) {
    var input = args[0], count = 0, direction = 'next', query = input;
    if (!optionsOnly && args.length > 1 && args[1] !== undefined) count = idb.enforceRange(args[1], 4294967295, 'count');
    // undefined and null are an absent query, so a count argument still counts.
    if (optionsOnly || (input !== undefined && input !== null && !potentiallyRange(input))) {
      if (input !== undefined && input !== null && !isObject(input)) {
        throw new NativeTypeError(what + ': The provided value is not of type IDBGetAllOptions.');
      }
      var options = input || {};
      count = options.count === undefined ? 0 : idb.enforceRange(options.count, 4294967295, 'count');
      direction = toDirection(options.direction);
      query = options.query;
    }
    var t = usable(s, false), c = command(s, t, 'getAll');
    c.range = wireRange(idb.toRange(query, false));
    c.count = count; c.dir = direction; c.kind = kind;
    return request(s, c, function(list) {
      var out = [];
      for (var i = 0; i < list.length; i++) {
        var item = list[i];
        idb.append(out, kind === 'values' ? value(item) : kind === 'keys' ? idb.fromKey(item)
          : idb.makeRecord(idb.fromKey(item.key), idb.fromKey(item.primary), value(item.value)));
      }
      return out;
    });
  }
  function count(s, query) {
    var t = usable(s, false), c = command(s, t, 'count');
    c.range = wireRange(idb.toRange(query, false));
    return request(s, c);
  }
  function readers(proto, stateOf, name) {
    method(proto, 'get', 1, function get(query) {
      var s = stateOf(this, 'get');
      idb.requireArgs(arguments, 1, name + '.get');
      return getOne(s, query, 'get', value);
    });
    method(proto, 'getKey', 1, function getKey(query) {
      var s = stateOf(this, 'getKey');
      idb.requireArgs(arguments, 1, name + '.getKey');
      return getOne(s, query, 'getKey', key);
    });
    method(proto, 'getAll', 0, function getAll() { return getMany(stateOf(this, 'getAll'), arguments, 'values', name + '.getAll', false); });
    method(proto, 'getAllKeys', 0, function getAllKeys() { return getMany(stateOf(this, 'getAllKeys'), arguments, 'keys', name + '.getAllKeys', false); });
    method(proto, 'getAllRecords', 0, function getAllRecords() { return getMany(stateOf(this, 'getAllRecords'), arguments, 'records', name + '.getAllRecords', true); });
    method(proto, 'count', 0, function countMethod(query) { return count(stateOf(this, 'count'), query); });
    method(proto, 'openCursor', 0, function openCursor(query, direction) {
      var s = stateOf(this, 'openCursor'), d = toDirection(direction);
      return idb.openCursor(s, usable(s, false), query, d, false);
    });
    method(proto, 'openKeyCursor', 0, function openKeyCursor(query, direction) {
      var s = stateOf(this, 'openKeyCursor'), d = toDirection(direction);
      return idb.openCursor(s, usable(s, false), query, d, true);
    });
  }
  readers(storeProto, storeOf, 'IDBObjectStore');
  readers(indexProto, indexOf, 'IDBIndex');

  // ---- IDBObjectStore attributes and schema ----
  function renameCheck(s, what) {
    var t = idb.txnOf(s.txn);
    if (sourceDeleted(s)) throw dom('InvalidStateError', 'The object store or index has been deleted.');
    if (t.mode !== 'versionchange') throw dom('InvalidStateError', 'Renaming is only allowed in a version change transaction.');
    if (t.state !== 'active') throw dom('TransactionInactiveError', 'The transaction is not active.');
    return t;
  }
  nameAttribute(storeProto,
    function() { return storeOf(this, 'name').meta.name; },
    function(name) {
      var s = storeOf(this, 'name');
      name = NativeString(name);
      var t = renameCheck(s, 'name');
      if (s.meta.name === name) return;
      if (idb.findByName(t.dbs.stores, name)) throw dom('ConstraintError', "An objectStore named '" + name + "' already exists.");
      idb.send({ op: 'renameStore', db: t.dbs.handle, txn: t.id, store: s.meta.id, name: name });
      s.meta.name = name;
    });
  getter(storeProto, 'keyPath', function() { return keyPathValue(storeOf(this, 'keyPath')); });
  getter(storeProto, 'indexNames', function() {
    var s = storeOf(this, 'indexNames');
    return idb.makeStringList(idb.sortedNames(s.meta.indexes));
  });
  getter(storeProto, 'transaction', function() { return storeOf(this, 'transaction').txn; });
  getter(storeProto, 'autoIncrement', function() { return storeOf(this, 'autoIncrement').meta.auto; });
  method(storeProto, 'index', 1, function index(name) {
    var s = storeOf(this, 'index');
    idb.requireArgs(arguments, 1, 'IDBObjectStore.index');
    name = NativeString(name);
    if (s.meta.deleted) throw dom('InvalidStateError', 'The object store has been deleted.');
    if (idb.txnOf(s.txn).finished) throw dom('InvalidStateError', 'The transaction has finished.');
    var meta = idb.findByName(s.meta.indexes, name);
    if (!meta) throw dom('NotFoundError', "No index named '" + name + "' on this objectStore.");
    return indexFor(s, meta);
  });
  method(storeProto, 'createIndex', 2, function createIndex(name, keyPath, options) {
    var s = storeOf(this, 'createIndex');
    idb.requireArgs(arguments, 2, 'IDBObjectStore.createIndex');
    name = NativeString(name);
    keyPath = idb.toKeyPath(keyPath);
    if (options !== undefined && options !== null && !isObject(options)) {
      throw new NativeTypeError('IDBObjectStore.createIndex: options is not an object.');
    }
    var multi = !!(options && options.multiEntry), unique = !!(options && options.unique);
    var t = idb.txnOf(s.txn);
    upgradeOnly(s, t);
    var c = command(s, t, 'createIndex');
    c.name = name; c.keyPath = keyPath; c.unique = unique; c.multi = multi;
    var made = idb.send(c);
    var meta = { id: made.id, name: name, keyPath: keyPath, unique: unique, multi: multi, deleted: false };
    s.meta.indexes[s.meta.indexes.length] = meta;
    if (made.failed) {
      // The upgrade must not commit: it aborts in a task, or sooner if it
      // would otherwise commit first.
      var txn = s.txn, error = dom('ConstraintError', 'The index cannot be unique over the existing records.');
      t.doomed = error;
      idb.queueTask(function() { idb.abortTransaction(txn, error); });
    }
    return indexFor(s, meta);
  });
  method(storeProto, 'deleteIndex', 1, function deleteIndex(name) {
    var s = storeOf(this, 'deleteIndex');
    idb.requireArgs(arguments, 1, 'IDBObjectStore.deleteIndex');
    name = NativeString(name);
    var t = idb.txnOf(s.txn);
    upgradeOnly(s, t);
    var meta = idb.findByName(s.meta.indexes, name);
    if (!meta) throw dom('NotFoundError', "No index named '" + name + "' on this objectStore.");
    idb.send({ op: 'deleteIndex', db: t.dbs.handle, txn: t.id, index: meta.id });
    var kept = [];
    for (var i = 0; i < s.meta.indexes.length; i++) if (s.meta.indexes[i] !== meta) kept[kept.length] = s.meta.indexes[i];
    s.meta.indexes = kept;
    meta.deleted = true;
  });

  // ---- IDBIndex attributes ----
  nameAttribute(indexProto,
    function() { return indexOf(this, 'name').meta.name; },
    function(name) {
      var s = indexOf(this, 'name');
      name = NativeString(name);
      var t = renameCheck(s, 'name');
      if (s.meta.name === name) return;
      if (idb.findByName(s.store.meta.indexes, name)) throw dom('ConstraintError', "An index named '" + name + "' already exists.");
      idb.send({ op: 'renameIndex', db: t.dbs.handle, txn: t.id, index: s.meta.id, name: name });
      s.meta.name = name;
    });
  getter(indexProto, 'objectStore', function() { return indexOf(this, 'objectStore').store.handle; });
  getter(indexProto, 'keyPath', function() { return keyPathValue(indexOf(this, 'keyPath')); });
  getter(indexProto, 'multiEntry', function() { return indexOf(this, 'multiEntry').meta.multi; });
  getter(indexProto, 'unique', function() { return indexOf(this, 'unique').meta.unique; });

  idb.sourceState = function(handle) { return call(weakGet, sources, handle); };
})();
