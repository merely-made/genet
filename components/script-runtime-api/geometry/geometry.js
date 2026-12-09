// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

// Geometry Interfaces: DOMPointReadOnly, DOMPoint, DOMQuad,
// DOMMatrixReadOnly and DOMMatrix, with their structured serialization (and
// DOMRect's, which the shell bootstrap defines). Window and worker realms;
// the CSS string forms are Window-only, as the spec exposes them.
(function() {
  'use strict';
  var O = Object, create = O.create, define = O.defineProperty, apply = Reflect.apply;
  var isFinite = Number.isFinite, PI = Math.PI;
  var sin = Math.sin, cos = Math.cos, tan = Math.tan, atan2 = Math.atan2, sqrt = Math.sqrt;
  var F32 = Float32Array, F64 = Float64Array;
  var wmGet = WeakMap.prototype.get, wmSet = WeakMap.prototype.set, wmHas = WeakMap.prototype.has;
  function get(map, key) { return apply(wmGet, map, [key]); }
  function set(map, key, value) { apply(wmSet, map, [key, value]); return value; }
  function has(map, key) { return key !== null && typeof key === 'object' && apply(wmHas, map, [key]); }
  var NativeDOMException = DOMException, Rect = globalThis.DOMRect, RectReadOnly = globalThis.DOMRectReadOnly;
  var agent = globalThis.__agentTimers || {}, rectSlots = agent.rectSlots;
  delete agent.rectSlots;
  var isWindow = globalThis.window === globalThis;
  function num(v) {
    if (typeof v === 'symbol') throw new TypeError('Cannot convert a Symbol to a number');
    return +v;
  }
  function method(target, name, fn) {
    define(target, name, { configurable: true, enumerable: true, writable: true, value: fn });
  }
  function expose(name, ctor, parent) {
    if (parent) {
      ctor.prototype = create(parent.prototype);
      define(ctor.prototype, 'constructor', { configurable: true, writable: true, value: ctor });
      O.setPrototypeOf(ctor, parent);
    }
    define(ctor.prototype, Symbol.toStringTag, { configurable: true, value: name });
    define(ctor, 'prototype', { writable: false, configurable: false, enumerable: false });
    define(globalThis, name, { configurable: true, writable: true, enumerable: false, value: ctor });
  }
  function needsNew(target, name) {
    if (!target) throw new TypeError("Failed to construct '" + name + "': Please use the 'new' operator.");
  }
  function dictionary(v, name) {
    if (v === undefined || v === null) return {};
    if (typeof v !== 'object' && typeof v !== 'function') throw new TypeError(name + ' must be an object');
    return v;
  }
  function member(dict, key, fallback) {
    var v = dict[key];
    return v === undefined ? fallback : num(v);
  }

  // ----- DOMPointReadOnly / DOMPoint -----------------------------------------
  var points = new WeakMap();
  function pointSlot(self) {
    var s = get(points, self);
    if (!s) throw new TypeError('Illegal invocation');
    return s;
  }
  function makePoint(Ctor, x, y, z, w) {
    var p = create(Ctor.prototype);
    set(points, p, [x, y, z, w]);
    return p;
  }
  function pointInit(init) {
    var d = dictionary(init, 'DOMPointInit');
    return [member(d, 'w', 1), member(d, 'x', 0), member(d, 'y', 0), member(d, 'z', 0)];
  }
  function DOMPointReadOnly(x, y, z, w) {
    needsNew(new.target, 'DOMPointReadOnly');
    set(points, this, [x === undefined ? 0 : num(x), y === undefined ? 0 : num(y),
      z === undefined ? 0 : num(z), w === undefined ? 1 : num(w)]);
  }
  function DOMPoint(x, y, z, w) {
    needsNew(new.target, 'DOMPoint');
    set(points, this, [x === undefined ? 0 : num(x), y === undefined ? 0 : num(y),
      z === undefined ? 0 : num(z), w === undefined ? 1 : num(w)]);
  }
  expose('DOMPointReadOnly', DOMPointReadOnly);
  expose('DOMPoint', DOMPoint, DOMPointReadOnly);
  ['x', 'y', 'z', 'w'].forEach(function(name, i) {
    define(DOMPointReadOnly.prototype, name, { configurable: true, enumerable: true,
      get: function() { return pointSlot(this)[i]; } });
    define(DOMPoint.prototype, name, { configurable: true, enumerable: true,
      get: function() { return pointSlot(this)[i]; },
      set: function(v) { pointSlot(this)[i] = num(v); } });
  });
  function fromPoint(Ctor) {
    return function fromPoint(other) {
      var p = pointInit(other);
      return makePoint(Ctor, p[1], p[2], p[3], p[0]);
    };
  }
  method(DOMPointReadOnly, 'fromPoint', fromPoint(DOMPointReadOnly));
  method(DOMPoint, 'fromPoint', fromPoint(DOMPoint));
  method(DOMPointReadOnly.prototype, 'matrixTransform', function matrixTransform() {
    var p = pointSlot(this), m = matrixFromInit(arguments[0], false).m;
    return transformPoint(m, p);
  });
  method(DOMPointReadOnly.prototype, 'toJSON', function toJSON() {
    var p = pointSlot(this);
    return { x: p[0], y: p[1], z: p[2], w: p[3] };
  });
  function transformPoint(m, p) {
    var out = [0, 0, 0, 0];
    for (var r = 0; r < 4; r++) out[r] = m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r] * p[3];
    return makePoint(DOMPoint, out[0], out[1], out[2], out[3]);
  }

  // ----- DOMQuad -------------------------------------------------------------
  var quads = new WeakMap();
  function quadSlot(self) {
    var s = get(quads, self);
    if (!s) throw new TypeError('Illegal invocation');
    return s;
  }
  function makeQuad(list) {
    var q = create(DOMQuad.prototype);
    set(quads, q, list.map(function(p) { return makePoint(DOMPoint, p[0], p[1], p[2], p[3]); }));
    return q;
  }
  function initPoint(init) { var p = pointInit(init); return [p[1], p[2], p[3], p[0]]; }
  function DOMQuad(p1, p2, p3, p4) {
    needsNew(new.target, 'DOMQuad');
    var list = [p1, p2, p3, p4].map(initPoint);
    set(quads, this, list.map(function(p) { return makePoint(DOMPoint, p[0], p[1], p[2], p[3]); }));
  }
  expose('DOMQuad', DOMQuad);
  ['p1', 'p2', 'p3', 'p4'].forEach(function(name, i) {
    define(DOMQuad.prototype, name, { configurable: true, enumerable: true,
      get: function() { return quadSlot(this)[i]; } });
  });
  method(DOMQuad, 'fromRect', function fromRect(other) {
    var d = dictionary(other, 'DOMRectInit');
    var h = member(d, 'height', 0), w = member(d, 'width', 0), x = member(d, 'x', 0), y = member(d, 'y', 0);
    return makeQuad([[x, y, 0, 1], [x + w, y, 0, 1], [x + w, y + h, 0, 1], [x, y + h, 0, 1]]);
  });
  method(DOMQuad, 'fromQuad', function fromQuad(other) {
    var d = dictionary(other, 'DOMQuadInit');
    return makeQuad([initPoint(d.p1), initPoint(d.p2), initPoint(d.p3), initPoint(d.p4)]);
  });
  function nanMin(list) {
    var out = Infinity;
    for (var i = 0; i < list.length; i++) { if (list[i] !== list[i]) return NaN; if (list[i] < out) out = list[i]; }
    return out;
  }
  function nanMax(list) {
    var out = -Infinity;
    for (var i = 0; i < list.length; i++) { if (list[i] !== list[i]) return NaN; if (list[i] > out) out = list[i]; }
    return out;
  }
  method(DOMQuad.prototype, 'getBounds', function getBounds() {
    var q = quadSlot(this), xs = [], ys = [];
    for (var i = 0; i < 4; i++) { var p = pointSlot(q[i]); xs.push(p[0]); ys.push(p[1]); }
    var left = nanMin(xs), top = nanMin(ys);
    return new Rect(left, top, nanMax(xs) - left, nanMax(ys) - top);
  });
  method(DOMQuad.prototype, 'toJSON', function toJSON() {
    var q = quadSlot(this);
    return { p1: q[0], p2: q[1], p3: q[2], p4: q[3] };
  });
