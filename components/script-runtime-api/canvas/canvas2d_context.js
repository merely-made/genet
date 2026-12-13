// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

// Part four of the canvas2d.js script (concatenated in lib.rs): the
// context members and the two context interfaces.

  // ----- The context -------------------------------------------------------
  function emitShadow(rec) {
    var s = rec.state;
    emit(rec, [OP.SET_SHADOW, s.shadowOffsetX, s.shadowOffsetY, s.shadowBlur].concat(s.shadowColor.rgba));
  }
  function emitString(rec, code, prefix, s) {
    emit(rec, [code].concat(prefix, str(rec, s)));
  }
  // Before a draw that paints with fill or stroke: send a gradient or
  // pattern whose contents changed since the host last saw it.
  // Clear the origin-clean flag here and on the host, which carries it on
  // committed frames.
  function taint(rec) {
    if (rec.tainted) return;
    rec.tainted = true;
    flush(rec, Q.TAINT);
  }
  function syncStyle(rec, stroke) {
    var s = rec.state, style = stroke ? s.stroke : s.fill, key = stroke ? 'strokeSent' : 'fillSent';
    var g = style.gradient && get(gradients, style.gradient);
    var p = style.pattern && get(patterns, style.pattern);
    refreshFilter(rec);
    if (s.filterTaints || (p && !p.clean)) taint(rec);
    var source = g || p;
    if (!source || s[key] === source.version) return;
    s[key] = source.version;
    if (g) {
      var kind = g.kind === 'linear' ? 0 : g.kind === 'radial' ? 1 : 2;
      emit(rec, [OP.SET_STYLE_GRADIENT, stroke ? 1 : 0, kind].concat(g.coords, [g.stops.length / 5], g.stops));
    } else {
      emit(rec, [OP.SET_STYLE_PATTERN, stroke ? 1 : 0, p.id, REPETITION.indexOf(p.repetition)].concat(p.matrix));
    }
  }
  function setStyle(rec, stroke, value) {
    var s = rec.state, key = stroke ? 'stroke' : 'fill', sent = stroke ? 'strokeSent' : 'fillSent';
    if (value !== null && typeof value === 'object') {
      if (has(gradients, value)) { s[key] = { gradient: value }; s[sent] = -1; return; }
      if (has(patterns, value)) { s[key] = { pattern: value }; s[sent] = -1; return; }
    }
    var parsed = parseColor(String(value));
    if (!parsed) return;
    s[key] = parsed;
    s[sent] = -1;
    emit(rec, [OP.SET_STYLE_COLOR, stroke ? 1 : 0].concat(parsed.rgba));
  }
  function styleValue(style) { return style.gradient || style.pattern || style.css; }

  // CSS <length> for letterSpacing and wordSpacing: [serialized, px] or null.
  var LENGTH = /^([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)(px|em|rem|ex|ch|in|cm|mm|pt|pc|q|vw|vh|vmin|vmax)?$/i;
  var PX = { px: 1, 'in': 96, cm: 96 / 2.54, mm: 96 / 25.4, q: 96 / 101.6, pt: 4 / 3, pc: 16 };
  function fontSizePx(font) {
    var m = /(\d*\.?\d+(?:e[+-]?\d+)?)px/i.exec(font);
    return m ? +m[1] : 10;
  }
  function spacing(value, font) {
    var m = LENGTH.exec(String(value).trim());
    if (!m) return null;
    var n = +m[1], unit = (m[2] || '').toLowerCase();
    if (!unit && n !== 0) return null;
    var size = fontSizePx(font), px;
    if (!unit) px = 0;
    else if (PX[unit] !== undefined) px = n * PX[unit];
    else if (unit === 'em' || unit === 'ch') px = n * size;
    else if (unit === 'ex') px = n * size / 2;
    else if (unit === 'rem') px = n * 16;
    else px = n * (unit === 'vw' || unit === 'vmax' ? 3 : 1.5);
    return [String(n) + (unit === 'q' ? 'Q' : unit || 'px'), px];
  }

  var proto = create(null);
  function attr(name, getter, setter) { proto[name] = { get: getter, set: setter }; }
  function fn(name, f) { proto[name] = { value: f }; }

  attr('canvas', function() { return record(this).canvas; });
  fn('getContextAttributes', function getContextAttributes() {
    var a = record(this).attributes;
    return { alpha: a.alpha, colorSpace: a.colorSpace, colorType: 'unorm8',
      desynchronized: a.desynchronized, willReadFrequently: a.willReadFrequently };
  });
  fn('isContextLost', function isContextLost() { return record(this).lost; });

  // State.
  fn('save', function save() {
    var rec = record(this);
    rec.stack.push(copyState(rec.state));
    emit(rec, [OP.SAVE]);
  });
  fn('restore', function restore() {
    var rec = record(this);
    if (!rec.stack.length) return;
    if (rec.stack[rec.stack.length - 1].layer === true)
      throw domError('InvalidStateError', 'Use endLayer to exit a layer.');
    rec.state = rec.stack.pop();
    emit(rec, [OP.RESTORE]);
  });
  fn('beginLayer', beginLayer);
  fn('endLayer', endLayer);
  fn('reset', function reset() {
    var rec = record(this);
    rec.state = defaultState();
    rec.stack = []; rec.layerDepth = 0;
    emit(rec, [OP.RESET]);
  });

  // Transforms.
  fn('scale', function scale(x, y) {
    var rec = record(this); needs(arguments, 2, 'scale');
    var v = [num(x), num(y)];
    if (allFinite(v)) multiply(rec, [v[0], 0, 0, v[1], 0, 0]);
  });
  fn('rotate', function rotate(angle) {
    var rec = record(this); needs(arguments, 1, 'rotate');
    var a = num(angle);
    if (isFinite(a)) multiply(rec, [cos(a), sin(a), -sin(a), cos(a), 0, 0]);
  });
  fn('translate', function translate(x, y) {
    var rec = record(this); needs(arguments, 2, 'translate');
    var v = [num(x), num(y)];
    if (allFinite(v)) multiply(rec, [1, 0, 0, 1, v[0], v[1]]);
  });
  fn('transform', function transform(a, b, c, d, e, f) {
    var rec = record(this); needs(arguments, 6, 'transform');
    var v = [num(a), num(b), num(c), num(d), num(e), num(f)];
    if (allFinite(v)) multiply(rec, v);
  });
  fn('getTransform', function getTransform() { return makeMatrix(record(this).state.matrix.slice()); });
  fn('setTransform', function setTransform(a, b, c, d, e, f) {
    var rec = record(this), v;
    if (arguments.length >= 6) v = [num(a), num(b), num(c), num(d), num(e), num(f)];
    else if (arguments.length <= 1) v = matrixInit(a);
    else needs(arguments, 6, 'setTransform');
    if (!allFinite(v)) return;
    rec.state.matrix = v;
    sendTransform(rec);
  });
  fn('resetTransform', function resetTransform() {
    var rec = record(this);
    rec.state.matrix = [1, 0, 0, 1, 0, 0];
    sendTransform(rec);
  });

  // Compositing, smoothing and filters.
  attr('globalAlpha', function() { return record(this).state.globalAlpha; }, function(v) {
    var rec = record(this), n = num(v);
    if (!isFinite(n) || n < 0 || n > 1) return;
    rec.state.globalAlpha = n;
    emit(rec, [OP.SET_ALPHA, n]);
  });
  attr('globalCompositeOperation', function() { return record(this).state.composite; }, function(v) {
    var rec = record(this), s = String(v), index = COMPOSITE.indexOf(s);
    if (index === -1) return;
    rec.state.composite = s;
    emit(rec, [OP.SET_COMPOSITE, index]);
  });
  function smoothing(rec) {
    emit(rec, [OP.SET_SMOOTHING, rec.state.imageSmoothingEnabled ? 1 : 0,
      QUALITY.indexOf(rec.state.imageSmoothingQuality)]);
  }
  attr('imageSmoothingEnabled', function() { return record(this).state.imageSmoothingEnabled; }, function(v) {
    var rec = record(this);
    rec.state.imageSmoothingEnabled = !!v;
    smoothing(rec);
  });
  attr('imageSmoothingQuality', function() { return record(this).state.imageSmoothingQuality; }, function(v) {
    var rec = record(this), s = String(v);
    if (QUALITY.indexOf(s) === -1) return;
    rec.state.imageSmoothingQuality = s;
    smoothing(rec);
  });
  attr('filter', function() { return record(this).state.filter; }, function(v) {
    var rec = record(this), payload = get(canvasFilters, v);
    if (!payload) {
      if (typeof v === 'symbol') throw new TypeError('Invalid filter');
      v = String(v);
      payload = cssFilter(v, fontSizePx(rec.state.font));
      if (!payload) return;
    }
    rec.state.filter = v;
    rec.state.liveFilter = Array.isArray(payload) ? null : payload;
    sendFilter(rec, payload);
  });

  // Fill and stroke styles.
  attr('fillStyle', function() { return styleValue(record(this).state.fill); },
    function(v) { setStyle(record(this), false, v); });
  attr('strokeStyle', function() { return styleValue(record(this).state.stroke); },
    function(v) { setStyle(record(this), true, v); });
  fn('createLinearGradient', function createLinearGradient(x0, y0, x1, y1) {
    record(this); needs(arguments, 4, 'createLinearGradient');
    var c = [finiteDouble(x0, 'x0'), finiteDouble(y0, 'y0'), finiteDouble(x1, 'x1'), finiteDouble(y1, 'y1')];
    return makeGradient('linear', c.concat([0, 0]));
  });
  fn('createRadialGradient', function createRadialGradient(x0, y0, r0, x1, y1, r1) {
    record(this); needs(arguments, 6, 'createRadialGradient');
    var c = [finiteDouble(x0, 'x0'), finiteDouble(y0, 'y0'), finiteDouble(r0, 'r0'),
      finiteDouble(x1, 'x1'), finiteDouble(y1, 'y1'), finiteDouble(r1, 'r1')];
    if (c[2] < 0 || c[5] < 0) throw domError('IndexSizeError', 'A radius is negative.');
    return makeGradient('radial', c);
  });
  fn('createConicGradient', function createConicGradient(angle, x, y) {
    record(this); needs(arguments, 3, 'createConicGradient');
    var c = [finiteDouble(angle, 'startAngle'), finiteDouble(x, 'x'), finiteDouble(y, 'y')];
    return makeGradient('conic', c.concat([0, 0, 0]));
  });
  fn('createPattern', function createPattern(image, repetition) {
    record(this); needs(arguments, 2, 'createPattern');
    var source = imageSource(image);
    var rep = repetition === null ? '' : String(repetition);
    if (rep === '') rep = 'repeat';
    if (REPETITION.indexOf(rep) === -1) throw domError('SyntaxError', "'" + rep + "' is not a valid repetition.");
    if (!source) return null;
    var object = create(CanvasPattern.prototype);
    set(patterns, object, { id: source.id, repetition: rep, matrix: [1, 0, 0, 1, 0, 0], version: ++styleVersion,
      clean: source.clean !== false });
    if (source.temp && releaseImages) releaseImages.register(object, source.id);
    return object;
  });

  // Shadows.
  ['shadowOffsetX', 'shadowOffsetY', 'shadowBlur'].forEach(function(name) {
    attr(name, function() { return record(this).state[name]; }, function(v) {
      var rec = record(this), n = num(v);
      if (!isFinite(n) || (name === 'shadowBlur' && n < 0)) return;
      rec.state[name] = n;
      emitShadow(rec);
    });
  });
  attr('shadowColor', function() { return record(this).state.shadowColor.css; }, function(v) {
    var rec = record(this), parsed = parseColor(String(v));
    if (!parsed) return;
    rec.state.shadowColor = parsed;
    emitShadow(rec);
  });

  // Line styles.
  attr('lineWidth', function() { return record(this).state.lineWidth; }, function(v) {
    var rec = record(this), n = num(v);
    if (!isFinite(n) || n <= 0) return;
    rec.state.lineWidth = n;
    emit(rec, [OP.SET_LINE_WIDTH, n]);
  });
  attr('miterLimit', function() { return record(this).state.miterLimit; }, function(v) {
    var rec = record(this), n = num(v);
    if (!isFinite(n) || n <= 0) return;
    rec.state.miterLimit = n;
    emit(rec, [OP.SET_MITER_LIMIT, n]);
  });
  attr('lineCap', function() { return record(this).state.lineCap; }, function(v) {
    var rec = record(this), s = String(v), index = CAPS.indexOf(s);
    if (index === -1) return;
    rec.state.lineCap = s;
    emit(rec, [OP.SET_LINE_CAP, index]);
  });
  attr('lineJoin', function() { return record(this).state.lineJoin; }, function(v) {
    var rec = record(this), s = String(v), index = JOINS.indexOf(s);
    if (index === -1) return;
    rec.state.lineJoin = s;
    emit(rec, [OP.SET_LINE_JOIN, index]);
  });
  attr('lineDashOffset', function() { return record(this).state.dashOffset; }, function(v) {
    var rec = record(this), n = num(v);
    if (!isFinite(n)) return;
    rec.state.dashOffset = n;
    emit(rec, [OP.SET_DASH_OFFSET, n]);
  });
  fn('setLineDash', function setLineDash(segments) {
    var rec = record(this); needs(arguments, 1, 'setLineDash');
    if (segments === null || typeof segments !== 'object' || typeof segments[Symbol.iterator] !== 'function')
      throw new TypeError("Failed to execute 'setLineDash': The provided value cannot be converted to a sequence.");
    var list = [];
    for (var item of segments) list.push(num(item));
    for (var i = 0; i < list.length; i++) if (!isFinite(list[i]) || list[i] < 0) return;
    if (list.length % 2) list = list.concat(list);
    rec.state.dash = list;
    emit(rec, [OP.SET_DASH, list.length].concat(list));
  });
  fn('getLineDash', function getLineDash() { return record(this).state.dash.slice(); });

  // Text styles.
  attr('font', function() { return record(this).state.font; }, function(v) {
    var rec = record(this), font = native.Font(String(v));
    if (font === null) return;
    rec.state.font = font;
    rec.state.fontStretch = 'normal';
    rec.state.fontVariantCaps = 'normal';
    emitString(rec, OP.SET_FONT, [], font);
  });
  TEXT_ENUMS.forEach(function(pair, index) {
    var name = pair[0], list = pair[1];
    attr(name, function() { return record(this).state[name]; }, function(v) {
      var rec = record(this), s = String(v), at = list.indexOf(s);
      if (at === -1) return;
      rec.state[name] = s;
      emit(rec, [OP.SET_TEXT_ENUM, index, at]);
    });
  });
  ['letterSpacing', 'wordSpacing'].forEach(function(name, word) {
    attr(name, function() { return record(this).state[name]; }, function(v) {
      var rec = record(this), parsed = spacing(v, rec.state.font);
      if (!parsed) return;
      rec.state[name] = parsed[0];
      emitString(rec, OP.SET_SPACING, [word, parsed[1]], parsed[0]);
    });
  });
  attr('lang', function() { return record(this).state.lang; }, function(v) {
    var rec = record(this), s = String(v);
    rec.state.lang = s;
    emitString(rec, OP.SET_LANG, [], s);
  });

  // Paths.
  function pathOps(path) {
    var p = path !== null && typeof path === 'object' ? get(paths, path) : undefined;
    if (!p) throw new TypeError("parameter 1 is not of type 'Path2D'.");
    return p.ops;
  }
  function pathArgument(ops) { return ops ? [ops.length].concat(ops) : [-1]; }
  // (path?, ...rest): the Path2D's ops or null, and the remaining arguments.
  function splitPath(args) {
    var first = args[0];
    if (first !== null && typeof first === 'object' && has(paths, first))
      return [pathOps(first), Array.prototype.slice.call(args, 1)];
    return [null, Array.prototype.slice.call(args)];
  }
  O.keys(pathMethods).forEach(function(name) { fn(name, pathMethods[name]); });
  fn('beginPath', function beginPath() { emit(record(this), [OP.BEGIN_PATH]); });
  fn('fill', function fill() {
    var rec = record(this), split = splitPath(arguments);
    var rule = fillRule(split[1][0]);
    syncStyle(rec, false);
    emit(rec, [OP.FILL, rule].concat(pathArgument(split[0])));
  });
  fn('stroke', function stroke() {
    var rec = record(this), split = splitPath(arguments);
    if (arguments.length && !split[0]) pathOps(arguments[0]);
    syncStyle(rec, true);
    emit(rec, [OP.STROKE].concat(pathArgument(split[0])));
  });
  fn('clip', function clip() {
    var rec = record(this), split = splitPath(arguments);
    var rule = fillRule(split[1][0]);
    emit(rec, [OP.CLIP, rule].concat(pathArgument(split[0])));
  });
  fn('isPointInPath', function isPointInPath() {
    var rec = record(this), split = splitPath(arguments), rest = split[1];
    needs(rest, 2, 'isPointInPath');
    var x = num(rest[0]), y = num(rest[1]), rule = fillRule(rest[2]);
    if (!isFinite(x) || !isFinite(y)) return false;
    return flush(rec, Q.POINT_IN_PATH, x, y, rule, split[0] ? new F64(split[0]) : null) === '1';
  });
  fn('isPointInStroke', function isPointInStroke() {
    var rec = record(this), split = splitPath(arguments), rest = split[1];
    needs(rest, 2, 'isPointInStroke');
    var x = num(rest[0]), y = num(rest[1]);
    if (!isFinite(x) || !isFinite(y)) return false;
    return flush(rec, Q.POINT_IN_STROKE, x, y, split[0] ? new F64(split[0]) : null) === '1';
  });
  fn('drawFocusIfNeeded', function drawFocusIfNeeded() {
    var split = splitPath(arguments);
    record(this);
    needs(split[1], 1, 'drawFocusIfNeeded');
  });

  // Rectangles.
  function rectOp(code, name, style) {
    fn(name, function(x, y, w, h) {
      var rec = record(this); needs(arguments, 4, name);
      var v = [num(x), num(y), num(w), num(h)];
      if (!allFinite(v)) return;
      if (style !== undefined) syncStyle(rec, style);
      emit(rec, [code].concat(v));
    });
  }
  rectOp(OP.FILL_RECT, 'fillRect', false);
  rectOp(OP.STROKE_RECT, 'strokeRect', true);
  rectOp(OP.CLEAR_RECT, 'clearRect');

  // Text.
  function textOp(code, name, stroke) {
    fn(name, function(text, x, y) {
      var rec = record(this); needs(arguments, 3, name);
      var s = String(text), v = [num(x), num(y)], max = arguments[3];
      var hasMax = max !== undefined;
      max = hasMax ? num(max) : 0;
      if (!allFinite(v) || !isFinite(max)) return;
      syncStyle(rec, stroke);
      emit(rec, [code].concat(str(rec, s), v, [hasMax ? 1 : 0, max]));
    });
  }
  textOp(OP.FILL_TEXT, 'fillText', false);
  textOp(OP.STROKE_TEXT, 'strokeText', true);
  fn('measureText', function measureText(text) {
    var rec = record(this); needs(arguments, 1, 'measureText');
    flush(rec, Q.MEASURE, String(text), scratchBytes);
    var object = create(TextMetrics.prototype);
    set(metrics, object, Array.prototype.slice.call(scratch, 0, 12));
    return object;
  });

  // Images.
  fn('drawImage', function drawImage(image) {
    var rec = record(this), n = arguments.length;
    if (n !== 3 && n !== 5 && n !== 9)
      throw new TypeError('drawImage takes 3, 5 or 9 arguments, but ' + n + ' were given.');
    var v = [];
    for (var i = 1; i < n; i++) v.push(num(arguments[i]));
    var source = imageSource(image);
    if (!source) return;
    if (!allFinite(v)) {
      if (source.temp) native.ReleaseImage(source.id);
      return;
    }
    var w = source.width, h = source.height, rect;
    if (n === 3) rect = [0, 0, w, h, v[0], v[1], w, h];
    else if (n === 5) rect = [0, 0, w, h, v[0], v[1], v[2], v[3]];
    else rect = v;
    if (!rect[2] || !rect[3]) {
      if (source.temp) native.ReleaseImage(source.id);
      return;
    }
    refreshFilter(rec);
    if (rec.state.filterTaints || source.clean === false) taint(rec);
    emit(rec, [OP.DRAW_IMAGE, source.id].concat(rect));
    if (source.temp) rec.temp.push(source.id);
  });

  // Pixel manipulation.
  fn('createImageData', function createImageData(a, b) {
    record(this); needs(arguments, 1, 'createImageData');
    if (arguments.length === 1 || has(imageData, a)) {
      var d = get(imageData, a);
      if (!d) throw new TypeError("parameter 1 is not of type 'ImageData'.");
      return newImageData(d.width, d.height, blankData(d.width, d.height), d.colorSpace);
    }
    var w = abs(enforceLong(a, 'sw')), h = abs(enforceLong(b, 'sh'));
    if (!w || !h) throw domError('IndexSizeError', 'The source width or height is zero.');
    return newImageData(w, h, blankData(w, h), settingsSpace(arguments[2]));
  });
  fn('getImageData', function getImageData(sx, sy, sw, sh) {
    var rec = record(this); needs(arguments, 4, 'getImageData');
    if (rec.layerDepth) throw domError('InvalidStateError', 'Canvas has open layers.');
    var rect = [enforceLong(sx, 'sx'), enforceLong(sy, 'sy'), enforceLong(sw, 'sw'), enforceLong(sh, 'sh')];
    if (!rect[2] || !rect[3]) throw domError('IndexSizeError', 'The source width or height is zero.');
    if (rec.tainted) throw domError('SecurityError', 'The canvas has been tainted by cross-origin data.');
    var space = settingsSpace(arguments[4]);
    var w = abs(rect[2]), h = abs(rect[3]), data = blankData(w, h);
    flush(rec, Q.GET_IMAGE_DATA, rect[0], rect[1], rect[2], rect[3], data);
    return newImageData(w, h, data, space);
  });
  fn('putImageData', function putImageData(image, dx, dy) {
    var rec = record(this), n = arguments.length;
    needs(arguments, 3, 'putImageData');
    if (rec.layerDepth) throw domError('InvalidStateError', 'Canvas has open layers.');
    var d = get(imageData, image);
    if (!d) throw new TypeError("parameter 1 is not of type 'ImageData'.");
    var at = [enforceLong(dx, 'dx'), enforceLong(dy, 'dy')], dirty = null;
    if (n >= 4) {
      needs(arguments, 7, 'putImageData');
      dirty = new F64([enforceLong(arguments[3], 'dirtyX'), enforceLong(arguments[4], 'dirtyY'),
        enforceLong(arguments[5], 'dirtyWidth'), enforceLong(arguments[6], 'dirtyHeight')]);
    }
    if (d.data.buffer.detached || d.data.length !== d.width * d.height * 4)
      throw domError('InvalidStateError', 'The ImageData has been detached.');
    flush(rec, Q.PUT_IMAGE_DATA, d.data, d.width, d.height, at[0], at[1], dirty);
  });

  // ----- Interfaces over the shared members ---------------------------------
  // OffscreenCanvasRenderingContext2D has no CanvasSettings or
  // CanvasUserInterface members.
  var WINDOW_ONLY = { drawFocusIfNeeded: true };
  function install(ctor, windowContext) {
    O.keys(proto).forEach(function(name) {
      if (!windowContext && WINDOW_ONLY[name]) return;
      var d = proto[name];
      if (d.value) method(ctor.prototype, name, d.value);
      else attribute(ctor.prototype, name, d.get, d.set);
    });
  }
  function OffscreenCanvasRenderingContext2D() { illegal(); }
  install(OffscreenCanvasRenderingContext2D, false);
  exposeInterface('OffscreenCanvasRenderingContext2D', OffscreenCanvasRenderingContext2D);

  function contextAttributes(options) {
    // Browsers (and WPT) accept a primitive here as an empty dictionary.
    var o = options !== null && (typeof options === 'object' || typeof options === 'function') ? options : {};
    var alpha = o.alpha === undefined ? true : !!o.alpha;
    var colorSpace = o.colorSpace === undefined ? 'srgb' : enumValue(o.colorSpace, COLOR_SPACES, 'PredefinedColorSpace');
    if (o.colorType !== undefined) enumValue(o.colorType, ['unorm8', 'float16'], 'CanvasColorType');
    return { alpha: alpha, colorSpace: colorSpace,
      desynchronized: o.desynchronized === undefined ? false : !!o.desynchronized,
      willReadFrequently: o.willReadFrequently === undefined ? false : !!o.willReadFrequently };
  }
  // A context over a new host bitmap; null when the host refuses one.
  // `placeholder`: the element an OffscreenCanvas from
  // transferControlToOffscreen commits its frames to, or 0.
  function makeContext(ctor, canvas, ref, size, attributes, placeholder) {
    // Flags: 1 opaque, 2 willReadFrequently (keeps the bitmap on the CPU).
    var flags = (attributes.alpha ? 0 : 1) | (attributes.willReadFrequently ? 2 : 0);
    var id = native.Create(ref, size[0], size[1], flags, placeholder || 0);
    if (id === null) return null;
    var context = create(ctor.prototype);
    set(records, context, newRecord(canvas, ref, +id, attributes));
    return context;
  }
  function resizeRecord(rec, width, height) {
    rec.state = defaultState();
    rec.stack = []; rec.layerDepth = 0;
    rec.len = 0; rec.strs = []; rec.strLen = 0;
    flush(rec, Q.RESIZE, width, height);
  }

  // HTMLCanvasElement's 2D context, through the bridge dom/bootstrap.js made.
  if (isWindow) {
    var CanvasRenderingContext2D = function CanvasRenderingContext2D() { illegal(); };
    install(CanvasRenderingContext2D, true);
    exposeInterface('CanvasRenderingContext2D', CanvasRenderingContext2D);
    var elementContexts = new WeakMap();
    // Element contexts by registry id, for device loss (R4).
    var byId = new Map(), Ref = globalThis.WeakRef;
    function lossEvent(context, type, cancelable) {
      var rec = get(records, context);
      return rec.canvas.dispatchEvent(new globalThis.Event(type, { cancelable: cancelable }));
    }
    Object.defineProperty(globalThis, '__canvas2dLoss', { configurable: true, value: function(lost, restored) {
      // Comma-separated registry ids, from the host.
      function each(text, f) {
        if (!text) return;
        text.split(',').forEach(function(item) {
          var id = +item;
          var ref = byId.get(id), context = ref && (Ref ? ref.deref() : ref);
          if (context) f(id, context, get(records, context)); else byId.delete(id);
        });
      }
      each(lost, function(id, context, rec) {
        rec.lost = true;
        rec.state = defaultState(); rec.stack = []; rec.layerDepth = 0; rec.len = 0; rec.strs = []; rec.strLen = 0;
        // Cancelling the event keeps the context lost.
        if (lossEvent(context, 'contextlost', true)) native.Restore(id);
      });
      each(restored, function(id, context, rec) {
        rec.lost = false;
        lossEvent(context, 'contextrestored', false);
      });
    } });
    if (bridge) {
      bridge.getContext = function(canvas, options) {
        var context = get(elementContexts, canvas);
        if (context) return context;
        context = makeContext(CanvasRenderingContext2D, canvas, canvas.__ref, [0, 0], contextAttributes(options));
        if (context) {
          set(elementContexts, canvas, context);
          var id = get(records, context).id;
          byId.set(id, Ref ? new Ref(context) : context);
        }
        return context;
      };
      bridge.has = function(canvas) { return has(elementContexts, canvas); };
      bridge.resized = function(canvas) {
        var context = get(elementContexts, canvas);
        if (context) resizeRecord(get(records, context), 0, 0);
      };
    }
    var HTMLCanvas = globalThis.HTMLCanvasElement;
    sourceHooks.push(function(image) {
      if (!(image instanceof HTMLCanvas)) return undefined;
      var context = get(elementContexts, image);
      return snapshotSource(context && get(records, context), image.width, image.height);
    });
  }

  agent.canvas2d = {
    makeContext: makeContext, resize: resizeRecord, attributes: contextAttributes,
    snapshot: snapshotSource, sourceHooks: sourceHooks, records: records, query: flush, Q: Q,
    imageOp: native.Image, releaseImage: native.ReleaseImage, imageSource: imageSource, bridge: bridge,
    placeholder: native.Placeholder,
    installFilterImage: function(load, filters) { loadFilterImage = load; loadFilterDocument = filters; },
    OffscreenContext: OffscreenCanvasRenderingContext2D, imageData: imageData,
    newImageData: newImageData, domError: domError, enforceUnsignedLong: enforceUnsignedLong,
    enumValue: enumValue, exposeInterface: exposeInterface, method: method, attribute: attribute,
    elementContext: isWindow ? function(canvas) { return get(elementContexts, canvas); } : null
  };
})();
