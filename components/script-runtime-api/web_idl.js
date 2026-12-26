(function() {
  'use strict';
  var define = Object.defineProperty, names = Object.getOwnPropertyNames;
  var uncurry = Function.prototype.bind.bind(Function.prototype.call);
  var each = uncurry(Array.prototype.forEach), wellFormed = uncurry(String.prototype.toWellFormed);
  var TypeFault = TypeError, tag = Symbol.toStringTag, iterator = Symbol.iterator;
  var isFinite = Number.isFinite, round = Math.fround;

  function illegal() { throw new TypeFault('Illegal constructor'); }
  function misused() { throw new TypeFault('Illegal invocation'); }
  function isObject(value) {
    return typeof value === 'object' ? value !== null : typeof value === 'function';
  }
  function needArguments(given, needed, name) {
    if (given.length < needed) {
      throw new TypeFault(name + ' needs ' + needed + (needed > 1 ? ' arguments' : ' argument'));
    }
  }
  function dictionary(value, name) {
    if (value === undefined || value === null) return undefined;
    if (!isObject(value)) throw new TypeFault('The options of ' + name + ' are not an object');
    return value;
  }
  function finite(value) {
    if (!isFinite(value)) throw new TypeFault('The number is not finite');
    return value;
  }
  function list(value, convert) {
    if (!isObject(value) || typeof value[iterator] !== 'function') {
      throw new TypeFault('The value is not a list');
    }
    var items = [], count = 0;
    for (var item of value) {
      define(items, count++, { configurable: true, enumerable: true, writable: true, value: convert(item) });
    }
    return items;
  }
  function expose(Interface) {
    var prototype = Interface.prototype;
    each(names(prototype), function(name) {
      if (name !== 'constructor') define(prototype, name, { enumerable: true });
    });
    define(prototype, tag, { configurable: true, value: Interface.name });
    define(globalThis, Interface.name,
      { configurable: true, enumerable: false, writable: true, value: Interface });
  }

  define(globalThis, '__webIdl', { configurable: true, value: {
    __proto__: null, expose: expose, illegal: illegal, misused: misused, isObject: isObject,
    needArguments: needArguments, dictionary: dictionary, list: list, uncurry: uncurry,
    EMPTY: Object.freeze([]),
    anything: function(value) { return value; },
    text: function(value) { return `${value}`; },
    wellFormed: function(value) { return wellFormed(`${value}`); },
    truth: function(value) { return !!value; },
    long: function(value) { return value | 0; },
    unsignedLong: function(value) { return value >>> 0; },
    short: function(value) { return value << 16 >> 16; },
    unsignedShort: function(value) { return value & 0xFFFF; },
    double: function(value) { return finite(+value); },
    float: function(value) { return finite(round(value)); },
    orNull: function(convert) {
      return function(value) { return value === null || value === undefined ? null : convert(value); };
    }
  } });
})();
