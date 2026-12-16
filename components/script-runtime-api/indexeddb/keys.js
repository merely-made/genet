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
(function(ranges) {
  'use strict';
  var Obj = Object, defineProperty = Obj.defineProperty, getDesc = Obj.getOwnPropertyDescriptor;
  var getProto = Obj.getPrototypeOf, create = Obj.create;
  var apply = Reflect.apply, isArray = Array.isArray, hasOwn = Obj.prototype.hasOwnProperty;
  var fromCharCode = String.fromCharCode, charCodeAt = String.prototype.charCodeAt;
  var NativeDate = Date, dateGetTime = Date.prototype.getTime;
  var U8 = Uint8Array, NativeArrayBuffer = ArrayBuffer, NativeDataView = DataView;
  var NativeDOMException = DOMException, NativeTypeError = TypeError;
  var weakGet = WeakMap.prototype.get, weakSet = WeakMap.prototype.set;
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
  var floatBuffer = new NativeArrayBuffer(8);
  var floatView = new NativeDataView(floatBuffer), floatBytes = new U8(floatBuffer);
  // One code unit; `apply` with a literal list skips `call`'s argument copy.
  function unitAt(s, i) { return apply(charCodeAt, s, [i]); }
  var setFloat64 = NativeDataView.prototype.setFloat64, getFloat64 = NativeDataView.prototype.getFloat64;

  // Code units gather in a Uint16Array chunk turned into a string by
  // fromCharCode, and the chunks are joined once: a unit-at-a-time append is
  // quadratic on some engines, and so are objects with many index keys.
  // Typed array indices and an own `length` keep author hooks out.
  var CHUNK = 8192, concat = String.prototype.concat, U16 = Uint16Array;
  function Units() {
    var w = create(null);
    w.units = new U16(CHUNK); w.n = 0; w.pieces = create(null); w.count = 0;
    defineProperty(w.units, 'length', { value: CHUNK, writable: true });
    return w;
  }
  function flush(w) {
    w.units.length = w.n;
    w.pieces[w.count++] = apply(fromCharCode, undefined, w.units);
    w.n = 0;
  }
  function put(w, unit) {
    w.units[w.n++] = unit;
    if (w.n === CHUNK) flush(w);
  }
  function text(w) {
    flush(w);
    w.pieces.length = w.count;
    return apply(concat, '', w.pieces);
  }

  function encodeFloat(w, tag, value) {
    if (value === 0) value = 0;
    apply(setFloat64, floatView, [0, value, false]);
    var negative = floatBytes[0] & 0x80;
    put(w, tag);
    for (var i = 0; i < 8; i++) {
      var b = floatBytes[i];
      put(w, negative ? (~b & 0xFF) : (i === 0 ? b | 0x80 : b));
    }
  }
  // Escape 0x00 and 0x01 so the body never holds the terminator.
  function putByte(w, b) {
    if (b === 0) { put(w, 1); put(w, 1); } else if (b === 1) { put(w, 1); put(w, 2); } else put(w, b);
  }
  function encodeString(w, s) {
    put(w, TAG_STRING);
    for (var i = 0; i < s.length; i++) {
      var u = unitAt(s, i);
      putByte(w, u >> 8); putByte(w, u & 0xFF);
    }
    put(w, 0);
  }
  function encodeBytes(w, bytes) {
    put(w, TAG_BINARY);
    for (var i = 0; i < bytes.length; i++) putByte(w, bytes[i]);
    put(w, 0);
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
    var w = Units();
    return writeKey(w, input, seen, 0) ? text(w) : null;
  }
  // Arrays nest at most MAX_DEPTH deep (genet-idb `key::MAX_DEPTH`).
  var MAX_DEPTH = 1000;
  function writeKey(w, input, seen, depth) {
    if (typeof input === 'number') {
      if (input !== input) return false;
      encodeFloat(w, TAG_NUMBER, input);
      return true;
    }
    if (typeof input === 'string') { encodeString(w, input); return true; }
    if (!isObject(input)) return false;
    if (seen && call(setHas, seen, input)) return false;
    var ms;
    try { ms = call(dateGetTime, input); } catch (notDate) { ms = undefined; }
    if (ms !== undefined) {
      if (ms !== ms) return false;
      encodeFloat(w, TAG_DATE, ms);
      return true;
    }
    var kind = bufferSourceKind(input);
    if (kind === 'view' || kind === 'buffer') {
      var bytes = bufferSourceBytes(input);
      if (bytes === null) return false;
      encodeBytes(w, bytes);
      return true;
    }
    if (kind === 'shared') return false;
    if (isArray(input)) {
      if (depth >= MAX_DEPTH) return false;
      var len = toLength(input.length);
      if (!seen) seen = new SetCtor();
      call(setAdd, seen, input);
      put(w, TAG_ARRAY);
      for (var index = 0; index < len; index++) {
        if (!apply(hasOwn, input, [index])) return false;
        if (!writeKey(w, input[index], seen, depth + 1)) return false;
      }
      put(w, 0);
      return true;
    }
    return false;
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
  // Walk an escaped body to its terminator, handing each byte to `sink`;
  // returns the byte count.
  function readBody(encoded, at, sink, target) {
    for (var n = 0; ; n++) {
      var b = unitAt(encoded, at.i++);
      if (b === 0) return n;
      if (b === 1) b = unitAt(encoded, at.i++) - 1;
      if (sink) sink(target, n, b);
    }
  }
  function byteInto(view, n, b) { view[n] = b; }
  function unitInto(w, n, b) {
    if (n & 1) put(w, w.high | b); else w.high = b << 8;
  }
  function readKey(encoded, at) {
    var tag = unitAt(encoded, at.i++);
    if (tag === TAG_NUMBER || tag === TAG_DATE) {
      var negative = !(unitAt(encoded, at.i) & 0x80);
      for (var i = 0; i < 8; i++) {
        var b = unitAt(encoded, at.i + i);
        floatBytes[i] = negative ? (~b & 0xFF) : (i === 0 ? b & 0x7F : b);
      }
      at.i += 8;
      var number = apply(getFloat64, floatView, [0, false]);
      return tag === TAG_NUMBER ? number : new NativeDate(number);
    }
    if (tag === TAG_STRING) {
      var w = Units();
      readBody(encoded, at, unitInto, w);
      return text(w);
    }
    if (tag === TAG_BINARY) {
      var start = at.i, buffer = new NativeArrayBuffer(readBody(encoded, at, null, null));
      at.i = start;
      readBody(encoded, at, byteInto, new U8(buffer));
      return buffer;
    }
    var items = [];
    while (unitAt(encoded, at.i) !== 0) append(items, readKey(encoded, at));
    at.i++;
    return items;
  }
  function compare(a, b) { return a < b ? -1 : a > b ? 1 : 0; }

  // ---- IDBKeyRange ----
  // A range is a value, not a database handle. Its immutable bounds can
  // be consumed in any realm of this agent without running page getters.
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
})
