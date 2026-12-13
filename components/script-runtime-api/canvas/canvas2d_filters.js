// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  // ----- Canvas filters -----------------------------------------------------
  // Numeric steps are snapshots. SVG references are resolved at draw time;
  // save/restore and assignment retain the original CanvasFilter object.
  var canvasFilters = new WeakMap();
  function filterList(effects) {
    if (!effects.length) return [0];
    if (effects.length === 1) return effects[0];
    var payload = [10, effects.length];
    for (var i = 0; i < effects.length; ++i)
      for (var j = 0; j < effects[i].length; ++j) payload.push(effects[i][j]);
    return payload;
  }
  function cssFilter(text, size) {
    var w = isWindow ? +globalThis.innerWidth : 0, h = isWindow ? +globalThis.innerHeight : 0;
    var count = native.Filter(text, scratchBytes, size, scratch.length, w, h);
    if (count === null) return null;
    var data = scratch;
    if (count > data.length) {
      data = new F64(+count);
      native.Filter(text, new U8(data.buffer), size, data.length, w, h);
    }
    var tokens = Array.prototype.slice.call(data, 0, +count), effects = [], live = false;
    for (var i = 0; i < tokens.length;) {
      var n = tokens[i++];
      if (n > 0) {
        effects.push(tokens.slice(i, i + n));
        i += n;
      } else {
        var url = '';
        for (var j = 0; j < -n - 1; ++j) url += String.fromCharCode(tokens[i++]);
        effects.push(url);
        live = true;
      }
    }
    return live ? { steps: effects } : filterList(effects);
  }

  function resolveFilter(definition, rec) {
    if (Array.isArray(definition)) return definition;
    var steps = definition.steps, effects = [], valid = true;
    var security = { taints: false, temp: [], canvas: rec.canvas };
    for (var i = 0; i < steps.length; i++) {
      if (typeof steps[i] !== 'string') effects.push(steps[i]);
      else {
        // A missing resource invalidates the whole list. Still inspect the
        // remaining references for paints or images that require tainting.
        try { effects.push(svgGraph(steps[i], security)); }
        catch (_) { valid = false; }
      }
    }
    var payload = valid ? filterList(effects) : [0];
    payload.taints = security.taints;
    payload.temp = security.temp;
    return payload;
  }

  function sendFilter(rec, definition) {
    var payload = resolveFilter(definition, rec);
    rec.state.filterTaints = !!payload.taints;
    emit(rec, [OP.SET_FILTER].concat(payload));
    // reserve() can flush the previous buffer. Attach temporary registry
    // handles only after emitting the command that owns their lifetime.
    if (payload.temp) for (var id of payload.temp) rec.temp.push(id);
  }

  function refreshFilter(rec) {
    if (rec.state.liveFilter) sendFilter(rec, rec.state.liveFilter);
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
    var type = filterEnum(o, 'type', ['identity', 'table', 'discrete', 'linear', 'gamma']);
    var values = 'tableValues' in o ? filterSequence(o.tableValues, filterNumber) : [];
    var slope = filterField(o, 'slope', 1), intercept = filterField(o, 'intercept', 0);
    var amp = filterField(o, 'amplitude', 1), exponent = filterField(o, 'exponent', 1);
    var offset = filterField(o, 'offset', 0);
    if (type === 'linear') return [3, slope, intercept];
    if (type === 'gamma') return [4, amp, exponent, offset];
    if (type === 'identity') return [0];
    return [type === 'table' ? 1 : 2, values.length].concat(values);
  }
  // Numeric snapshots have no remaining dependencies on user dictionaries.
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
          var values = filterSequence(o.values, filterNumber);
          if (values.length !== 20) throw new TypeError('Expected a 4 by 5 color matrix');
          return [3].concat(values);
        }
        if (type === 'luminanceToAlpha') return [6];
        return [type === 'saturate' ? 5 : 4, filterNumber(o.values)];
      case 'convolveMatrix':
        var rows = filterSequence(o.kernelMatrix, function(row) {
          return filterSequence(row, filterNumber);
        });
        if (!rows.length || (rows.length > 1 && !rows[0].length) ||
            rows.some(function(row) { return row.length !== rows[0].length; }))
          throw new TypeError('Expected a rectangular kernel matrix');
        var width = rows[0].length, height = rows.length;
        var divisor = filterField(o, 'divisor', 0), bias = filterField(o, 'bias', 0);
        var tx = Math.trunc(filterField(o, 'targetX', width / 2));
        var ty = Math.trunc(filterField(o, 'targetY', height / 2));
        var edges = ['duplicate', 'wrap', 'none'];
        var edge = edges.indexOf(filterEnum(o, 'edgeMode', edges));
        if (!width) return [0];
        if (tx < 0 || tx >= width || ty < 0 || ty >= height)
          throw new TypeError('Kernel target is outside the matrix');
        var weights = [], sum = 0;
        rows.forEach(function(row) { row.forEach(function(x) { weights.push(x); sum += x; }); });
        return [8, width, height, tx, ty, filterNumber(divisor || sum || 1), bias,
                edge, o.preserveAlpha ? 1 : 0].concat(weights);
      case 'turbulence':
        var freq = filterPair('baseFrequency' in o ? o.baseFrequency : 0);
        var octaves = filterField(o, 'numOctaves', 1);
        if (freq[0] < 0 || freq[1] < 0 || octaves < 0)
          throw new TypeError('Invalid turbulence frequency or octaves');
        return [9, freq[0], freq[1], octaves, filterField(o, 'seed', 0),
                filterEnum(o, 'type', ['turbulence', 'fractalNoise']) === 'fractalNoise' ? 1 : 0,
                filterEnum(o, 'stitchTiles', ['noStitch', 'stitch']) === 'stitch' ? 1 : 0];
      case 'componentTransfer':
        var channels = [7];
        ['funcR', 'funcG', 'funcB', 'funcA'].forEach(function(key) {
          channels = channels.concat(key in o ? transferFunction(o[key]) : [0]);
        });
        return channels;
      default:
        return [0];
    }
  }
  function dictionaryFilter(input) {
    if (typeof input[Symbol.iterator] !== 'function') return filterPrimitive(input);
    return filterList(filterSequence(input, filterPrimitive));
  }
  function CanvasFilter(input) {
    if (!new.target) throw new TypeError('CanvasFilter requires new');
    needs(arguments, 1, 'CanvasFilter');
    var payload;
    if (typeof input === 'string') {
      payload = cssFilter(input, 10);
      if (!payload) throw new TypeError('Invalid CSS filter');
    } else {
      if (!filterObject(input)) throw new TypeError('Expected a filter dictionary');
      payload = dictionaryFilter(input);
    }
    set(canvasFilters, this, payload);
  }
  exposeInterface('CanvasFilter', CanvasFilter);

  // Layer boundaries save outer effects while the group is open.
  function beginLayer() {
    var rec = record(this), options = arguments[0];
    if (options != null && !filterObject(options)) throw new TypeError('Expected layer options');
    var filter = options == null ? null : options.filter;
    var payload = filter == null ? [0] : get(canvasFilters, filter);
    if (!payload) {
      payload = filterObject(filter) ? dictionaryFilter(filter) :
        cssFilter(String(filter), fontSizePx(rec.state.font)) || [0];
    }
    payload = resolveFilter(payload, rec);
    refreshFilter(rec);
    var defaults = defaultState();
    rec.stack.push({ layer: true, outer: copyState(rec.state), taints: !!payload.taints });
    rec.layerDepth++;
    ['composite', 'globalAlpha', 'filter', 'filterTaints', 'liveFilter', 'shadowOffsetX', 'shadowOffsetY', 'shadowBlur',
     'shadowColor'].forEach(function(k) { rec.state[k] = defaults[k]; });
    emit(rec, [OP.BEGIN_LAYER].concat(payload));
    if (payload.temp) for (var id of payload.temp) rec.temp.push(id);
  }
  function endLayer() {
    var rec = record(this);
    if (!rec.stack.length || !rec.stack[rec.stack.length - 1].layer)
      throw domError('InvalidStateError', 'There is no matching layer.');
    var layer = rec.stack.pop();
    rec.state = layer.outer;
    rec.layerDepth--;
    emit(rec, [OP.END_LAYER]);
    if (layer.taints || rec.state.filterTaints) taint(rec);
  }
