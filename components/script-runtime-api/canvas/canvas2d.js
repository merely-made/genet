// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

// Canvas 2D for window and worker realms: CanvasRenderingContext2D,
// OffscreenCanvasRenderingContext2D, Path2D, CanvasGradient, CanvasPattern,
// CanvasFilter, TextMetrics and ImageData. Script converts arguments and throws; drawing
// is recorded as [opcode, args...] in a Float64Array that the host decodes
// (genet-canvas2d's cmd.rs) at flush points and at the end of each task.
// One script: paint, filters and context bindings follow this prelude.
(function() {
  'use strict';
  var O = Object, F64 = Float64Array, U8 = Uint8Array, U8C = Uint8ClampedArray;
  var define = O.defineProperty, create = O.create, apply = Reflect.apply;
  var isFinite = Number.isFinite, trunc = Math.trunc, abs = Math.abs;
  var cos = Math.cos, sin = Math.sin;
  var wmGet = WeakMap.prototype.get, wmSet = WeakMap.prototype.set, wmHas = WeakMap.prototype.has;
  function get(map, key) { return apply(wmGet, map, [key]); }
  function set(map, key, value) { apply(wmSet, map, [key, value]); return value; }
  function has(map, key) { return apply(wmHas, map, [key]); }
  var join = Array.prototype.join, push = Array.prototype.push;
  var microtask = globalThis.queueMicrotask;
  var DOMExceptionCtor = globalThis.DOMException;
  function domError(name, message) { return new DOMExceptionCtor(message, name); }

  var native = create(null);
  ['Create', 'Run', 'Color', 'Filter', 'Font', 'ReleaseImage', 'Image', 'Placeholder', 'Restore'].forEach(function(name) {
    var key = '__canvas2d' + name;
    native[name] = globalThis[key];
    if (typeof native[name] !== 'function' || !delete globalThis[key])
      throw new TypeError('Canvas native was not hidden');
  });
  var agent = globalThis.__agentTimers || {};
  var bridge = agent.canvas2dBridge || null;
  if (bridge) delete agent.canvas2dBridge;
  var isWindow = globalThis.window === globalThis && typeof globalThis.HTMLCanvasElement === 'function';

  // Opcodes and queries (genet-canvas2d cmd.rs, canvas/natives.rs).
  var OP = {
    SAVE: 1, RESTORE: 2, RESET: 3, SET_TRANSFORM: 4, SET_ALPHA: 5, SET_COMPOSITE: 6,
    SET_LINE_WIDTH: 7, SET_LINE_CAP: 8, SET_LINE_JOIN: 9, SET_MITER_LIMIT: 10, SET_DASH: 11,
    SET_DASH_OFFSET: 12, SET_SHADOW: 13, SET_STYLE_COLOR: 14, SET_STYLE_GRADIENT: 15,
    SET_STYLE_PATTERN: 16, SET_SMOOTHING: 17, SET_FONT: 18, SET_TEXT_ENUM: 19, SET_SPACING: 20,
    SET_LANG: 21, SET_FILTER: 22, BEGIN_LAYER: 23, END_LAYER: 24, BEGIN_PATH: 30, MOVE_TO: 31, LINE_TO: 32, QUAD_TO: 33,
    BEZIER_TO: 34, ARC: 35, ARC_TO: 36, ELLIPSE: 37, RECT: 38, ROUND_RECT: 39, CLOSE: 40,
    ADD_PATH: 41, FILL: 50, STROKE: 51, CLIP: 52, FILL_RECT: 53, STROKE_RECT: 54,
    CLEAR_RECT: 55, FILL_TEXT: 56, STROKE_TEXT: 57, DRAW_IMAGE: 58
  };
  var Q = { NONE: 0, GET_IMAGE_DATA: 1, PUT_IMAGE_DATA: 2, MEASURE: 3, POINT_IN_PATH: 4,
    POINT_IN_STROKE: 5, RESIZE: 6, SNAPSHOT: 7, RELEASE: 8, CLEAR: 9, TAINT: 10 };
  var COMPOSITE = ['source-over', 'source-in', 'source-out', 'source-atop', 'destination-over',
    'destination-in', 'destination-out', 'destination-atop', 'lighter', 'copy', 'xor',
    'multiply', 'screen', 'overlay', 'darken', 'lighten', 'color-dodge', 'color-burn',
    'hard-light', 'soft-light', 'difference', 'exclusion', 'hue', 'saturation', 'color',
    'luminosity', 'clear'];
  var CAPS = ['butt', 'round', 'square'], JOINS = ['round', 'bevel', 'miter'];
  var TEXT_ENUMS = [
    ['textAlign', ['start', 'end', 'left', 'right', 'center']],
    ['textBaseline', ['top', 'hanging', 'middle', 'alphabetic', 'ideographic', 'bottom']],
    ['direction', ['ltr', 'rtl', 'inherit']],
    ['fontKerning', ['auto', 'normal', 'none']],
    ['fontStretch', ['ultra-condensed', 'extra-condensed', 'condensed', 'semi-condensed',
      'normal', 'semi-expanded', 'expanded', 'extra-expanded', 'ultra-expanded']],
    ['fontVariantCaps', ['normal', 'small-caps', 'all-small-caps', 'petite-caps',
      'all-petite-caps', 'unicase', 'titling-caps']],
    ['textRendering', ['auto', 'optimizeSpeed', 'optimizeLegibility', 'geometricPrecision']]
  ];
  var QUALITY = ['low', 'medium', 'high'];
  var REPETITION = ['repeat', 'repeat-x', 'repeat-y', 'no-repeat'];

  // WebIDL conversions.
  function num(v) { return +v; }
  function finiteDouble(v, what) {
    var n = +v;
    if (!isFinite(n)) throw new TypeError(what + ' is not a finite number');
    return n;
  }
  function enforceLong(v, what) {
    var n = +v;
    if (!isFinite(n)) throw new TypeError(what + ' is not a finite number');
    n = trunc(n);
    if (n < -2147483648 || n > 2147483647) throw new TypeError(what + ' is out of range');
    return n;
  }
  function enforceUnsignedLong(v, what) {
    var n = +v;
    if (!isFinite(n)) throw new TypeError(what + ' is not a finite number');
    n = trunc(n);
    if (n < 0 || n > 4294967295) throw new TypeError(what + ' is out of range');
    return n;
  }
  function needs(args, count, name) {
    if (args.length < count)
      throw new TypeError(name + ': ' + count + ' arguments required, but only ' + args.length + ' present.');
  }
  function enumValue(v, list, what) {
    var s = String(v);
    if (list.indexOf(s) === -1) throw new TypeError("'" + s + "' is not a valid " + what);
    return s;
  }
  function fillRule(v) {
    return v === undefined ? 0 : enumValue(v, ['nonzero', 'evenodd'], 'CanvasFillRule') === 'evenodd' ? 1 : 0;
  }

  // Colours parse in the host; four f64 come back through a scratch buffer.
  var scratch = new F64(12), scratchBytes = new U8(scratch.buffer);
  function parseColor(text) {
    var css = native.Color(String(text), scratchBytes);
    return css === null ? null : { css: css, rgba: [scratch[0], scratch[1], scratch[2], scratch[3]] };
  }

  // ----- Records ---------------------------------------------------------
  var MAX_BUFFER = 1 << 16;
  var records = new WeakMap();
  var pending = [];
  var flushQueued = false;

  function defaultState() {
    return {
      matrix: [1, 0, 0, 1, 0, 0], fill: { css: '#000000', rgba: [0, 0, 0, 1] },
      stroke: { css: '#000000', rgba: [0, 0, 0, 1] }, fillSent: -1, strokeSent: -1,
      globalAlpha: 1, composite: 'source-over', lineWidth: 1, lineCap: 'butt', lineJoin: 'miter',
      miterLimit: 10, dash: [], dashOffset: 0, shadowOffsetX: 0, shadowOffsetY: 0, shadowBlur: 0,
      shadowColor: { css: 'rgba(0, 0, 0, 0)', rgba: [0, 0, 0, 0] }, font: '10px sans-serif',
      textAlign: 'start', textBaseline: 'alphabetic', direction: 'inherit', fontKerning: 'auto',
      fontStretch: 'normal', fontVariantCaps: 'normal', textRendering: 'auto',
      letterSpacing: '0px', wordSpacing: '0px', lang: 'inherit', filter: 'none', filterTaints: false, liveFilter: null,
      imageSmoothingEnabled: true, imageSmoothingQuality: 'low'
    };
  }
  function copyState(s) {
    var c = O.assign({}, s);
    c.matrix = s.matrix.slice();
    c.dash = s.dash.slice();
    return c;
  }

  function newRecord(canvas, ref, id, attributes) {
    return { canvas: canvas, ref: ref, id: id, attributes: attributes, buf: new F64(256), len: 0,
      strs: [], strLen: 0, state: defaultState(), stack: [], layerDepth: 0, queued: false, temp: [], lost: false,
      // The bitmap's origin-clean flag, cleared for good by drawing a
      // non-origin-clean image or pattern.
      tainted: false };
  }
  function record(context) {
    var rec = get(records, context);
    if (!rec) throw new TypeError('Illegal invocation');
    return rec;
  }
  function reserve(rec, n) {
    if (rec.len + n > rec.buf.length) {
      if (rec.len + n > MAX_BUFFER && rec.len) flush(rec);
      if (rec.len + n > rec.buf.length) {
        var size = rec.buf.length;
        while (size < rec.len + n) size *= 2;
        var grown = new F64(size);
        grown.set(rec.buf.subarray(0, rec.len));
        rec.buf = grown;
      }
    }
    if (!rec.queued) {
      rec.queued = true;
      pending.push(rec);
      if (!flushQueued) { flushQueued = true; microtask(flushAll); }
    }
  }
  function emit(rec, values) {
    reserve(rec, values.length);
    rec.buf.set(values, rec.len);
    rec.len += values.length;
  }
  function str(rec, s) {
    var start = rec.strLen;
    rec.strs.push(s);
    rec.strLen += s.length;
    return [start, s.length];
  }
  function flushAll() {
    flushQueued = false;
    var list = pending;
    pending = [];
    for (var i = 0; i < list.length; i++) if (list[i].queued) flush(list[i]);
  }
  // Apply recorded commands, then answer `query` with its arguments.
  function flush(rec, query, a, b, c, d, e, f) {
    var values = rec.len ? rec.buf.subarray(0, rec.len) : null;
    var count = rec.len, strings = rec.strLen ? apply(join, rec.strs, ['']) : '';
    rec.len = 0; rec.strs = []; rec.strLen = 0; rec.queued = false;
    var answer = native.Run(rec.ref, rec.id, values, count, strings, query || Q.NONE, a, b, c, d, e, f);
    if (rec.temp.length) {
      var temp = rec.temp;
      rec.temp = [];
      for (var i = 0; i < temp.length; i++) native.ReleaseImage(temp[i]);
    }
    return answer;
  }

  function sendTransform(rec) { emit(rec, [OP.SET_TRANSFORM].concat(rec.state.matrix)); }
  function multiply(rec, t) {
    var m = rec.state.matrix;
    rec.state.matrix = [m[0] * t[0] + m[2] * t[1], m[1] * t[0] + m[3] * t[1],
      m[0] * t[2] + m[2] * t[3], m[1] * t[2] + m[3] * t[3],
      m[0] * t[4] + m[2] * t[5] + m[4], m[1] * t[4] + m[3] * t[5] + m[5]];
    sendTransform(rec);
  }
  function allFinite(list) {
    for (var i = 0; i < list.length; i++) if (!isFinite(list[i])) return false;
    return true;
  }

  // DOMMatrix2DInit and DOMMatrix, from geometry.js.
  var geometry = agent.geometry;
  function matrixInit(init) { return geometry.matrix2D(init); }
  function makeMatrix(m) { return geometry.makeMatrix(m); }

  // ----- Interfaces --------------------------------------------------------
  function method(proto, name, fn) {
    define(proto, name, { configurable: true, enumerable: true, writable: true, value: fn });
  }
  function attribute(proto, name, getter, setter) {
    var desc = { configurable: true, enumerable: true, get: getter };
    if (setter) desc.set = setter;
    define(proto, name, desc);
  }
  function exposeInterface(name, ctor) {
    define(ctor, 'prototype', { writable: false, configurable: false, enumerable: false });
    define(ctor.prototype, Symbol.toStringTag, { configurable: true, value: name });
    define(globalThis, name, { configurable: true, enumerable: false, writable: true, value: ctor });
  }
  function illegal() { throw new TypeError('Illegal constructor'); }
