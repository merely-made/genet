(function() {
  'use strict';
  var idl = globalThis.__webIdl, events = globalThis.__eventCore, agent = globalThis.__agentTimers;
  var isOpen = globalThis.__storageOpen, count = globalThis.__storageLength, nameAt = globalThis.__storageKey;
  var read = globalThis.__storageGet, write = globalThis.__storageSet, erase = globalThis.__storageRemove;
  var empty = globalThis.__storageClear, news = globalThis.__storageNews;
  var text = idl.text, needArguments = idl.needArguments, uncurry = idl.uncurry;
  var find = uncurry(WeakMap.prototype.get), keep = uncurry(WeakMap.prototype.set);
  var ProxyOf = Proxy, define = Object.defineProperty, create = Object.create;
  var ownDescriptor = Object.getOwnPropertyDescriptor, hasOwn = uncurry(Object.prototype.hasOwnProperty);
  var getFrom = Reflect.get, setOn = Reflect.set, isIn = Reflect.has, deleteFrom = Reflect.deleteProperty;
  var defineOn = Reflect.defineProperty, keysOf = Reflect.ownKeys, fire = events.fire;
  var Fault = DOMException, FullFault = QuotaExceededError;
  var areas = agent.storageAreas || (agent.storageAreas = new WeakMap());

  function areaOf(storage) {
    var area = find(areas, storage);
    if (area === undefined) idl.misused();
    return area;
  }

  class Storage {
    constructor() { idl.illegal(); }
    get length() { return areaOf(this).count(); }
    key(index) {
      var area = areaOf(this);
      needArguments(arguments, 1, 'key');
      return area.nameAt(idl.unsignedLong(index));
    }
    getItem(key) {
      var area = areaOf(this);
      needArguments(arguments, 1, 'getItem');
      return area.get(text(key));
    }
    setItem(key, value) {
      var area = areaOf(this);
      needArguments(arguments, 2, 'setItem');
      key = text(key);
      area.set(key, text(value));
    }
    removeItem(key) {
      var area = areaOf(this);
      needArguments(arguments, 1, 'removeItem');
      area.remove(text(key));
    }
    clear() { areaOf(this).clear(); }
  }
  idl.expose(Storage);
  events.isStorage = function(value) { return find(areas, value) !== undefined; };

  function make(session) {
    var area = {
      __proto__: null,
      count: function() { return +count(session); },
      nameAt: function(index) { return nameAt(session, index); },
      get: function(name) { return read(session, name); },
      set: function(name, value) {
        if (write(session, name, value) === null) {
          throw new FullFault('There is no room left for what this site stores.');
        }
      },
      remove: function(name) { erase(session, name); },
      clear: function() { empty(session); }
    };
    function item(target, name) {
      return typeof name !== 'string' || isIn(target, name) ? null : area.get(name);
    }
    var storage = new ProxyOf(create(Storage.prototype), {
      __proto__: null,
      get: function(target, name, receiver) {
        var value = item(target, name);
        return value === null ? getFrom(target, name, receiver) : value;
      },
      has: function(target, name) { return isIn(target, name) || item(target, name) !== null; },
      set: function(target, name, value, receiver) {
        if (typeof name !== 'string' || receiver !== storage) return setOn(target, name, value, receiver);
        area.set(name, text(value));
        return true;
      },
      deleteProperty: function(target, name) {
        if (item(target, name) === null) return deleteFrom(target, name);
        area.remove(name);
        return true;
      },
      defineProperty: function(target, name, given) {
        if (typeof name !== 'string') return defineOn(target, name, given);
        if (!hasOwn(given, 'value') && !hasOwn(given, 'writable')) return false;
        area.set(name, text(given.value));
        return true;
      },
      getOwnPropertyDescriptor: function(target, name) {
        var value = item(target, name);
        if (value === null) return ownDescriptor(target, name);
        return { __proto__: null, value: value, writable: true, enumerable: true, configurable: true };
      },
      ownKeys: function(target) {
        var names = [], own = keysOf(target);
        for (var i = 0, all = area.count(); i < all; i++) {
          var name = area.nameAt(i);
          if (!isIn(target, name)) names[names.length] = name;
        }
        for (var k = 0; k < own.length; k++) names[names.length] = own[k];
        return names;
      },
      preventExtensions: function() { return false; }
    });
    keep(areas, storage, area);
    return storage;
  }

  var made = [];
  function storageOf(session) {
    if (made[session] !== undefined) return made[session];
    if (isOpen(session) === null) throw new Fault('This page has nowhere to store anything.', 'SecurityError');
    return made[session] = make(session);
  }
  var attributes = {
    get localStorage() { return storageOf(0); },
    get sessionStorage() { return storageOf(1); }
  };
  define(globalThis, 'localStorage', ownDescriptor(attributes, 'localStorage'));
  define(globalThis, 'sessionStorage', ownDescriptor(attributes, 'sessionStorage'));

  globalThis.__storageNews = function() {
    var session = news('next');
    if (session === null) return;
    fire(globalThis, 'StorageEvent', 'storage', {
      __proto__: null, key: news('name'), oldValue: news('old'), newValue: news('new'), url: news('address'),
      storageArea: storageOf(+session)
    });
  };
  ['Open', 'Length', 'Key', 'Get', 'Set', 'Remove', 'Clear'].forEach(function(name) {
    delete globalThis['__storage' + name];
  });
})();
