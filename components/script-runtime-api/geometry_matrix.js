// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

// Part two of the geometry.js script (concatenated in lib.rs): DOMMatrix,
// the CSS transform-list parser, and structured serialization.

  // ----- DOMMatrixReadOnly / DOMMatrix ----------------------------------------
  // `m` is column-major: m[c * 4 + r] is m(c+1)(r+1), so a point transforms
  // as x' = m11 x + m21 y + m31 z + m41 w.
  var matrices = new WeakMap();
  var IDENTITY = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
  var NAMES = ['m11', 'm12', 'm13', 'm14', 'm21', 'm22', 'm23', 'm24',
    'm31', 'm32', 'm33', 'm34', 'm41', 'm42', 'm43', 'm44'];
  var ALIASES = { a: 0, b: 1, c: 4, d: 5, e: 12, f: 13 };
  // Members whose non-default value makes a matrix 3D, with that default.
  var THREE_D = { m13: 0, m14: 0, m23: 0, m24: 0, m31: 0, m32: 0, m33: 1, m34: 0, m43: 0, m44: 1 };
  function slot(self) {
    var s = get(matrices, self);
    if (!s) throw new TypeError('Illegal invocation');
    return s;
  }
  // A 2D matrix's 3D members are exactly their defaults (never -0).
  function flatten(s) {
    if (!s.is2D) return s;
    for (var k in THREE_D) s.m[NAMES.indexOf(k)] = THREE_D[k];
    return s;
  }
  function makeMatrix(Ctor, m, is2D) {
    var object = create(Ctor.prototype);
    set(matrices, object, flatten({ m: m.slice(), is2D: is2D }));
    return object;
  }
  function multiply(a, b) {
    var out = new Array(16);
    for (var c = 0; c < 4; c++) {
      for (var r = 0; r < 4; r++) {
        var sum = 0;
        for (var k = 0; k < 4; k++) sum += a[k * 4 + r] * b[c * 4 + k];
        out[c * 4 + r] = sum;
      }
    }
    return out;
  }
  function from2D(a, b, c, d, e, f) { return [a, b, 0, 0, c, d, 0, 0, 0, 0, 1, 0, e, f, 0, 1]; }
  function translation(x, y, z) { return [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1]; }
  function scaling(x, y, z) { return [x, 0, 0, 0, 0, y, 0, 0, 0, 0, z, 0, 0, 0, 0, 1]; }
  function rad(deg) { return deg * PI / 180; }
  // Rotation by `angle` degrees about the axis (x, y, z), as CSS rotate3d.
  function rotation(x, y, z, angle) {
    var len = sqrt(x * x + y * y + z * z);
    if (!len) return IDENTITY.slice();
    x /= len; y /= len; z /= len;
    var a = rad(angle), s = sin(a / 2), sc = s * cos(a / 2), sq = s * s;
    return [
      1 - 2 * (y * y + z * z) * sq, 2 * (x * y * sq + z * sc), 2 * (x * z * sq - y * sc), 0,
      2 * (x * y * sq - z * sc), 1 - 2 * (x * x + z * z) * sq, 2 * (y * z * sq + x * sc), 0,
      2 * (x * z * sq + y * sc), 2 * (y * z * sq - x * sc), 1 - 2 * (x * x + y * y) * sq, 0,
      0, 0, 0, 1
    ];
  }
  function skew(ax, ay) { return [1, tan(rad(ay)), 0, 0, tan(rad(ax)), 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]; }
  function inverse(m) {
    var inv = new Array(16);
    inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15] + m[9] * m[7] * m[14] + m[13] * m[6] * m[11] - m[13] * m[7] * m[10];
    inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15] - m[8] * m[7] * m[14] - m[12] * m[6] * m[11] + m[12] * m[7] * m[10];
    inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15] + m[8] * m[7] * m[13] + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
    inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14] - m[8] * m[6] * m[13] - m[12] * m[5] * m[10] + m[12] * m[6] * m[9];
    inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15] - m[9] * m[3] * m[14] - m[13] * m[2] * m[11] + m[13] * m[3] * m[10];
    inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15] + m[8] * m[3] * m[14] + m[12] * m[2] * m[11] - m[12] * m[3] * m[10];
    inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15] - m[8] * m[3] * m[13] - m[12] * m[1] * m[11] + m[12] * m[3] * m[9];
    inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14] + m[8] * m[2] * m[13] + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];
    inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15] + m[5] * m[3] * m[14] + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
    inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15] - m[4] * m[3] * m[14] - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
    inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15] + m[4] * m[3] * m[13] + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
    inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14] - m[4] * m[2] * m[13] - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];
    inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11] - m[5] * m[3] * m[10] - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
    inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11] + m[4] * m[3] * m[10] + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
    inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11] - m[4] * m[3] * m[9] - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
    inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10] + m[4] * m[2] * m[9] + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];
    var det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
    if (!det || !isFinite(det)) return null;
    for (var i = 0; i < 16; i++) inv[i] /= det;
    return inv;
  }
  function invert2D(m) {
    var det = m[0] * m[5] - m[1] * m[4];
    if (!det || !isFinite(det)) return null;
    var a = m[5] / det, b = -m[1] / det, c = -m[4] / det, d = m[0] / det;
    return from2D(a, b, c, d, -(a * m[12] + c * m[13]), -(b * m[12] + d * m[13]));
  }

  // Validate and fix up a DOMMatrix2DInit or DOMMatrixInit, as the spec
  // reads it: inherited members first, each in lexicographic order.
  function sameValueZero(a, b) { return a === b || (a !== a && b !== b); }
  function init2D(d) {
    var short = {}, long = {};
    ['a', 'b', 'c', 'd', 'e', 'f'].forEach(function(k) { short[k] = member(d, k, undefined); });
    ['m11', 'm12', 'm21', 'm22', 'm41', 'm42'].forEach(function(k) { long[k] = member(d, k, undefined); });
    var pairs = [['a', 'm11', 1], ['b', 'm12', 0], ['c', 'm21', 0], ['d', 'm22', 1], ['e', 'm41', 0], ['f', 'm42', 0]];
    var out = {};
    pairs.forEach(function(p) {
      var s = short[p[0]], l = long[p[1]];
      if (s !== undefined && l !== undefined && !sameValueZero(s, l))
        throw new TypeError("The '" + p[0] + "' and '" + p[1] + "' members disagree.");
      out[p[1]] = l !== undefined ? l : s !== undefined ? s : p[2];
    });
    return out;
  }
  function matrixFromInit(init, twoD) {
    var d = dictionary(init, twoD ? 'DOMMatrix2DInit' : 'DOMMatrixInit');
    var out = init2D(d), is2D = twoD ? true : d.is2D === undefined ? undefined : !!d.is2D;
    var m = IDENTITY.slice();
    ['m11', 'm12', 'm21', 'm22', 'm41', 'm42'].forEach(function(k) { m[NAMES.indexOf(k)] = out[k]; });
    if (!twoD) {
      var flat = true;
      O.keys(THREE_D).forEach(function(k) {
        var v = member(d, k, THREE_D[k]);
        m[NAMES.indexOf(k)] = v;
        if (!sameValueZero(v, THREE_D[k]) && !(v === 0 && THREE_D[k] === 0)) flat = false;
      });
      if (is2D === true && !flat) throw new TypeError('A 2D matrix cannot have 3D members.');
      if (is2D === undefined) is2D = flat;
    }
    return { m: m, is2D: is2D };
  }

  // CSS <transform-list> to a matrix (Window only).
  var LENGTH_PX = { px: 1, 'in': 96, cm: 96 / 2.54, mm: 96 / 25.4, q: 96 / 101.6, pt: 4 / 3, pc: 16 };
  var ANGLE_DEG = { deg: 1, grad: 0.9, rad: 180 / PI, turn: 360 };
  function parseTransformList(text) {
    function fail() { throw new NativeDOMException("Failed to parse '" + text + "'.", 'SyntaxError'); }
    var source = String(text);
    if (source === '') source = 'matrix(1, 0, 0, 1, 0, 0)';
    source = source.replace(/\/\*[\s\S]*?\*\//g, ' ').trim();
    if (source === '') fail();
    source = source.replace(/calc\(/gi, '(');
    for (var before = ''; before !== source;) {
      before = source;
      source = source.replace(/([(,\s])\(([^()]*)\)/g, function(all, lead, inner) { return lead + evaluate(inner); });
    }
    if (/^none$/i.test(source)) return { m: IDENTITY.slice(), is2D: true };
    var fnPattern = /\s*([a-zA-Z0-9]+)\(\s*([^()]*?)\s*\)\s*/y, m = IDENTITY.slice(), is2D = true, at = 0;
    function value(arg, kind) {
      var match = /^([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)([a-zA-Z%]*)$/.exec(arg);
      if (!match) fail();
      var n = +match[1], unit = match[2].toLowerCase();
      if (kind === 'number') { if (unit) fail(); return n; }
      if (!unit) { if (n !== 0 && kind !== 'number') fail(); return 0; }
      var table = kind === 'length' ? LENGTH_PX : ANGLE_DEG;
      if (table[unit] === undefined) fail();
      return n * table[unit];
    }
    while (at < source.length) {
      fnPattern.lastIndex = at;
      var call = fnPattern.exec(source);
      if (!call) fail();
      at = fnPattern.lastIndex;
      var name = call[1].toLowerCase(), args = call[2] === '' ? [] : call[2].split(/\s*,\s*/);
      function take(kinds, min) {
        if (args.length < min || args.length > kinds.length) fail();
        return args.map(function(a, i) { return value(a, kinds[i]); });
      }
      var L = 'length', A = 'angle', N = 'number', v, t;
      switch (name) {
        case 'matrix': v = take([N, N, N, N, N, N], 6); t = from2D(v[0], v[1], v[2], v[3], v[4], v[5]); break;
        case 'matrix3d': v = take([N, N, N, N, N, N, N, N, N, N, N, N, N, N, N, N], 16); t = v; is2D = false; break;
        case 'translate': v = take([L, L], 1); t = translation(v[0], v[1] || 0, 0); break;
        case 'translatex': v = take([L], 1); t = translation(v[0], 0, 0); break;
        case 'translatey': v = take([L], 1); t = translation(0, v[0], 0); break;
        case 'translatez': v = take([L], 1); t = translation(0, 0, v[0]); is2D = false; break;
        case 'translate3d': v = take([L, L, L], 3); t = translation(v[0], v[1], v[2]); is2D = false; break;
        case 'scale': v = take([N, N], 1); t = scaling(v[0], v.length > 1 ? v[1] : v[0], 1); break;
        case 'scalex': v = take([N], 1); t = scaling(v[0], 1, 1); break;
        case 'scaley': v = take([N], 1); t = scaling(1, v[0], 1); break;
        case 'scalez': v = take([N], 1); t = scaling(1, 1, v[0]); is2D = false; break;
        case 'scale3d': v = take([N, N, N], 3); t = scaling(v[0], v[1], v[2]); is2D = false; break;
        case 'rotate': case 'rotatez': v = take([A], 1); t = rotation(0, 0, 1, v[0]); if (name === 'rotatez') is2D = false; break;
        case 'rotatex': v = take([A], 1); t = rotation(1, 0, 0, v[0]); is2D = false; break;
        case 'rotatey': v = take([A], 1); t = rotation(0, 1, 0, v[0]); is2D = false; break;
        case 'rotate3d': v = take([N, N, N, A], 4); t = rotation(v[0], v[1], v[2], v[3]); is2D = false; break;
        case 'skew': v = take([A, A], 1); t = skew(v[0], v[1] || 0); break;
        case 'skewx': v = take([A], 1); t = skew(v[0], 0); break;
        case 'skewy': v = take([A], 1); t = skew(0, v[0]); break;
        case 'perspective':
          if (args.length === 1 && /^none$/i.test(args[0])) { t = IDENTITY.slice(); }
          else { v = take([L], 1); if (v[0] < 0) fail(); t = IDENTITY.slice(); if (v[0]) t[11] = -1 / v[0]; }
          is2D = false;
          break;
        default: fail();
      }
      m = multiply(m, t);
    }
    return { m: m, is2D: is2D };
  }

  // A calc() body of numbers and absolute lengths, as one CSS value.
  function evaluate(expr) {
    var tokens = expr.match(/[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?[a-zA-Z%]*|[-+*\/]/g) || [];
    var unit = '', i = 0;
    function operand() {
      var t = tokens[i++], m = /^([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)([a-zA-Z%]*)$/.exec(t || '');
      if (!m) return NaN;
      var u = m[2].toLowerCase();
      if (!u) return +m[1];
      if (LENGTH_PX[u] !== undefined) { unit = 'px'; return +m[1] * LENGTH_PX[u]; }
      if (ANGLE_DEG[u] !== undefined) { unit = 'deg'; return +m[1] * ANGLE_DEG[u]; }
      return NaN;
    }
    function product() {
      var v = operand();
      while (tokens[i] === '*' || tokens[i] === '/') { var op = tokens[i++], r = operand(); v = op === '*' ? v * r : v / r; }
      return v;
    }
    var value = product();
    while (tokens[i] === '+' || tokens[i] === '-') { var op = tokens[i++], r = product(); value = op === '+' ? value + r : value - r; }
    return i === tokens.length && isFinite(value) ? String(value) + unit : 'invalid';
  }
  function DOMMatrixReadOnly(init) {
    needsNew(new.target, 'DOMMatrixReadOnly');
    set(matrices, this, constructed(init, 'DOMMatrixReadOnly'));
  }
  function DOMMatrix(init) {
    needsNew(new.target, 'DOMMatrix');
    set(matrices, this, constructed(init, 'DOMMatrix'));
  }
  function constructed(init, name) {
    if (init === undefined) return { m: IDENTITY.slice(), is2D: true };
    if (typeof init === 'string') {
      if (!isWindow) throw new TypeError("Failed to construct '" + name + "': CSS strings are Window-only.");
      return parseTransformList(init);
    }
    if (init === null || typeof init !== 'object' || typeof init[Symbol.iterator] !== 'function') {
      if (!isWindow) throw new TypeError("Failed to construct '" + name + "': CSS strings are Window-only.");
      return parseTransformList(String(init));
    }
    var list = [];
    for (var v of init) list.push(num(v));
    if (list.length === 6) return { m: from2D(list[0], list[1], list[2], list[3], list[4], list[5]), is2D: true };
    if (list.length === 16) return { m: list, is2D: false };
    throw new TypeError("Failed to construct '" + name + "': The sequence must contain 6 or 16 elements.");
  }
  expose('DOMMatrixReadOnly', DOMMatrixReadOnly);
  expose('DOMMatrix', DOMMatrix, DOMMatrixReadOnly);
  if (isWindow) define(globalThis, 'WebKitCSSMatrix', { configurable: true, writable: true, value: DOMMatrix });

  function attribute(target, name, getter, setter) {
    var desc = { configurable: true, enumerable: true, get: getter };
    if (setter) desc.set = setter;
    define(target, name, desc);
  }
  NAMES.forEach(function(name, i) {
    attribute(DOMMatrixReadOnly.prototype, name, function() { return slot(this).m[i]; });
    attribute(DOMMatrix.prototype, name, function() { return slot(this).m[i]; }, function(v) {
      var s = slot(this);
      s.m[i] = num(v);
      if (THREE_D[name] !== undefined && s.m[i] !== THREE_D[name]) s.is2D = false;
    });
  });
  O.keys(ALIASES).forEach(function(name) {
    var i = ALIASES[name];
    attribute(DOMMatrixReadOnly.prototype, name, function() { return slot(this).m[i]; });
    attribute(DOMMatrix.prototype, name, function() { return slot(this).m[i]; },
      function(v) { slot(this).m[i] = num(v); });
  });
  attribute(DOMMatrixReadOnly.prototype, 'is2D', function() { return slot(this).is2D; });
  attribute(DOMMatrixReadOnly.prototype, 'isIdentity', function() {
    var m = slot(this).m;
    for (var i = 0; i < 16; i++) if (m[i] !== IDENTITY[i]) return false;
    return true;
  });

  function fromMatrixOf(Ctor) {
    return function fromMatrix(other) {
      var r = matrixFromInit(other, false);
      return makeMatrix(Ctor, r.m, r.is2D);
    };
  }
  function fromArrayOf(Ctor, Typed, name) {
    return function(array) {
      if (!(array instanceof Typed)) throw new TypeError("parameter 1 is not of type '" + Typed.name + "'.");
      var list = Array.prototype.slice.call(array);
      if (list.length === 6) return makeMatrix(Ctor, from2D(list[0], list[1], list[2], list[3], list[4], list[5]), true);
      if (list.length === 16) return makeMatrix(Ctor, list, false);
      throw new TypeError(name + ': The array must contain 6 or 16 elements.');
    };
  }
  [DOMMatrixReadOnly, DOMMatrix].forEach(function(Ctor) {
    method(Ctor, 'fromMatrix', fromMatrixOf(Ctor));
    method(Ctor, 'fromFloat32Array', fromArrayOf(Ctor, F32, 'fromFloat32Array'));
    method(Ctor, 'fromFloat64Array', fromArrayOf(Ctor, F64, 'fromFloat64Array'));
  });

  // The mutating operations, on a slot. Each *Self method and its
  // read-only counterpart share one.
  function opt(v, fallback) { return v === undefined ? fallback : num(v); }
  var ops = {
    multiply: function(s, other) {
      var o = matrixFromInit(other, false);
      s.m = multiply(s.m, o.m);
      if (!o.is2D) s.is2D = false;
    },
    preMultiply: function(s, other) {
      var o = matrixFromInit(other, false);
      s.m = multiply(o.m, s.m);
      if (!o.is2D) s.is2D = false;
    },
    translate: function(s, tx, ty, tz) {
      tz = opt(tz, 0);
      s.m = multiply(s.m, translation(opt(tx, 0), opt(ty, 0), tz));
      if (tz !== 0) s.is2D = false;
    },
    scale: function(s, sx, sy, sz, ox, oy, oz) {
      sx = opt(sx, 1); sy = sy === undefined ? sx : num(sy); sz = opt(sz, 1);
      ox = opt(ox, 0); oy = opt(oy, 0); oz = opt(oz, 0);
      s.m = multiply(multiply(multiply(s.m, translation(ox, oy, oz)), scaling(sx, sy, sz)), translation(-ox, -oy, -oz));
      if (sz !== 1 || oz !== 0) s.is2D = false;
    },
    scale3d: function(s, k, ox, oy, oz) {
      k = opt(k, 1);
      ops.scale(s, k, k, k, ox, oy, oz);
    },
    rotate: function(s, rx, ry, rz) {
      rx = opt(rx, 0);
      if (ry === undefined && rz === undefined) { rz = rx; rx = 0; ry = 0; }
      else { ry = opt(ry, 0); rz = opt(rz, 0); }
      if (rx !== 0 || ry !== 0) s.is2D = false;
      if (rz) s.m = multiply(s.m, rotation(0, 0, 1, rz));
      if (ry) s.m = multiply(s.m, rotation(0, 1, 0, ry));
      if (rx) s.m = multiply(s.m, rotation(1, 0, 0, rx));
    },
    rotateFromVector: function(s, x, y) {
      x = opt(x, 0); y = opt(y, 0);
      if (x !== 0 || y !== 0) s.m = multiply(s.m, rotation(0, 0, 1, atan2(y, x) * 180 / PI));
    },
    rotateAxisAngle: function(s, x, y, z, angle) {
      x = opt(x, 0); y = opt(y, 0); z = opt(z, 0); angle = opt(angle, 0);
      s.m = multiply(s.m, rotation(x, y, z, angle));
      if (x !== 0 || y !== 0) s.is2D = false;
    },
    skewX: function(s, sx) { s.m = multiply(s.m, skew(opt(sx, 0), 0)); },
    skewY: function(s, sy) { s.m = multiply(s.m, skew(0, opt(sy, 0))); },
    invert: function(s) {
      var inv = s.is2D ? invert2D(s.m) : inverse(s.m);
      if (inv) { s.m = inv; return; }
      s.m = s.m.map(function() { return NaN; });
      s.is2D = false;
    }
  };
  function selfOp(op) {
    return function() {
      var s = slot(this);
      apply(op, null, [s].concat(Array.prototype.slice.call(arguments)));
      flatten(s);
      return this;
    };
  }
  function copyOp(op) {
    return function() {
      var s = slot(this), copy = { m: s.m.slice(), is2D: s.is2D };
      apply(op, null, [copy].concat(Array.prototype.slice.call(arguments)));
      return makeMatrix(DOMMatrix, copy.m, copy.is2D);
    };
  }
  var READ_ONLY = { multiply: 'multiply', translate: 'translate', scale: 'scale', scale3d: 'scale3d',
    rotate: 'rotate', rotateFromVector: 'rotateFromVector', rotateAxisAngle: 'rotateAxisAngle',
    skewX: 'skewX', skewY: 'skewY', inverse: 'invert' };
  O.keys(READ_ONLY).forEach(function(name) {
    var op = ops[READ_ONLY[name]];
    define(DOMMatrixReadOnly.prototype, name, { configurable: true, enumerable: true, writable: true,
      value: { fn: copyOp(op) }.fn });
    define(DOMMatrixReadOnly.prototype[name], 'name', { value: name });
  });
  method(DOMMatrixReadOnly.prototype, 'scaleNonUniform', function scaleNonUniform(sx, sy) {
    var s = slot(this), copy = { m: s.m.slice(), is2D: s.is2D };
    ops.scale(copy, opt(sx, 1), opt(sy, 1), 1, 0, 0, 0);
    return makeMatrix(DOMMatrix, copy.m, copy.is2D);
  });
  method(DOMMatrixReadOnly.prototype, 'flipX', function flipX() {
    var s = slot(this);
    return makeMatrix(DOMMatrix, multiply(s.m, scaling(-1, 1, 1)), s.is2D);
  });
  method(DOMMatrixReadOnly.prototype, 'flipY', function flipY() {
    var s = slot(this);
    return makeMatrix(DOMMatrix, multiply(s.m, scaling(1, -1, 1)), s.is2D);
  });
  method(DOMMatrixReadOnly.prototype, 'transformPoint', function transformPoint_(point) {
    var p = pointInit(point);
    return transformPoint(slot(this).m, [p[1], p[2], p[3], p[0]]);
  });
  method(DOMMatrixReadOnly.prototype, 'toFloat32Array', function toFloat32Array() { return new F32(slot(this).m); });
  method(DOMMatrixReadOnly.prototype, 'toFloat64Array', function toFloat64Array() { return new F64(slot(this).m); });
  method(DOMMatrixReadOnly.prototype, 'toJSON', function toJSON() {
    var s = slot(this), out = {};
    O.keys(ALIASES).forEach(function(k) { out[k] = s.m[ALIASES[k]]; });
    NAMES.forEach(function(k, i) { out[k] = s.m[i]; });
    out.is2D = s.is2D;
    out.isIdentity = this.isIdentity;
    return out;
  });
  if (isWindow) method(DOMMatrixReadOnly.prototype, 'toString', function toString() {
    var s = slot(this);
    for (var i = 0; i < 16; i++) {
      if (!isFinite(s.m[i])) throw new NativeDOMException('The matrix has non-finite values.', 'InvalidStateError');
    }
    if (s.is2D) return 'matrix(' + [s.m[0], s.m[1], s.m[4], s.m[5], s.m[12], s.m[13]].map(String).join(', ') + ')';
    return 'matrix3d(' + s.m.map(String).join(', ') + ')';
  });
  var SELF = { multiplySelf: 'multiply', preMultiplySelf: 'preMultiply', translateSelf: 'translate',
    scaleSelf: 'scale', scale3dSelf: 'scale3d', rotateSelf: 'rotate', rotateFromVectorSelf: 'rotateFromVector',
    rotateAxisAngleSelf: 'rotateAxisAngle', skewXSelf: 'skewX', skewYSelf: 'skewY', invertSelf: 'invert' };
  O.keys(SELF).forEach(function(name) {
    method(DOMMatrix.prototype, name, selfOp(ops[SELF[name]]));
    define(DOMMatrix.prototype[name], 'name', { value: name });
  });
  if (isWindow) {
    method(DOMMatrix.prototype, 'setMatrixValue', function setMatrixValue(text) {
      var s = slot(this), parsed = parseTransformList(String(text));
      s.m = parsed.m;
      s.is2D = parsed.is2D;
      return this;
    });
  }

  // Helpers for canvas: a DOMMatrix2DInit as six numbers, and a matrix.
  (globalThis.__agentTimers || {}).geometry = {
    matrix2D: function(init) {
      var m = matrixFromInit(init, true).m;
      return [m[0], m[1], m[4], m[5], m[12], m[13]];
    },
    makeMatrix: function(six) { return makeMatrix(DOMMatrix, from2D(six[0], six[1], six[2], six[3], six[4], six[5]), true); }
  };

  // Structured serialization.
  var register = globalThis.__sc_registerSerializable;
  if (typeof register === 'function') {
    var exact = function(map, Ctor) {
      return function(v) { return has(map, v) && O.getPrototypeOf(v) === Ctor.prototype; };
    };
    [[DOMPointReadOnly, 'pointro'], [DOMPoint, 'point']].forEach(function(pair) {
      register({ tag: pair[1], name: pair[0].name, is: exact(points, pair[0]),
        clone: function(v) { var p = get(points, v); return makePoint(pair[0], p[0], p[1], p[2], p[3]); },
        serialize: function(v) { return get(points, v).map(String); },
        deserialize: function(r) { return makePoint(pair[0], +r[0], +r[1], +r[2], +r[3]); } });
    });
    [[DOMMatrixReadOnly, 'matrixro'], [DOMMatrix, 'matrix']].forEach(function(pair) {
      register({ tag: pair[1], name: pair[0].name, is: exact(matrices, pair[0]),
        clone: function(v) { var s = get(matrices, v); return makeMatrix(pair[0], s.m, s.is2D); },
        serialize: function(v) { var s = get(matrices, v); return { m: s.m.map(String), d: s.is2D }; },
        deserialize: function(r) { return makeMatrix(pair[0], r.m.map(Number), !!r.d); } });
    });
    register({ tag: 'quad', name: 'DOMQuad', is: function(v) { return has(quads, v); },
      clone: function(v) { return makeQuad(get(quads, v).map(function(p) { return get(points, p).slice(); })); },
      serialize: function(v) { return get(quads, v).map(function(p) { return get(points, p).map(String); }); },
      deserialize: function(r) { return makeQuad(r.map(function(p) { return p.map(Number); })); } });
    if (Rect && RectReadOnly && rectSlots) {
      [[RectReadOnly, 'rectro'], [Rect, 'rect']].forEach(function(pair) {
        var Ctor = pair[0];
        register({ tag: pair[1], name: Ctor.name,
          is: function(v) { return has(rectSlots, v) && O.getPrototypeOf(v) === Ctor.prototype; },
          clone: function(v) { var r = get(rectSlots, v); return new Ctor(r[0], r[1], r[2], r[3]); },
          serialize: function(v) { return get(rectSlots, v).map(String); },
          deserialize: function(r) { return new Ctor(+r[0], +r[1], +r[2], +r[3]); } });
      });
    }
  }
})();
