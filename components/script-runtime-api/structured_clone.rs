use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use script_engine_api::{CallCx, NativeFn, ScriptEngine};

struct BytesToBase64;
impl<E: ScriptEngine> NativeFn<E> for BytesToBase64 {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let array = cx.arg(0);
        let bytes = cx.copy_uint8_array(&array)?;
        cx.make_string(&STANDARD.encode(bytes))
    }
}

struct Base64Into;
impl<E: ScriptEngine> NativeFn<E> for Base64Into {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (arg, target) = (cx.arg(0), cx.arg(1));
        let text = cx.value_to_string(&arg)?;
        let bytes = STANDARD
            .decode(text)
            .map_err(|e| format!("clone record bytes: {e}"));
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(message) => return Err(cx.error(&message)),
        };
        cx.write_byte_array(&target, &bytes)?;
        Ok(cx.undefined())
    }
}

pub(crate) fn install_structured_clone_surface<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<BytesToBase64>("__scBytesToBase64", 1)?;
    engine.set_function::<Base64Into>("__scBase64Into", 2)?;
    engine.eval(STRUCTURED_CLONE_BOOTSTRAP)?;
    engine.eval("delete globalThis.__scBytesToBase64; delete globalThis.__scBase64Into;")?;
    Ok(())
}

const STRUCTURED_CLONE_BOOTSTRAP: &str = r#"
(function() {
  'use strict';
  var objectCreate = Object.create, objectDefine = Object.defineProperty;
  var ownDescriptor = Object.getOwnPropertyDescriptor, ownNames = Reflect.ownKeys;
  var isEnumerable = Object.prototype.propertyIsEnumerable;
  function ownEnumerable(o, key) { return Reflect.apply(isEnumerable, o, [key]); }
  var setPrototype = Object.setPrototypeOf, freezeObject = Object.freeze;
  var hasOwn = Object.prototype.hasOwnProperty, apply = Reflect.apply;
  var NativeArray = Array, isArray = Array.isArray, NativeMap = Map;
  var mapGet = Map.prototype.get, mapSet = Map.prototype.set;
  var NativeSet = Set, setAdd = Set.prototype.add;
  var domNodes = globalThis.__agentTimers.domNodes, hasDOMNode = WeakSet.prototype.has;
  var NativeBoolean = Boolean, NativeNumber = Number, NativeString = String;
  var NativeObject = Object, NativeDate = Date, NativeRegExp = RegExp;
  var NativeDataView = DataView, NativeUint8Array = Uint8Array;
  var FormOps = globalThis.__formsPrivate;
  var NativeBlob = FormOps.Blob, NativeFile = FormOps.File;
  var NativeBigInt = globalThis.BigInt, NativeDOMException = DOMException;
  var jsonParse = JSON.parse, jsonStringify = JSON.stringify;
  var bytesToBase64 = globalThis.__scBytesToBase64, base64Into = globalThis.__scBase64Into;
  var isStream;
  function defineData(target, key, value, writable, configurable) {
    var descriptor = objectCreate(null);
    descriptor.value = value;
    descriptor.enumerable = true;
    descriptor.writable = !!writable;
    descriptor.configurable = !!configurable;
    objectDefine(target, key, descriptor);
  }
  function tag(v) { return Object.prototype.toString.call(v); }
  function dataClone(what) {
    return new NativeDOMException(what + " could not be cloned.", "DataCloneError");
  }

  var transferables = [];
  globalThis.__sc_registerTransferable = function(entry) { transferables.push(entry); };
  var uncloneables = [];
  globalThis.__sc_registerUncloneable = function(ctor, name) { uncloneables.push({ ctor: ctor, name: name }); };
  var serializables = [globalThis.__cloneDOMException]; delete globalThis.__cloneDOMException;
  globalThis.__sc_registerSerializable = function(entry) { serializables.push(entry); };
  var goal = { wire: false, storage: false }, incoming = null, wireHooks = [];
  globalThis.__sc_onWireBegin = function(fn) { wireHooks.push(fn); };
  function serializableFor(v) {
    for (var i = 0; i < serializables.length; i++) {
      if (serializables[i].is(v)) return serializables[i];
    }
    return null;
  }
  function serializableForTag(t) {
    for (var i = 0; i < serializables.length; i++) {
      if (serializables[i].tag === t) return serializables[i];
    }
    return null;
  }
  function transferableFor(v) {
    for (var i = 0; i < transferables.length; i++) {
      if (v instanceof transferables[i].ctor) return transferables[i];
    }
    return null;
  }

  var ERROR_NAMES = {
    Error: 1, EvalError: 1, RangeError: 1, ReferenceError: 1,
    SyntaxError: 1, TypeError: 1, URIError: 1
  };
  var VIEWS = ['Int8Array', 'Uint8Array', 'Uint8ClampedArray', 'Int16Array', 'Uint16Array',
               'Int32Array', 'Uint32Array', 'Float16Array', 'Float32Array', 'Float64Array',
               'BigInt64Array', 'BigUint64Array', 'DataView'];
  var viewConstructors = objectCreate(null), errorConstructors = objectCreate(null);
  for (var vi = 0; vi < VIEWS.length; vi++) viewConstructors[VIEWS[vi]] = globalThis[VIEWS[vi]];
  var errorNames = Object.keys(ERROR_NAMES);
  for (var ei = 0; ei < errorNames.length; ei++) errorConstructors[errorNames[ei]] = globalThis[errorNames[ei]];
  function viewKind(v) {
    for (var i = 0; i < VIEWS.length; i++) {
      var C = globalThis[VIEWS[i]];
      if (C && v instanceof C) return VIEWS[i];
    }
    return null;
  }

  function copyBuffer(buf) {
    return buf.slice(0);
  }

  function ownKeys(o) {
    var keys = Object.keys(o), out = [];
    for (var i = 0; i < keys.length; i++) {
      var d = Object.getOwnPropertyDescriptor(o, keys[i]);
      if (d && d.enumerable) out.push(keys[i]);
    }
    return out;
  }

  function clone(v, memo, moved) {
    var t = typeof v;
    if (v === null || t === 'undefined' || t === 'boolean' || t === 'number' ||
        t === 'string' || t === 'bigint') {
      return v;
    }
    if (t === 'symbol') throw dataClone("A symbol");
    if (t === 'function') throw dataClone("A function");

    if (isStream(v)) throw dataClone("A stream");
    if (moved.has(v)) return moved.get(v);
    if (memo.has(v)) return memo.get(v);

    var out;
    if (FormOps.isBlob(v)) {
      var blob = FormOps.blob(v);
      out = FormOps.isFile(v)
        ? FormOps.file(blob.bytes, blob.name, blob.type, blob.lastModified)
        : FormOps.makeBlob(blob.bytes, blob.type);
      memo.set(v, out); return out;
    }
    if (FormOps.isList(v)) {
      var files = FormOps.listValues(v), copied = [];
      for (var fi = 0; fi < files.length; fi++) copied[fi] = clone(files[fi], memo, moved);
      out = FormOps.makeList(copied); memo.set(v, out); return out;
    }
    var sz = serializableFor(v);
    if (sz) { out = sz.clone(v); memo.set(v, out); return out; }

    var kind = tag(v);

    if (kind === '[object Boolean]') { out = new Boolean(v.valueOf()); memo.set(v, out); return out; }
    if (kind === '[object Number]') { out = new Number(v.valueOf()); memo.set(v, out); return out; }
    if (kind === '[object String]') { out = new String(v.valueOf()); memo.set(v, out); return out; }
    if (kind === '[object BigInt]') { out = Object(v.valueOf()); memo.set(v, out); return out; }
    if (kind === '[object Date]') { out = new Date(v.getTime()); memo.set(v, out); return out; }
    if (kind === '[object RegExp]') {
      out = new RegExp(v.source, v.flags);
      memo.set(v, out);
      return out;
    }

    if (v instanceof ArrayBuffer) {
      out = copyBuffer(v);
      memo.set(v, out);
      return out;
    }
    var vk = viewKind(v);
    if (vk) {
      var buf = clone(v.buffer, memo, moved);
      out = (vk === 'DataView')
        ? new DataView(buf, v.byteOffset, v.byteLength)
        : new globalThis[vk](buf, v.byteOffset, v.length);
      memo.set(v, out);
      return out;
    }

    var tr = transferableFor(v);
    if (tr) throw dataClone("A " + (tr.name || 'transferable'));
    for (var ui = 0; ui < uncloneables.length; ui++) {
      if (v instanceof uncloneables[ui].ctor) throw dataClone("A " + uncloneables[ui].name);
    }

    if (kind === '[object Map]') {
      out = new Map();
      memo.set(v, out);
      v.forEach(function(val, key) { out.set(clone(key, memo, moved), clone(val, memo, moved)); });
      copyExtraProps(v, out, memo, moved, null);
      return out;
    }
    if (kind === '[object Set]') {
      out = new Set();
      memo.set(v, out);
      v.forEach(function(val) { out.add(clone(val, memo, moved)); });
      copyExtraProps(v, out, memo, moved, null);
      return out;
    }
    if (Array.isArray(v)) {
      out = new Array(v.length);
      memo.set(v, out);
      for (var i = 0; i < v.length; i++) {
        if (ownEnumerable(v, i)) out[i] = clone(v[i], memo, moved);
      }
      copyExtraProps(v, out, memo, moved, /^(?:0|[1-9][0-9]*)$/);
      return out;
    }
    if (v instanceof Error && ERROR_NAMES[v.name]) {
      var C = globalThis[v.name] || Error;
      var hasMessage = Object.prototype.hasOwnProperty.call(v, 'message');
      out = hasMessage ? new C(String(v.message)) : new C();
      if (!hasMessage && Object.prototype.hasOwnProperty.call(out, 'message')) {
        try { delete out.message; } catch (e) {}
      }
      out.name = v.name;
      memo.set(v, out);
      if (Object.prototype.hasOwnProperty.call(v, 'cause')) {
        out.cause = clone(v.cause, memo, moved);
      }
      if (typeof v.stack === 'string') out.stack = v.stack;
      return out;
    }

    if (isPlatformObject(v)) {
      throw dataClone("An object of type " + (v.constructor && v.constructor.name ? v.constructor.name : kind));
    }
    out = {};
    memo.set(v, out);
    copyExtraProps(v, out, memo, moved, null);
    return out;
  }

  function isPlatformObject(v) {
    if (v === globalThis) return true;
    if (apply(hasDOMNode, domNodes, [v])) return true;
    if (globalThis.Event && v instanceof globalThis.Event) return true;
    if (globalThis.EventTarget && v instanceof globalThis.EventTarget) return true;
    if (globalThis.Promise && v instanceof globalThis.Promise) return true;
    return false;
  }

  function copyExtraProps(src, dst, memo, moved, skip) {
    var keys = ownKeys(src);
    for (var i = 0; i < keys.length; i++) {
      if (skip && skip.test(keys[i])) continue;
      dst[keys[i]] = clone(src[keys[i]], memo, moved);
    }
  }

  function performTransfer(list) {
    var moved = new Map();
    if (list === undefined || list === null) return moved;
    if (typeof list !== 'object' || typeof list.length !== 'number') {
      throw new TypeError("transfer list is not a sequence");
    }
    var seen = new Set();
    for (var i = 0; i < list.length; i++) {
      var item = list[i];
      if (item === null || typeof item !== 'object') throw dataClone("A non-transferable value");
      if (seen.has(item)) throw dataClone("A duplicate transfer entry");
      seen.add(item);
      if (item instanceof ArrayBuffer) {
        if (item.byteLength === 0 && item.__detached) throw dataClone("A detached ArrayBuffer");
        var adopted = null;
        if (typeof item.transfer === 'function') {
          try { adopted = item.transfer(); } catch (e) { adopted = null; }
        }
        if (adopted === null) {
          adopted = item.slice(0);
          try {
            Object.defineProperty(item, 'byteLength', { value: 0, configurable: true });
            Object.defineProperty(item, '__detached', { value: true, configurable: true });
          } catch (e) {}
        }
        moved.set(item, adopted);
        continue;
      }
      var tr = transferableFor(item);
      if (!tr) throw dataClone("An object of type " + (item.constructor && item.constructor.name ? item.constructor.name : 'Object'));
      moved.set(item, tr.transfer(item));
    }
    return moved;
  }

  globalThis.__structuredClone = function(value, transfer) {
    var moved = performTransfer(transfer);
    return clone(value, new Map(), moved);
  };

  globalThis.structuredClone = function(value, options) {
    if (arguments.length === 0) throw new TypeError("structuredClone requires a value");
    var transfer = (options && options.transfer !== undefined) ? options.transfer : undefined;
    return globalThis.__structuredClone(value, transfer);
  };

  function inertRecord(value, memo) {
    if (value === null || typeof value === 'undefined' || typeof value === 'string' ||
        typeof value === 'number' || typeof value === 'boolean') return value;
    if (typeof value !== 'object') throw dataClone('An executable clone record');
    var cached = apply(mapGet, memo, [value]);
    if (cached !== undefined) return cached;
    var array = isArray(value), out;
    if (array) {
      var length = ownDescriptor(value, 'length');
      if (!length || !apply(hasOwn, length, ['value'])) throw dataClone('An accessor clone record');
      out = new NativeArray(length.value);
      setPrototype(out, null);
    } else {
      out = objectCreate(null);
    }
    apply(mapSet, memo, [value, out]);
    var keys = ownNames(value);
    for (var i = 0; i < keys.length; i++) {
      var key = keys[i];
      if (typeof key !== 'string') throw dataClone('A symbol clone record key');
      if (array && key === 'length') continue;
      var descriptor = ownDescriptor(value, key);
      if (!descriptor || !apply(hasOwn, descriptor, ['value'])) throw dataClone('An accessor clone record');
      defineData(out, key, inertRecord(descriptor.value, memo), false, false);
    }
    return freezeObject(out);
  }

  function numOut(n) {
    if (n === Infinity) return '+I';
    if (n === -Infinity) return '-I';
    if (n !== n) return 'N';
    if (n === 0 && 1 / n === -Infinity) return '-0';
    return n;
  }
  function numIn(n) {
    if (typeof n === 'number') return n;
    if (n === '+I') return Infinity;
    if (n === '-I') return -Infinity;
    if (n === '-0') return -0;
    return NaN;
  }
  function b64(bytes) {
    return bytesToBase64(bytes instanceof NativeUint8Array ? bytes : new NativeUint8Array(bytes));
  }
  function unb64(s) {
    var n = s.length, pad = n && s[n - 1] === '=' ? (s[n - 2] === '=' ? 2 : 1) : 0;
    var u = new NativeUint8Array((n >> 2) * 3 - pad);
    base64Into(s, u);
    return u;
  }

  function codecForTag(t) {
    for (var i = 0; i < transferables.length; i++) {
      if (transferables[i].tag === t) return transferables[i];
    }
    return null;
  }

  function ser(v, h, memo, moved) {
    var t = typeof v;
    if (v === undefined) return ['u'];
    if (v === null) return ['z'];
    if (t === 'boolean') return ['b', v];
    if (t === 'number') return ['d', numOut(v)];
    if (t === 'string') return ['s', v];
    if (t === 'bigint') return ['g', String(v)];
    if (t === 'symbol') throw dataClone("A symbol");
    if (t === 'function') throw dataClone("A function");
    var target = (moved.has(v) && !isTransferableObject(v)) ? moved.get(v) : v;
    if (memo.has(target)) return ['r', memo.get(target)];
    var idx = h.length;
    h.push(null);
    memo.set(target, idx);
    h[idx] = serNode(target, h, memo, moved, moved.has(v));
    return ['r', idx];
  }

  function isTransferableObject(v) {
    return transferableFor(v) !== null;
  }

  function serNode(v, h, memo, moved, transferred) {
    if (isStream(v)) throw dataClone("A stream");
    if (FormOps.isBlob(v)) {
      var blob = FormOps.blob(v), rec = { t: 'BL', b: b64(blob.bytes), ty: blob.type };
      if (FormOps.isFile(v)) { rec.n = blob.name; rec.lm = blob.lastModified; }
      return rec;
    }
    if (FormOps.isList(v)) {
      var files = FormOps.listValues(v), values = [];
      for (var fi = 0; fi < files.length; fi++) values[fi] = ser(files[fi], h, memo, moved);
      return { t: 'FL', p: values };
    }
    var kind = tag(v);
    if (kind === '[object Boolean]') return { t: 'B', v: v.valueOf() };
    if (kind === '[object Number]') return { t: 'N', v: numOut(v.valueOf()) };
    if (kind === '[object String]') return { t: 'S', v: v.valueOf() };
    if (kind === '[object BigInt]') return { t: 'G', v: String(v.valueOf()) };
    if (kind === '[object Date]') return { t: 'D', v: v.getTime() };
    if (kind === '[object RegExp]') return { t: 'R', s: v.source, f: v.flags };
    if (v instanceof ArrayBuffer) return { t: 'AB', b: b64(new Uint8Array(v)) };
    var vk = viewKind(v);
    if (vk) {
      return {
        t: 'TV', k: vk, o: v.byteOffset,
        l: (vk === 'DataView') ? v.byteLength : v.length,
        buf: ser(v.buffer, h, memo, moved)
      };
    }
    var tr = transferableFor(v);
    if (!(tr && transferred)) {
      var sz = serializableFor(v);
      if (sz) return { t: 'Z', x: sz.tag, d: sz.serialize(v, goal.wire, goal.storage, b64) };
    }
    if (tr) {
      if (!transferred || !tr.serialize) throw dataClone("A " + (tr.name || 'transferable'));
      return { t: 'X', x: tr.tag, d: tr.serialize(v, goal.wire) };
    }
    if (kind === '[object Map]') {
      var mp = [];
      var recM = { t: 'M', p: mp, x2: [] };
      v.forEach(function(val, key) { mp.push([ser(key, h, memo, moved), ser(val, h, memo, moved)]); });
      recM.x2 = serProps(v, h, memo, moved, null);
      return recM;
    }
    if (kind === '[object Set]') {
      var st = [];
      v.forEach(function(val) { st.push(ser(val, h, memo, moved)); });
      return { t: 'E', p: st, x2: serProps(v, h, memo, moved, null) };
    }
    if (Array.isArray(v)) {
      var items = [];
      for (var i = 0; i < v.length; i++) {
        if (ownEnumerable(v, i)) items.push([String(i), ser(v[i], h, memo, moved)]);
      }
      return { t: 'A', n: v.length, p: items.concat(serProps(v, h, memo, moved, /^(?:0|[1-9][0-9]*)$/)) };
    }
    if (v instanceof Error && ERROR_NAMES[v.name]) {
      var recE = { t: 'ER', n: v.name };
      if (Object.prototype.hasOwnProperty.call(v, 'message')) recE.m = String(v.message);
      if (Object.prototype.hasOwnProperty.call(v, 'cause')) recE.c = ser(v.cause, h, memo, moved);
      if (typeof v.stack === 'string') recE.st = v.stack;
      return recE;
    }
    if (isPlatformObject(v)) {
      throw dataClone("An object of type " + (v.constructor && v.constructor.name ? v.constructor.name : kind));
    }
    return { t: 'O', p: serProps(v, h, memo, moved, null) };
  }

  function serProps(src, h, memo, moved, skip) {
    var keys = ownKeys(src), out = [];
    for (var i = 0; i < keys.length; i++) {
      if (skip && skip.test(keys[i])) continue;
      out.push([keys[i], ser(src[keys[i]], h, memo, moved)]);
    }
    return out;
  }

  function des(val, h, cache) {
    var t = val[0];
    if (t === 'u') return undefined;
    if (t === 'z') return null;
    if (t === 'b') return val[1];
    if (t === 'd') return numIn(val[1]);
    if (t === 's') return val[1];
    if (t === 'g') return (typeof NativeBigInt === 'function') ? NativeBigInt(val[1]) : NativeNumber(val[1]);
    if (t === 'r') return desNode(val[1], h, cache);
    return undefined;
  }

  function desNode(i, h, cache) {
    if (cache[i] !== undefined) return cache[i];
    var r = h[i], out;
    switch (r.t) {
      case 'B': return (cache[i] = new NativeBoolean(r.v));
      case 'N': return (cache[i] = new NativeNumber(numIn(r.v)));
      case 'S': return (cache[i] = new NativeString(r.v));
      case 'G': return (cache[i] = NativeObject((typeof NativeBigInt === 'function') ? NativeBigInt(r.v) : NativeNumber(r.v)));
      case 'D': return (cache[i] = new NativeDate(r.v));
      case 'R': return (cache[i] = new NativeRegExp(r.s, r.f));
      case 'AB': return (cache[i] = unb64(r.b).buffer);
      case 'TV': {
        var buf = des(r.buf, h, cache);
        out = (r.k === 'DataView') ? new NativeDataView(buf, r.o, r.l) : new viewConstructors[r.k](buf, r.o, r.l);
        return (cache[i] = out);
      }
      case 'FL': {
        var files = [];
        for (var fi = 0; fi < r.p.length; fi++) files[fi] = des(r.p[fi], h, cache);
        return (cache[i] = FormOps.makeList(files));
      }
      case 'BL': {
        var bytes = unb64(r.b);
        out = (r.n !== undefined && NativeFile)
          ? FormOps.file(bytes, r.n, r.ty, r.lm)
          : FormOps.makeBlob(bytes, r.ty);
        return (cache[i] = out);
      }
      case 'Z': {
        var sCodec = serializableForTag(r.x);
        if (!sCodec) throw dataClone("An unknown platform object");
        return (cache[i] = sCodec.deserialize(r.d, incoming, unb64));
      }
      case 'X': {
        var codec = codecForTag(r.x);
        if (!codec || !codec.deserialize) throw dataClone("An unknown transferable");
        return (cache[i] = codec.deserialize(r.d, incoming));
      }
      case 'M':
        out = new NativeMap(); cache[i] = out;
        for (var mi = 0; mi < r.p.length; mi++) apply(mapSet, out, [des(r.p[mi][0], h, cache), des(r.p[mi][1], h, cache)]);
        desProps(r.x2, out, h, cache);
        return out;
      case 'E':
        out = new NativeSet(); cache[i] = out;
        for (var si = 0; si < r.p.length; si++) apply(setAdd, out, [des(r.p[si], h, cache)]);
        desProps(r.x2, out, h, cache);
        return out;
      case 'A':
        out = new NativeArray(r.n); cache[i] = out;
        desProps(r.p, out, h, cache);
        return out;
      case 'ER': {
        var C = errorConstructors[r.n] || errorConstructors.Error;
        out = (r.m !== undefined) ? new C(r.m) : new C();
        if (r.m === undefined && apply(hasOwn, out, ['message'])) {
          try { delete out.message; } catch (e) {}
        }
        defineData(out, 'name', r.n, true, true);
        cache[i] = out;
        if (r.c !== undefined) defineData(out, 'cause', des(r.c, h, cache), true, true);
        if (typeof r.st === 'string') defineData(out, 'stack', r.st, true, true);
        return out;
      }
      default:
        out = {}; cache[i] = out;
        desProps(r.p, out, h, cache);
        return out;
    }
  }

  function desProps(pairs, dst, h, cache) {
    for (var i = 0; i < pairs.length; i++) {
      defineData(dst, pairs[i][0], des(pairs[i][1], h, cache), true, true);
    }
  }

  function serialize(value, transfer, toWire, forStorage) {
    var outer = goal;
    goal = { wire: toWire, storage: forStorage };
    try {
      if (toWire) for (var i = 0; i < wireHooks.length; i++) wireHooks[i]();
      var h = [], moved = performTransfer(transfer);
      var root = ser(value, h, new Map(), moved);
      return inertRecord({ r: root, h: h }, new NativeMap());
    } finally {
      goal = outer;
    }
  }
  globalThis.__scSerializeRecord = function(value, transfer) {
    return serialize(value, transfer, false, false);
  };
  globalThis.__scSerializeForStorage = function(value) {
    return serialize(value, undefined, false, true);
  };

  function deserializeRecord(record) {
    var rec = inertRecord(record, new NativeMap());
    var cache = new NativeArray(rec.h.length);
    setPrototype(cache, null);
    return des(rec.r, rec.h, cache);
  }
  globalThis.__scDeserializeRecord = deserializeRecord;

  globalThis.__scSerialize = function(value, transfer, toWire) {
    return jsonStringify(serialize(value, transfer, !!toWire, false));
  };
  globalThis.__scDeserialize = function(text, token) {
    var outer = incoming;
    incoming = token === undefined ? null : token;
    try {
      return deserializeRecord(jsonParse(text));
    } finally {
      incoming = outer;
    }
  };
  isStream = globalThis.__finishStreamsClone(globalThis.__structuredClone);
})();
"#;
