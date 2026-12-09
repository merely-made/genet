// IDBFactory and the global `indexedDB` attribute
// (https://w3c.github.io/IndexedDB/#factory-interface).
(function() {
  'use strict';
  var idb = globalThis.__idbPrivate;
  var defineProperty = Object.defineProperty, create = Object.create;
  var NativeTypeError = TypeError, NativeString = String, NativePromise = Promise, WeakSetCtor = WeakSet, weakSetHas = WeakSet.prototype.has;
  var SymbolToStringTag = typeof Symbol === 'function' ? Symbol.toStringTag : undefined;

  var factories = new WeakSetCtor();
  function IDBFactory() { throw new NativeTypeError('Illegal constructor'); }
  function requireFactory(value, what) {
    if (!idb.isObject(value) || !idb.call(weakSetHas, factories, value)) {
      throw new NativeTypeError('IDBFactory.' + what + ': Illegal invocation');
    }
  }
  var proto = IDBFactory.prototype;
  idb.method(proto, 'cmp', 2, function cmp(first, second) {
    requireFactory(this, 'cmp');
    idb.requireArgs(arguments, 2, 'IDBFactory.cmp');
    var a = idb.requireKey(first, 'The first parameter');
    var b = idb.requireKey(second, 'The second parameter');
    return idb.compare(a, b);
  });
  idb.method(proto, 'open', 1, function open(name, version) {
    requireFactory(this, 'open');
    idb.requireArgs(arguments, 1, 'IDBFactory.open');
    name = NativeString(name);
    if (version !== undefined) {
      version = idb.enforceRange(version, 9007199254740991, 'version');
      if (version === 0) throw new NativeTypeError('IDBFactory.open: The version provided must not be 0.');
    }
    return idb.openRequest({ op: 'open', name: name, version: version === undefined ? null : version }, name);
  });
  idb.method(proto, 'deleteDatabase', 1, function deleteDatabase(name) {
    requireFactory(this, 'deleteDatabase');
    idb.requireArgs(arguments, 1, 'IDBFactory.deleteDatabase');
    name = NativeString(name);
    return idb.openRequest({ op: 'delete', name: name }, name);
  });
  idb.method(proto, 'databases', 0, function databases() {
    var self = this;
    return new NativePromise(function(resolve) {
      requireFactory(self, 'databases');
      var list = idb.send({ op: 'databases' });
      idb.queueTask(function() {
        var out = [];
        for (var i = 0; i < list.length; i++) out[i] = { name: list[i].name, version: list[i].version };
        resolve(out);
      });
    });
  });
  if (SymbolToStringTag) defineProperty(proto, SymbolToStringTag, { value: 'IDBFactory', configurable: true });
  defineProperty(IDBFactory, 'prototype', { writable: false, enumerable: false, configurable: false });
  defineProperty(proto, 'constructor', { value: IDBFactory, writable: true, enumerable: false, configurable: true });
  defineProperty(globalThis, 'IDBFactory', { value: IDBFactory, writable: true, enumerable: false, configurable: true });

  var factory = create(proto);
  factories.add(factory);
  // [SameObject] on WindowOrWorkerGlobalScope; a [Global] interface's
  // attributes live on the global itself.
  var get = function() { return factory; };
  defineProperty(get, 'name', { value: 'get indexedDB' });
  defineProperty(globalThis, 'indexedDB', { get: get, enumerable: true, configurable: true });
  idb.factoryProto = proto;
  idb.requireFactory = requireFactory;
})();
