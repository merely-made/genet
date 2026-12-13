// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

// Part two of the canvas2d.js script (concatenated in lib.rs): paths,
// Path2D, gradients, patterns, TextMetrics, ImageData and image sources.

  // ----- Paths (CanvasPath, shared by contexts and Path2D) -----------------
  var paths = new WeakMap();
  function pathSink(self) {
    var rec = get(records, self);
    if (rec) return function(values) { emit(rec, values); };
    var path = get(paths, self);
    if (path) return function(values) { apply(push, path.ops, values); };
    throw new TypeError('Illegal invocation');
  }
  function pointInit(v) {
    if (v === null || v === undefined) return [0, 0];
    return [v.x === undefined ? 0 : +v.x, v.y === undefined ? 0 : +v.y];
  }
  // roundRect's radii: a number, a DOMPointInit, or a sequence of either.
  function radiiList(radii) {
    if (radii === undefined) return [0];
    if (radii !== null && (typeof radii === 'object' || typeof radii === 'function')) {
      if (typeof radii[Symbol.iterator] === 'function') {
        var list = [];
        for (var item of radii) {
          list.push(item !== null && (typeof item === 'object' || typeof item === 'function') ? pointInit(item) : +item);
        }
        return list;
      }
      return [pointInit(radii)];
    }
    return [+radii];
  }
  var pathMethods = {
    closePath: function closePath() { pathSink(this)([OP.CLOSE]); },
    moveTo: function moveTo(x, y) {
      var sink = pathSink(this); needs(arguments, 2, 'moveTo');
      sink([OP.MOVE_TO, num(x), num(y)]);
    },
    lineTo: function lineTo(x, y) {
      var sink = pathSink(this); needs(arguments, 2, 'lineTo');
      sink([OP.LINE_TO, num(x), num(y)]);
    },
    quadraticCurveTo: function quadraticCurveTo(cpx, cpy, x, y) {
      var sink = pathSink(this); needs(arguments, 4, 'quadraticCurveTo');
      sink([OP.QUAD_TO, num(cpx), num(cpy), num(x), num(y)]);
    },
    bezierCurveTo: function bezierCurveTo(cp1x, cp1y, cp2x, cp2y, x, y) {
      var sink = pathSink(this); needs(arguments, 6, 'bezierCurveTo');
      sink([OP.BEZIER_TO, num(cp1x), num(cp1y), num(cp2x), num(cp2y), num(x), num(y)]);
    },
    arcTo: function arcTo(x1, y1, x2, y2, radius) {
      var sink = pathSink(this); needs(arguments, 5, 'arcTo');
      var v = [num(x1), num(y1), num(x2), num(y2), num(radius)];
      if (allFinite(v) && v[4] < 0) throw domError('IndexSizeError', 'The radius provided is negative.');
      sink([OP.ARC_TO].concat(v));
    },
    rect: function rect(x, y, w, h) {
      var sink = pathSink(this); needs(arguments, 4, 'rect');
      sink([OP.RECT, num(x), num(y), num(w), num(h)]);
    },
    roundRect: function roundRect(x, y, w, h) {
      var sink = pathSink(this); needs(arguments, 4, 'roundRect');
      var rect = [num(x), num(y), num(w), num(h)];
      var radii = radiiList(arguments[4]);
      if (!allFinite(rect)) return;
      if (radii.length < 1 || radii.length > 4)
        throw new RangeError('roundRect takes one to four radii.');
      var pairs = [];
      for (var i = 0; i < radii.length; i++) {
        var r = typeof radii[i] === 'number' ? [radii[i], radii[i]] : radii[i];
        if (!isFinite(r[0]) || !isFinite(r[1])) return;
        if (r[0] < 0 || r[1] < 0) throw new RangeError('roundRect radii must be non-negative.');
        pairs.push(r[0], r[1]);
      }
      sink([OP.ROUND_RECT].concat(rect, [radii.length], pairs));
    },
    arc: function arc(x, y, radius, startAngle, endAngle) {
      var sink = pathSink(this); needs(arguments, 5, 'arc');
      var v = [num(x), num(y), num(radius), num(startAngle), num(endAngle)];
      var ccw = !!arguments[5];
      if (allFinite(v) && v[2] < 0) throw domError('IndexSizeError', 'The radius provided is negative.');
      sink([OP.ARC].concat(v, [ccw ? 1 : 0]));
    },
    ellipse: function ellipse(x, y, radiusX, radiusY, rotation, startAngle, endAngle) {
      var sink = pathSink(this); needs(arguments, 7, 'ellipse');
      var v = [num(x), num(y), num(radiusX), num(radiusY), num(rotation), num(startAngle), num(endAngle)];
      var ccw = !!arguments[7];
      if (allFinite(v) && (v[2] < 0 || v[3] < 0))
        throw domError('IndexSizeError', 'The radius provided is negative.');
      sink([OP.ELLIPSE].concat(v, [ccw ? 1 : 0]));
    }
  };

  // SVG path data for `new Path2D(string)`: drawn up to the first error.
  function svgPath(text) {
    var ops = [], i = 0, n = text.length;
    var cx = 0, cy = 0, sx = 0, sy = 0, lastCtrl = null, lastCmd = '';
    var numberPattern = /[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?/y;
    function skip() { while (i < n && ' \t\n\r\f'.indexOf(text[i]) !== -1) i++; }
    function comma() { skip(); if (text[i] === ',') { i++; skip(); } }
    function number() {
      skip(); numberPattern.lastIndex = i;
      var m = numberPattern.exec(text);
      if (!m) return null;
      i = numberPattern.lastIndex; comma();
      return +m[0];
    }
    function flag() {
      skip();
      var c = text[i];
      if (c !== '0' && c !== '1') return null;
      i++; comma();
      return c === '1';
    }
    function startsNumber() {
      skip();
      return i < n && '+-.0123456789'.indexOf(text[i]) !== -1;
    }
    function arcTo(rx, ry, phi, large, sweep, x, y) {
      if (cx === x && cy === y) return;
      if (rx === 0 || ry === 0) { ops.push(OP.LINE_TO, x, y); return; }
      rx = abs(rx); ry = abs(ry);
      var rad = phi * Math.PI / 180, c = cos(rad), s = sin(rad);
      var dx = (cx - x) / 2, dy = (cy - y) / 2;
      var x1 = c * dx + s * dy, y1 = -s * dx + c * dy;
      var lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
      if (lambda > 1) { var k = Math.sqrt(lambda); rx *= k; ry *= k; }
      var num2 = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
      var den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
      var coef = Math.sqrt(Math.max(0, num2 / den)) * (large === sweep ? -1 : 1);
      var ccx = coef * rx * y1 / ry, ccy = -coef * ry * x1 / rx;
      var centerX = c * ccx - s * ccy + (cx + x) / 2, centerY = s * ccx + c * ccy + (cy + y) / 2;
      function angle(ux, uy, vx, vy) {
        return Math.atan2(ux * vy - uy * vx, ux * vx + uy * vy);
      }
      var theta = angle(1, 0, (x1 - ccx) / rx, (y1 - ccy) / ry);
      var delta = angle((x1 - ccx) / rx, (y1 - ccy) / ry, (-x1 - ccx) / rx, (-y1 - ccy) / ry);
      if (!sweep && delta > 0) delta -= 2 * Math.PI;
      if (sweep && delta < 0) delta += 2 * Math.PI;
      ops.push(OP.ELLIPSE, centerX, centerY, rx, ry, rad, theta, theta + delta, sweep ? 0 : 1);
    }
    skip();
    while (i < n) {
      var ch = text[i], cmd;
      if (/[MmLlHhVvCcSsQqTtAaZz]/.test(ch)) { cmd = ch; i++; }
      else if (lastCmd && lastCmd !== 'Z' && lastCmd !== 'z' && startsNumber()) {
        cmd = lastCmd === 'M' ? 'L' : lastCmd === 'm' ? 'l' : lastCmd;
      } else break;
      if (!ops.length && cmd !== 'M' && cmd !== 'm') break;
      var rel = cmd === cmd.toLowerCase(), up = cmd.toUpperCase();
      var ox = rel ? cx : 0, oy = rel ? cy : 0, ok = true, a, b, c2, d, e, f;
      if (up === 'Z') {
        ops.push(OP.CLOSE); cx = sx; cy = sy; lastCtrl = null;
      } else if (up === 'M' || up === 'L' || up === 'T') {
        a = number(); b = a === null ? null : number();
        if (b === null) ok = false;
        else if (up === 'M') { cx = sx = a + ox; cy = sy = b + oy; ops.push(OP.MOVE_TO, cx, cy); lastCtrl = null; }
        else if (up === 'L') { cx = a + ox; cy = b + oy; ops.push(OP.LINE_TO, cx, cy); lastCtrl = null; }
        else {
          var qx = lastCtrl && /[QqTt]/.test(lastCmd) ? 2 * cx - lastCtrl[0] : cx;
          var qy = lastCtrl && /[QqTt]/.test(lastCmd) ? 2 * cy - lastCtrl[1] : cy;
          cx = a + ox; cy = b + oy; ops.push(OP.QUAD_TO, qx, qy, cx, cy); lastCtrl = [qx, qy];
        }
      } else if (up === 'H' || up === 'V') {
        a = number();
        if (a === null) ok = false;
        else { if (up === 'H') cx = a + ox; else cy = a + oy; ops.push(OP.LINE_TO, cx, cy); lastCtrl = null; }
      } else if (up === 'C' || up === 'S' || up === 'Q') {
        var count = up === 'C' ? 6 : 4, v = [];
        for (var k2 = 0; k2 < count && ok; k2++) { var t = number(); if (t === null) ok = false; else v.push(t + (k2 % 2 ? oy : ox)); }
        if (ok && up === 'C') { ops.push(OP.BEZIER_TO, v[0], v[1], v[2], v[3], v[4], v[5]); lastCtrl = [v[2], v[3]]; cx = v[4]; cy = v[5]; }
        else if (ok && up === 'S') {
          var rx1 = lastCtrl && /[CcSs]/.test(lastCmd) ? 2 * cx - lastCtrl[0] : cx;
          var ry1 = lastCtrl && /[CcSs]/.test(lastCmd) ? 2 * cy - lastCtrl[1] : cy;
          ops.push(OP.BEZIER_TO, rx1, ry1, v[0], v[1], v[2], v[3]); lastCtrl = [v[0], v[1]]; cx = v[2]; cy = v[3];
        } else if (ok) { ops.push(OP.QUAD_TO, v[0], v[1], v[2], v[3]); lastCtrl = [v[0], v[1]]; cx = v[2]; cy = v[3]; }
      } else if (up === 'A') {
        a = number(); b = a === null ? null : number(); c2 = b === null ? null : number();
        d = c2 === null ? null : flag(); e = d === null ? null : flag();
        f = e === null ? null : number(); var g = f === null ? null : number();
        if (g === null) ok = false;
        else { arcTo(a, b, c2, d, e, f + ox, g + oy); cx = f + ox; cy = g + oy; lastCtrl = null; }
      }
      if (!ok) break;
      lastCmd = cmd;
      skip();
    }
    return ops;
  }

  function Path2D(path) {
    if (!new.target) throw new TypeError("Failed to construct 'Path2D': Please use the 'new' operator.");
    var ops = [];
    if (path !== undefined) {
      var other = path !== null && typeof path === 'object' ? get(paths, path) : undefined;
      ops = other ? other.ops.slice() : svgPath(String(path));
    }
    set(paths, this, { ops: ops });
  }
  method(Path2D.prototype, 'addPath', function addPath(path) {
    var self = get(paths, this);
    if (!self) throw new TypeError('Illegal invocation');
    needs(arguments, 1, 'addPath');
    var other = path !== null && typeof path === 'object' ? get(paths, path) : undefined;
    if (!other) throw new TypeError("Failed to execute 'addPath' on 'Path2D': parameter 1 is not of type 'Path2D'.");
    var m = matrixInit(arguments[1]);
    var ops = other.ops.slice();
    apply(push, self.ops, [OP.ADD_PATH].concat(m, [ops.length], ops));
  });
  O.keys(pathMethods).forEach(function(name) { method(Path2D.prototype, name, pathMethods[name]); });
  exposeInterface('Path2D', Path2D);

  // ----- CanvasGradient and CanvasPattern ---------------------------------
  var gradients = new WeakMap(), patterns = new WeakMap();
  var styleVersion = 0;
  function CanvasGradient() { illegal(); }
  method(CanvasGradient.prototype, 'addColorStop', function addColorStop(offset, color) {
    var g = get(gradients, this);
    if (!g) throw new TypeError('Illegal invocation');
    needs(arguments, 2, 'addColorStop');
    offset = finiteDouble(offset, 'offset');
    color = String(color);
    if (offset < 0 || offset > 1) throw domError('IndexSizeError', 'The offset is outside 0 to 1.');
    var parsed = parseColor(color);
    if (!parsed) throw domError('SyntaxError', "'" + color + "' is not a valid color.");
    g.stops.push(offset, parsed.rgba[0], parsed.rgba[1], parsed.rgba[2], parsed.rgba[3]);
    g.version = ++styleVersion;
  });
  exposeInterface('CanvasGradient', CanvasGradient);
  function makeGradient(kind, coords) {
    var object = create(CanvasGradient.prototype);
    set(gradients, object, { kind: kind, coords: coords, stops: [], version: ++styleVersion });
    return object;
  }

  var releaseImages = typeof FinalizationRegistry === 'function'
    ? new FinalizationRegistry(function(id) { native.ReleaseImage(id); }) : null;
  function CanvasPattern() { illegal(); }
  method(CanvasPattern.prototype, 'setTransform', function setTransform() {
    var p = get(patterns, this);
    if (!p) throw new TypeError('Illegal invocation');
    var m = matrixInit(arguments[0]);
    if (!allFinite(m)) return;
    p.matrix = m;
    p.version = ++styleVersion;
  });
  exposeInterface('CanvasPattern', CanvasPattern);

  // ----- TextMetrics -------------------------------------------------------
  var metrics = new WeakMap();
  function TextMetrics() { illegal(); }
  ['width', 'actualBoundingBoxLeft', 'actualBoundingBoxRight', 'fontBoundingBoxAscent',
    'fontBoundingBoxDescent', 'actualBoundingBoxAscent', 'actualBoundingBoxDescent',
    'emHeightAscent', 'emHeightDescent', 'hangingBaseline', 'alphabeticBaseline',
    'ideographicBaseline'].forEach(function(name, index) {
    attribute(TextMetrics.prototype, name, function() {
      var values = get(metrics, this);
      if (!values) throw new TypeError('Illegal invocation');
      return values[index];
    });
  });
  exposeInterface('TextMetrics', TextMetrics);

  // ----- ImageData ---------------------------------------------------------
  var imageData = new WeakMap();
  var COLOR_SPACES = ['srgb', 'display-p3'];
  function settingsSpace(settings) {
    if (settings === undefined || settings === null) return 'srgb';
    if (typeof settings !== 'object' && typeof settings !== 'function')
      throw new TypeError('ImageDataSettings must be an object');
    var space = settings.colorSpace;
    return space === undefined ? 'srgb' : enumValue(space, COLOR_SPACES, 'PredefinedColorSpace');
  }
  function newImageData(width, height, data, space) {
    var object = create(ImageData.prototype);
    set(imageData, object, { width: width, height: height, data: data, colorSpace: space });
    return object;
  }
  function blankData(width, height) {
    var size = width * height * 4;
    if (size > 0x7fffffff) throw new RangeError('ImageData is too large');
    return new U8C(size);
  }
  function ImageData(a, b) {
    if (!new.target) throw new TypeError("Failed to construct 'ImageData': Please use the 'new' operator.");
    needs(arguments, 2, 'ImageData');
    var width, height, data, space;
    if (a instanceof U8C) {
      width = enforceUnsignedLong(b, 'width');
      var length = a.length;
      if (!length || length % 4) throw domError('InvalidStateError', 'The data length is not a non-zero multiple of 4.');
      if (!width) throw domError('IndexSizeError', 'The source width is zero.');
      if ((length / 4) % width) throw domError('IndexSizeError', 'The data length is not a multiple of the width.');
      height = length / 4 / width;
      if (arguments[2] !== undefined && enforceUnsignedLong(arguments[2], 'height') !== height)
        throw domError('IndexSizeError', 'The height does not match the data.');
      space = settingsSpace(arguments[3]);
      data = a;
    } else if (a !== null && typeof a === 'object' && ArrayBuffer.isView(a)) {
      throw new TypeError('ImageData data must be a Uint8ClampedArray');
    } else {
      width = enforceUnsignedLong(a, 'width');
      height = enforceUnsignedLong(b, 'height');
      if (!width || !height) throw domError('IndexSizeError', 'The source width or height is zero.');
      space = settingsSpace(arguments[2]);
      data = blankData(width, height);
    }
    set(imageData, this, { width: width, height: height, data: data, colorSpace: space });
  }
  ['width', 'height', 'data', 'colorSpace'].forEach(function(name) {
    attribute(ImageData.prototype, name, function() {
      var d = get(imageData, this);
      if (!d) throw new TypeError('Illegal invocation');
      return d[name];
    });
  });
  exposeInterface('ImageData', ImageData);

  // ----- Image sources -----------------------------------------------------
  // A drawable source: `{ id, width, height, temp }` or null for one with
  // nothing to draw yet; throws as drawImage and createPattern do.
  var sourceHooks = [];
  function imageSource(image) {
    if (image === null || (typeof image !== 'object' && typeof image !== 'function'))
      throw new TypeError('The image argument is not a CanvasImageSource');
    for (var i = 0; i < sourceHooks.length; i++) {
      var found = sourceHooks[i](image);
      if (found !== undefined) return found;
    }
    throw new TypeError('The image argument is not a CanvasImageSource');
  }
  // The snapshot of a canvas's 2D bitmap as a registered image.
  function snapshotSource(rec, width, height) {
    if (!width || !height) throw domError('InvalidStateError', 'The image source has no pixels.');
    if (!rec) return null;
    var id = flush(rec, Q.SNAPSHOT);
    return id === null ? null : { id: +id, width: width, height: height, temp: true, clean: !rec.tainted };
  }

  // ----- Canvas filters -----------------------------------------------------
  // Snapshots hold only the resolved SET_FILTER payload; save/restore and
  // assignment between contexts retain the original CanvasFilter object.
  var canvasFilters = new WeakMap();
  function cssFilter(text, size) {
    var count = native.Filter(text, scratchBytes, size);
    return count === null ? null : Array.prototype.slice.call(scratch, 0, +count);
  }
  function filterObject(v) {
    return v !== null && (typeof v === 'object' || typeof v === 'function');
  }
  function filterNumber(v) { return finiteDouble(Math.fround(v), 'filter value'); }
  function filterField(o, key, fallback) {
    return key in o ? filterNumber(o[key]) : fallback;
  }
  function filterSequence(v, convert) {
    if (!filterObject(v) || typeof v[Symbol.iterator] !== 'function')
      throw new TypeError('Expected a filter sequence');
    return Array.from(v, convert);
  }
  function filterPair(v) {
    if (filterObject(v) && typeof v[Symbol.iterator] === 'function') {
      var pair = filterSequence(v, filterNumber);
      if (pair.length === 2) return pair;
      if (pair.length > 2) throw new TypeError('Expected one or two numbers');
    }
    // [] and [number] also convert as scalar WebIDL floats.
    var n = filterNumber(v);
    return [n, n];
  }
  function filterEnum(o, key, choices) {
    return key in o ? enumValue(o[key], choices, key) : choices[0];
  }
  function transferFunction(o) {
    if (!filterObject(o)) throw new TypeError('Invalid component transfer function');
    filterEnum(o, 'type', ['identity', 'table', 'discrete', 'linear', 'gamma']);
    if ('tableValues' in o) filterSequence(o.tableValues, filterNumber);
    ['slope', 'intercept', 'amplitude', 'exponent', 'offset'].forEach(function(key) {
      filterField(o, key);
    });
  }
  // Valid but unsupported effects still undergo argument conversion. Never
  // apply just the supported portion of a multi-primitive graph.
  function filterPrimitive(o) {
    if (!filterObject(o)) throw new TypeError('Expected a filter dictionary');
    switch (String(o.name)) {
      case 'gaussianBlur':
        var blur = filterPair(o.stdDeviation);
        return [1, Math.max(0, blur[0]), Math.max(0, blur[1])];
      case 'dropShadow':
        var dx = filterField(o, 'dx', 2), dy = filterField(o, 'dy', 2);
        var sigma = filterPair('stdDeviation' in o ? o.stdDeviation : 2);
        var flood = parseColor('floodColor' in o ? o.floodColor : 'black');
        if (!flood) throw new TypeError('Invalid floodColor');
        var opacity = filterField(o, 'floodOpacity', 1);
        flood.rgba[3] *= Math.min(1, Math.max(0, opacity));
        return [2, dx, dy, Math.max(0, sigma[0]), Math.max(0, sigma[1])].concat(flood.rgba);
      case 'colorMatrix':
        var type = filterEnum(o, 'type', ['matrix', 'hueRotate', 'saturate', 'luminanceToAlpha']);
        if (type === 'matrix') {
          if (filterSequence(o.values, filterNumber).length !== 20)
            throw new TypeError('Expected a 4 by 5 color matrix');
        } else if (type !== 'luminanceToAlpha') filterNumber(o.values);
        break;
      case 'convolveMatrix':
        var rows = filterSequence(o.kernelMatrix, function(row) {
          return filterSequence(row, filterNumber);
        });
        if (!rows.length || (rows.length > 1 && !rows[0].length) ||
            rows.some(function(row) { return row.length !== rows[0].length; }))
          throw new TypeError('Expected a rectangular kernel matrix');
        ['divisor', 'bias', 'targetX', 'targetY'].forEach(function(key) { filterField(o, key); });
        filterEnum(o, 'edgeMode', ['duplicate', 'wrap', 'none']);
        break;
      case 'turbulence':
        var freq = filterPair('baseFrequency' in o ? o.baseFrequency : 0);
        if (freq[0] < 0 || freq[1] < 0 || filterField(o, 'numOctaves', 1) < 0)
          throw new TypeError('Invalid turbulence frequency or octaves');
        filterField(o, 'seed');
        filterEnum(o, 'type', ['turbulence', 'fractalNoise']);
        filterEnum(o, 'stitchTiles', ['noStitch', 'stitch']);
        break;
      case 'componentTransfer':
        ['funcR', 'funcG', 'funcB', 'funcA'].forEach(function(key) {
          if (key in o) transferFunction(o[key]);
        });
        break;
      default:
        throw new TypeError('Unknown CanvasFilter primitive');
    }
    return [0];
  }
  function CanvasFilter(input) {
    if (!new.target) throw new TypeError('CanvasFilter requires new');
    needs(arguments, 1, 'CanvasFilter');
    var payload;
    if (typeof input === 'string') {
      payload = cssFilter(input, 10);
      if (!payload) throw new TypeError('Invalid CSS filter');
    } else if (filterObject(input) && typeof input[Symbol.iterator] === 'function') {
      var effects = filterSequence(input, filterPrimitive);
      payload = effects.length === 1 ? effects[0] : [0];
    } else {
      payload = filterPrimitive(input);
    }
    set(canvasFilters, this, payload);
  }
  exposeInterface('CanvasFilter', CanvasFilter);
