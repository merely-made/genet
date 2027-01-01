(function () {
  'use strict';
  var globalObject = __windowProxyGlobal;
  var shadow = __windowProxyTarget;
  var proxy = globalThis;
  var define = Object.defineProperty;
  var create = Object.create;
  var reflect = Reflect;
  var ownDescriptor = Object.getOwnPropertyDescriptor;
  var HANDLER_SLOT = '__windowProxyHandler';
  var TARGET_SLOT = '__windowProxyTarget';
  var GLOBAL_SLOT = '__windowProxyGlobal';
  var ACCESS_SLOT = '__windowProxyAccess';
  var DENIED = '__security_error__';
  var symbols = [Symbol.toStringTag, Symbol.hasInstance, Symbol.isConcatSpreadable];
  var CROSS_ORIGIN = [
    ['window', 1, 0], ['self', 1, 0], ['location', 1, 1], ['close', 0, 0],
    ['closed', 1, 0], ['focus', 0, 0], ['blur', 0, 0], ['frames', 1, 0],
    ['length', 1, 0], ['top', 1, 0], ['opener', 1, 0], ['parent', 1, 0],
    ['postMessage', 0, 0]
  ];
  delete globalObject[TARGET_SLOT];

  var win = null;
  var winRealm = null;
  var hooks = null;
  var crossOriginCaches = create(null);

  function indexOf(list, value) {
    for (var i = 0; i < list.length; i++) if (list[i] === value) return i;
    return -1;
  }

  function hidden(property) {
    return property === HANDLER_SLOT || property === TARGET_SLOT
      || property === GLOBAL_SLOT || property === ACCESS_SLOT;
  }

  function accessor() {
    var value = shadow[ACCESS_SLOT];
    return value === undefined ? winRealm : value;
  }

  function permitted(property) {
    if (win === null) return false;
    if (hooks === null || winRealm === null) return true;
    var from = accessor();
    if (from === null || from === undefined || from === winRealm) return true;
    return hooks('sameOrigin', from, winRealm, typeof property === 'string' ? property : '') !== false;
  }

  function denied() {
    if (hooks !== null) throw hooks('denied', accessor());
    throw new TypeError('Cross-origin window access is denied');
  }

  function mirror(property, desc, verbatim) {
    var own = reflect.getOwnPropertyDescriptor(shadow, property);
    if (own && own.configurable === false) return own;
    var copy = create(null);
    copy.configurable = false;
    copy.enumerable = desc.enumerable;
    if ('value' in desc) {
      copy.value = desc.value;
      copy.writable = desc.writable;
    } else if (verbatim) {
      copy.get = desc.get;
      copy.set = desc.set;
    } else {
      if (desc.get) copy.get = function () { return win === null ? undefined : win[property]; };
      if (desc.set) copy.set = function (value) { if (win !== null) win[property] = value; };
    }
    reflect.defineProperty(shadow, property, copy);
    return reflect.getOwnPropertyDescriptor(shadow, property);
  }

  function pinnedKeys(out) {
    var mirrored = reflect.ownKeys(shadow);
    for (var i = 0; i < mirrored.length; i++) {
      var key = mirrored[i];
      if (hidden(key)) continue;
      var desc = reflect.getOwnPropertyDescriptor(shadow, key);
      if (!desc || desc.configurable !== false) continue;
      if (indexOf(out, key) < 0) out[out.length] = key;
    }
    return out;
  }

  function dataDescriptor(value, enumerable, writable) {
    var descriptor = create(null);
    descriptor.value = value;
    descriptor.writable = !!writable;
    descriptor.enumerable = !!enumerable;
    descriptor.configurable = true;
    return descriptor;
  }

  function fallback(key) {
    if (key === 'then' || indexOf(symbols, key) >= 0) {
      return dataDescriptor(undefined, false, false);
    }
    return denied();
  }

  function cacheFor(from) {
    var key = String(from);
    var cache = crossOriginCaches[key];
    if (cache === undefined) {
      cache = create(null);
      crossOriginCaches[key] = cache;
    }
    return cache;
  }

  function crossRead(key) {
    var value = hooks('property', winRealm, String(key), accessor());
    if (value === DENIED) return denied();
    return value;
  }

  var LOCATION_SLOT = '@location';
  function crossLocation(cache) {
    if (cache[LOCATION_SLOT] !== undefined) return cache[LOCATION_SLOT];
    var target = winRealm;
    var from = accessor();
    var href = create(null);
    href.get = undefined;
    href.set = function (value) { hooks('navigate', target, String(value), 'assign', from); };
    href.enumerable = false;
    href.configurable = true;
    var replace = dataDescriptor(function replace(value) {
      hooks('navigate', target, String(value), 'replace', from);
    }, false, false);
    var location = new Proxy(create(null), crossHandler(function (key) {
      if (key === 'href') return href;
      if (key === 'replace') return replace;
      return fallback(key);
    }, function () {
      var keys = ['href', 'replace'];
      keys[keys.length] = 'then';
      for (var i = 0; i < symbols.length; i++) keys[keys.length] = symbols[i];
      return keys;
    }));
    cache[LOCATION_SLOT] = location;
    return location;
  }

  function crossHandler(descriptor, keys) {
    var handler = create(null);
    handler.getOwnPropertyDescriptor = function (_, key) { return descriptor(key); };
    handler.has = function (_, key) { return descriptor(key) !== undefined; };
    handler.get = function (_, key, receiver) {
      var desc = descriptor(key);
      if ('value' in desc) return desc.value;
      if (!desc.get) return denied();
      return reflect.apply(desc.get, receiver, []);
    };
    handler.set = function (_, key, value, receiver) {
      var desc = descriptor(key);
      if (!desc.set) return denied();
      reflect.apply(desc.set, receiver, [value]);
      return true;
    };
    handler.defineProperty = denied;
    handler.deleteProperty = denied;
    handler.ownKeys = keys;
    handler.getPrototypeOf = function () { return null; };
    handler.setPrototypeOf = function (_, value) { return value === null; };
    handler.isExtensible = function () { return true; };
    handler.preventExtensions = function () { return false; };
    return handler;
  }

  function makeCrossNoop(key) {
    var from = accessor();
    var fn = key === 'close' ? function () { hooks('close', winRealm, from); } : function () {};
    define(fn, 'name', { value: key, configurable: true });
    return fn;
  }

  function makeCrossPostMessage(from) {
    var target = winRealm;
    return function postMessage(message) {
      return hooks('post', target, message, arguments[1], arguments[2], from);
    };
  }

  function crossAccessor(key, needsGet, needsSet) {
    var descriptor = create(null);
    if (needsGet) {
      descriptor.get = key === 'location'
        ? function () { return crossLocation(cacheFor(accessor())); }
        : function () { return crossRead(key); };
    } else {
      descriptor.get = undefined;
    }
    descriptor.set = needsSet
      ? function (value) {
          hooks('navigate', winRealm, String(value), 'assign', accessor());
        }
      : undefined;
    descriptor.enumerable = false;
    descriptor.configurable = true;
    return descriptor;
  }

  function crossDescriptor(key) {
    if (typeof key !== 'string') return fallback(key);
    var from = accessor();
    var cache = cacheFor(from);
    if (cache[key] !== undefined) return cache[key];
    for (var i = 0; i < CROSS_ORIGIN.length; i++) {
      var entry = CROSS_ORIGIN[i];
      if (entry[0] !== key) continue;
      if (!entry[1] && !entry[2]) {
        var method = key === 'postMessage' ? makeCrossPostMessage(from) : makeCrossNoop(key);
        cache[key] = dataDescriptor(method, false, false);
        return cache[key];
      }
      cache[key] = crossAccessor(key, entry[1], entry[2]);
      return cache[key];
    }
    var index = Number(key);
    if (index >= 0 && index < 4294967295 && String(index) === key
      && Math.floor(index) === index) {
      var child = hooks('property', winRealm, key, accessor());
      if (child === DENIED || child === undefined || child === null) return denied();
      return dataDescriptor(child, true, false);
    }
    var named = hooks('named', winRealm, key, accessor());
    if (named !== undefined && named !== null && named !== DENIED) {
      return dataDescriptor(named, false, false);
    }
    return fallback(key);
  }

  function crossKeys() {
    var keys = [], length = Number(crossRead('length')) || 0, i;
    for (i = 0; i < length; i++) keys[keys.length] = String(i);
    for (i = 0; i < CROSS_ORIGIN.length; i++) keys[keys.length] = CROSS_ORIGIN[i][0];
    keys[keys.length] = 'then';
    for (i = 0; i < symbols.length; i++) keys[keys.length] = symbols[i];
    return pinnedKeys(keys);
  }

  var handler = create(null);
  handler.get = function (_, property, receiver) {
    if (win === null || hidden(property)) return undefined;
    if (!permitted(property)) {
      var desc = crossDescriptor(property);
      if ('value' in desc) return desc.value;
      if (!desc.get) return denied();
      return reflect.apply(desc.get, receiver, []);
    }
    return reflect.get(win, property, win);
  };
  handler.set = function (_, property, value, receiver) {
    if (win === null || hidden(property)) return true;
    if (!permitted(property)) {
      var desc = crossDescriptor(property);
      if (!desc.set) return denied();
      reflect.apply(desc.set, receiver, [value]);
      return true;
    }
    return reflect.set(win, property, value, win);
  };
  handler.has = function (_, property) {
    if (win === null || hidden(property)) return false;
    if (!permitted()) return crossDescriptor(property) !== undefined;
    return reflect.has(win, property);
  };
  handler.deleteProperty = function (_, property) {
    if (win === null || hidden(property)) return true;
    if (!permitted()) return denied();
    return reflect.deleteProperty(win, property);
  };
  handler.ownKeys = function () {
    if (win !== null && !permitted()) return crossKeys();
    var source = win === null ? shadow : win;
    var keys = reflect.ownKeys(source), out = [], i;
    for (i = 0; i < keys.length; i++) {
      if (!hidden(keys[i])) out[out.length] = keys[i];
    }
    return pinnedKeys(out);
  };
  handler.getOwnPropertyDescriptor = function (_, property) {
    if (win === null || hidden(property)) return undefined;
    if (!permitted()) return crossDescriptor(property);
    var desc = reflect.getOwnPropertyDescriptor(win, property);
    if (!desc) {
      var own = reflect.getOwnPropertyDescriptor(shadow, property);
      return own && own.configurable === false ? own : undefined;
    }
    return desc.configurable ? desc : mirror(property, desc);
  };
  handler.defineProperty = function (_, property, descriptor) {
    if (win === null || hidden(property)) return true;
    if (!permitted()) return denied();
    var ok = reflect.defineProperty(win, property, descriptor);
    if (ok && descriptor.configurable === false) {
      var desc = reflect.getOwnPropertyDescriptor(win, property);
      if (desc) mirror(property, desc, true);
    }
    return ok;
  };
  handler.getPrototypeOf = function () {
    if (win === null) return null;
    return permitted() ? reflect.getPrototypeOf(win) : null;
  };
  handler.setPrototypeOf = function (_, value) {
    if (win === null) return false;
    if (!permitted()) return value === null;
    return value === reflect.getPrototypeOf(win);
  };
  handler.isExtensible = function () { return true; };
  handler.preventExtensions = function () { return false; };

  define(shadow, HANDLER_SLOT, {
    value: handler, writable: true, enumerable: false, configurable: true
  });
  win = globalObject;

  return function control(operation, argument, second) {
    if (operation === 'bind') {
      if (argument !== undefined && argument !== null) {
        win = argument;
        if (second !== undefined) winRealm = second;
        crossOriginCaches = create(null);
      }
      return proxy;
    }
    if (operation === 'window') return win;
    if (operation === 'host') {
      hooks = argument === undefined || argument === null ? null : argument;
      return true;
    }
    if (operation === 'descriptor') {
      return ownDescriptor(shadow, String(argument));
    }
    return proxy;
  };
})()
