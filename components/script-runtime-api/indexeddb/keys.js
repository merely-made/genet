// IndexedDB keys: JS value to key conversion, the key codec, IDBKeyRange and
// indexedDB.cmp (https://w3c.github.io/IndexedDB/#key-construct).
//
// A key crosses the script boundary as its encoding (genet-idb `key.rs`) in a
// string of one code unit per byte. The encoding sorts as keys compare, and
// JS compares strings by code unit, so comparing two encoded keys is `<`.
// The codec here and the Rust codec must agree byte for byte; the binding
// tests hold them together.
//
// Later IndexedDB files reach this one through `__idbPrivate`, which the last
// of them deletes.
(function() {
  'use strict';
  var Obj = Object, defineProperty = Obj.defineProperty, getDesc = Obj.getOwnPropertyDescriptor;
  var getProto = Obj.getPrototypeOf, create = Obj.create;
  var apply = Reflect.apply, isArray = Array.isArray, hasOwn = Obj.prototype.hasOwnProperty;
  var fromCharCode = String.fromCharCode, charCodeAt = String.prototype.charCodeAt;
  var NativeDate = Date, dateGetTime = Date.prototype.getTime;
  var U8 = Uint8Array, NativeArrayBuffer = ArrayBuffer, NativeDataView = DataView;
  var NativeDOMException = DOMException, NativeTypeError = TypeError;
  var WeakMapCtor = WeakMap, weakGet = WeakMap.prototype.get, weakSet = WeakMap.prototype.set;
  var SetCtor = Set, setHas = Set.prototype.has, setAdd = Set.prototype.add;
  var toLength = function(v) {
    var n = +v;
    if (n !== n || n <= 0) return 0;
    if (n === Infinity) return 9007199254740991;
    n = n < 0 ? -Math.floor(-n) : Math.floor(n);
    return n > 9007199254740991 ? 9007199254740991 : n;
  };
  var SymbolToStringTag = typeof Symbol === 'function' ? Symbol.toStringTag : undefined;

  var typedArrayProto = getProto(U8.prototype);
  var typedTag = getDesc(typedArrayProto, SymbolToStringTag).get;
  var typedBuffer = getDesc(typedArrayProto, 'buffer').get;
  var typedOffset = getDesc(typedArrayProto, 'byteOffset').get;
  var typedLength = getDesc(typedArrayProto, 'byteLength').get;
  var dataBuffer = getDesc(NativeDataView.prototype, 'buffer').get;
  var dataOffset = getDesc(NativeDataView.prototype, 'byteOffset').get;
  var dataLength = getDesc(NativeDataView.prototype, 'byteLength').get;
  var bufferLength = getDesc(NativeArrayBuffer.prototype, 'byteLength').get;
  var detachedDesc = getDesc(NativeArrayBuffer.prototype, 'detached');
  var bufferDetached = detachedDesc ? detachedDesc.get : null;
  var sharedLength = typeof SharedArrayBuffer === 'function'
    ? getDesc(SharedArrayBuffer.prototype, 'byteLength').get : null;

  function call(fn, receiver) {
    var args = [];
    for (var i = 2; i < arguments.length; i++) args[i - 2] = arguments[i];
    return apply(fn, receiver, args);
  }
  function isObject(v) { return v !== null && (typeof v === 'object' || typeof v === 'function'); }
  function dom(name, message) { return new NativeDOMException(message, name); }
  function dataError(what) { return dom('DataError', (what || 'The parameter') + ' is not a valid key.'); }

  var TAG_NUMBER = 0x10, TAG_DATE = 0x20, TAG_STRING = 0x30, TAG_BINARY = 0x40, TAG_ARRAY = 0x50;
  var END = '\u0000';
  var floatView = new NativeDataView(new NativeArrayBuffer(8));
  var setFloat64 = NativeDataView.prototype.setFloat64, getFloat64 = NativeDataView.prototype.getFloat64;
  var getUint8 = NativeDataView.prototype.getUint8, setUint8 = NativeDataView.prototype.setUint8;

  function encodeFloat(tag, value) {
    if (value === 0) value = 0;
    call(setFloat64, floatView, 0, value, false);
    var negative = call(getUint8, floatView, 0) & 0x80, out = fromCharCode(tag);
    for (var i = 0; i < 8; i++) {
      var b = call(getUint8, floatView, i);
      out += fromCharCode(negative ? (~b & 0xFF) : (i === 0 ? b | 0x80 : b));
    }
    return out;
  }
  // Escape 0x00 and 0x01 so the body never holds the terminator.
  function escapeByte(b) {
    return b === 0 ? '\u0001\u0001' : b === 1 ? '\u0001\u0002' : fromCharCode(b);
  }
  function encodeString(s) {
    var out = fromCharCode(TAG_STRING);
    for (var i = 0; i < s.length; i++) {
      var u = call(charCodeAt, s, i);
      out += escapeByte(u >> 8) + escapeByte(u & 0xFF);
    }
    return out + END;
  }
  function encodeBytes(bytes) {
    var out = fromCharCode(TAG_BINARY);
    for (var i = 0; i < bytes.length; i++) out += escapeByte(bytes[i]);
    return out + END;
  }

  // A buffer source's live bytes, or null when the buffer is detached. Captured
  // intrinsic getters keep author overrides out.
  function isDetached(buffer) {
    if (bufferDetached) return call(bufferDetached, buffer);
    return call(bufferLength, buffer) === 0 && getDesc(buffer, '__detached') !== undefined;
  }
  function bufferSourceBytes(input) {
    var buffer, offset, length;
    if (call(typedTag, input) !== undefined) {
      buffer = call(typedBuffer, input);
      if (isDetached(buffer)) return null;
      offset = call(typedOffset, input); length = call(typedLength, input);
    } else {
      try { buffer = call(dataBuffer, input); } catch (notView) { buffer = undefined; }
      if (buffer !== undefined) {
        if (isDetached(buffer)) return null;
        offset = call(dataOffset, input); length = call(dataLength, input);
      } else {
        buffer = input; offset = 0;
        if (isDetached(buffer)) return null;
        length = call(bufferLength, buffer);
      }
    }
    return new U8(buffer, offset, length);
  }
  function bufferSourceKind(input) {
    if (call(typedTag, input) !== undefined) return 'view';
    try { call(dataBuffer, input); return 'view'; } catch (notView) {}
    try { call(bufferLength, input); return 'buffer'; } catch (notBuffer) {}
    if (sharedLength) { try { call(sharedLength, input); return 'shared'; } catch (notShared) {} }
    return null;
  }

  // "Convert a value to a key": the encoded key, or null for invalid.
  // Exceptions from author getters propagate ("rethrow").
  function toKey(input, seen) {
    if (typeof input === 'number') return input !== input ? null : encodeFloat(TAG_NUMBER, input);
    if (typeof input === 'string') return encodeString(input);
    if (!isObject(input)) return null;
    if (seen && call(setHas, seen, input)) return null;
    var ms;
    try { ms = call(dateGetTime, input); } catch (notDate) { ms = undefined; }
    if (ms !== undefined) return ms !== ms ? null : encodeFloat(TAG_DATE, ms);
    var kind = bufferSourceKind(input);
    if (kind === 'view' || kind === 'buffer') {
      var bytes = bufferSourceBytes(input);
      return bytes === null ? null : encodeBytes(bytes);
    }
    if (kind === 'shared') return null;
    if (isArray(input)) {
      var len = toLength(input.length);
      if (!seen) seen = new SetCtor();
      call(setAdd, seen, input);
      var out = fromCharCode(TAG_ARRAY);
      for (var index = 0; index < len; index++) {
        if (!call(hasOwn, input, index)) return null;
        var key = toKey(input[index], seen);
        if (key === null) return null;
        out += key;
      }
      return out + END;
    }
    return null;
  }
  function requireKey(input, what) {
    var key = toKey(input, null);
    if (key === null) throw dataError(what);
    return key;
  }

  // Add to an array the script will see, without running Array.prototype
  // setters (which an assignment to a missing index would).
  function append(list, item) {
    defineProperty(list, list.length, { value: item, writable: true, enumerable: true, configurable: true });
  }
  // "Potentially valid key range" types its input: a key-like type that is
  // not a valid key is a query that throws, not an options dictionary.
  function keyLikeType(input) {
    if (typeof input === 'number' || typeof input === 'string') return true;
    if (!isObject(input)) return false;
    if (isArray(input)) return true;
    try { call(dateGetTime, input); return true; } catch (notDate) {}
    return bufferSourceKind(input) !== null;
  }

  // "Convert a key to a value".
  function fromKey(encoded) {
    var at = { i: 0 };
    var value = readKey(encoded, at);
    return value;
  }
  function readBody(encoded, at) {
    var bytes = [];
    for (;;) {
      var b = call(charCodeAt, encoded, at.i++);
      if (b === 0) return bytes;
      if (b === 1) b = call(charCodeAt, encoded, at.i++) - 1;
      bytes[bytes.length] = b;
    }
  }
  function readKey(encoded, at) {
    var tag = call(charCodeAt, encoded, at.i++);
    if (tag === TAG_NUMBER || tag === TAG_DATE) {
      var negative = !(call(charCodeAt, encoded, at.i) & 0x80);
      for (var i = 0; i < 8; i++) {
        var b = call(charCodeAt, encoded, at.i + i);
        call(setUint8, floatView, i, negative ? (~b & 0xFF) : (i === 0 ? b & 0x7F : b));
      }
      at.i += 8;
      var number = call(getFloat64, floatView, 0, false);
      return tag === TAG_NUMBER ? number : new NativeDate(number);
    }
    if (tag === TAG_STRING) {
      var units = readBody(encoded, at), text = '';
      for (var u = 0; u < units.length; u += 2) text += fromCharCode((units[u] << 8) | units[u + 1]);
      return text;
    }
    if (tag === TAG_BINARY) {
      var body = readBody(encoded, at), buffer = new NativeArrayBuffer(body.length), view = new U8(buffer);
      for (var j = 0; j < body.length; j++) view[j] = body[j];
      return buffer;
    }
    var items = [];
    while (call(charCodeAt, encoded, at.i) !== 0) append(items, readKey(encoded, at));
    at.i++;
    return items;
  }
  function compare(a, b) { return a < b ? -1 : a > b ? 1 : 0; }

  // ---- IDBKeyRange ----
  var ranges = new WeakMapCtor();
  function IDBKeyRange() { throw new NativeTypeError('Illegal constructor'); }
  function makeRange(lower, upper, lowerOpen, upperOpen) {
    var range = create(IDBKeyRange.prototype);
    call(weakSet, ranges, range, { lower: lower, upper: upper, lowerOpen: lowerOpen, upperOpen: upperOpen });
    return range;
  }
  function rangeOf(value, what) {
    var state = isObject(value) ? call(weakGet, ranges, value) : undefined;
    if (!state) throw new NativeTypeError(what + ': Illegal invocation');
    return state;
  }
  function inRange(state, key) {
    if (state.lower !== null && (state.lowerOpen ? !(key > state.lower) : key < state.lower)) return false;
    if (state.upper !== null && (state.upperOpen ? !(key < state.upper) : key > state.upper)) return false;
    return true;
  }
  function requireArgs(args, n, what) {
    if (args.length < n) throw new NativeTypeError(what + ': ' + n + ' argument(s) required, but only ' + args.length + ' present.');
  }
  function staticMethod(name, length, fn) {
    defineProperty(fn, 'name', { value: name });
    defineProperty(fn, 'length', { value: length });
    defineProperty(IDBKeyRange, name, { value: fn, writable: true, enumerable: true, configurable: true });
  }
  function method(proto, name, length, fn) {
    defineProperty(fn, 'name', { value: name });
    defineProperty(fn, 'length', { value: length });
    defineProperty(proto, name, { value: fn, writable: true, enumerable: true, configurable: true });
  }
  function getter(proto, name, fn) {
    defineProperty(fn, 'name', { value: 'get ' + name });
    defineProperty(proto, name, { get: fn, enumerable: true, configurable: true });
  }
  staticMethod('only', 1, function only(value) {
    requireArgs(arguments, 1, 'IDBKeyRange.only');
    var key = requireKey(value);
    return makeRange(key, key, false, false);
  });
  staticMethod('lowerBound', 1, function lowerBound(lower, open) {
    requireArgs(arguments, 1, 'IDBKeyRange.lowerBound');
    return makeRange(requireKey(lower), null, !!open, true);
  });
  staticMethod('upperBound', 1, function upperBound(upper, open) {
    requireArgs(arguments, 1, 'IDBKeyRange.upperBound');
    return makeRange(null, requireKey(upper), true, !!open);
  });
  staticMethod('bound', 2, function bound(lower, upper, lowerOpen, upperOpen) {
    requireArgs(arguments, 2, 'IDBKeyRange.bound');
    var low = requireKey(lower), high = requireKey(upper);
    lowerOpen = !!lowerOpen; upperOpen = !!upperOpen;
    if (low > high) throw dataError('The lower key is greater than the upper key, so the range');
    if (low === high && (lowerOpen || upperOpen)) throw dataError('An open range with equal bounds');
    return makeRange(low, high, lowerOpen, upperOpen);
  });
  var rangeProto = IDBKeyRange.prototype;
  getter(rangeProto, 'lower', function() { var s = rangeOf(this, 'lower'); return s.lower === null ? undefined : fromKey(s.lower); });
  getter(rangeProto, 'upper', function() { var s = rangeOf(this, 'upper'); return s.upper === null ? undefined : fromKey(s.upper); });
  getter(rangeProto, 'lowerOpen', function() { return rangeOf(this, 'lowerOpen').lowerOpen; });
  getter(rangeProto, 'upperOpen', function() { return rangeOf(this, 'upperOpen').upperOpen; });
  method(rangeProto, 'includes', 1, function includes(key) {
    var state = rangeOf(this, 'includes');
    requireArgs(arguments, 1, 'IDBKeyRange.includes');
    return inRange(state, requireKey(key));
  });
  if (SymbolToStringTag) defineProperty(rangeProto, SymbolToStringTag, { value: 'IDBKeyRange', configurable: true });
  defineProperty(IDBKeyRange, 'prototype', { writable: false, enumerable: false, configurable: false });
  defineProperty(rangeProto, 'constructor', { value: IDBKeyRange, writable: true, enumerable: false, configurable: true });
  defineProperty(globalThis, 'IDBKeyRange', { value: IDBKeyRange, writable: true, enumerable: false, configurable: true });

  // "Convert a value to a key range" (null allowed when `nullDisallowed` is
  // false). Returns the range state, or null for "unbounded".
  function toRange(value, nullDisallowed) {
    var state = isObject(value) ? call(weakGet, ranges, value) : undefined;
    if (state) return state;
    if (value === undefined || value === null) {
      if (nullDisallowed) throw dataError();
      return null;
    }
    var key = requireKey(value);
    return { lower: key, upper: key, lowerOpen: false, upperOpen: false };
  }

  defineProperty(globalThis, '__idbPrivate', {
    value: {
      call: call, isObject: isObject, dom: dom, dataError: dataError, requireArgs: requireArgs,
      method: method, getter: getter, toKey: toKey, requireKey: requireKey, fromKey: fromKey,
      compare: compare, toRange: toRange, inRange: inRange, rangeOf: rangeOf, makeRange: makeRange,
      isRange: function(value) { return isObject(value) && call(weakGet, ranges, value) !== undefined; },
      bufferSourceKind: bufferSourceKind, append: append, keyLikeType: keyLikeType
    },
    writable: false, enumerable: false, configurable: true
  });
})();
