// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  // ----- Canvas filters -----------------------------------------------------
  // Snapshots hold only the resolved SET_FILTER payload; save/restore and
  // assignment between contexts retain the original CanvasFilter object.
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
    // Snapshot before resolving URLs: resolving a color reuses scratch.
    var tokens = Array.prototype.slice.call(data, 0, +count), effects = [];
    for (var i = 0; i < tokens.length;) {
      var n = tokens[i++];
      if (n > 0) {
        effects.push(tokens.slice(i, i + n));
        i += n;
      } else {
        var url = '';
        for (var j = 0; j < -n - 1; ++j) url += String.fromCharCode(tokens[i++]);
        if (!appendSvgFilter(url, effects)) {
          var fallback = [0];
          fallback.taints = !!effects.taints;
          return fallback;
        }
      }
    }
    var payload = filterList(effects);
    payload.taints = !!effects.taints;
    return payload;
  }

  // Same-document SVG primitives share the validated dictionary path.
  // A named intermediate that is not the previous result needs a graph,
  // and cannot be silently represented by sequential operations.
  function appendSvgFilter(url, effects) {
    if (!isWindow || url.charAt(0) !== '#') return false;
    try {
      var element = document.getElementById(decodeURIComponent(url.slice(1)));
      if (!element || element.localName.toLowerCase() !== 'filter') return false;
      // A paint derived from currentColor can depend on link history.
      // Propagate the flag even for unsupported primitives; never read a
      // visited color or treat the filtered bitmap as origin-clean.
      for (var paint = element.firstElementChild; paint; paint = paint.nextElementSibling) {
        if (['feflood', 'fedropshadow', 'fediffuselighting', 'fespecularlighting'].indexOf(
            paint.localName.toLowerCase()) === -1) continue;
        if (/\bcurrentcolor\b/i.test([paint.getAttribute('flood-color'),
            paint.getAttribute('lighting-color'), paint.getAttribute('style')].join(' '))) effects.taints = true;
      }
      var previous = 'SourceGraphic';
      for (var child = element.firstElementChild; child; child = child.nextElementSibling) {
        var input = child.getAttribute('in');
        if (input && input !== previous) return false;
        previous = child.getAttribute('result');
        var item = svgPrimitive(child);
        if (!item) return false;
        effects.push(filterPrimitive(item));
      }
      return true;
    } catch (_) { return false; }
  }
  function svgPrimitive(node) {
    function attr(key, fallback) {
      var value = node.getAttribute(key);
      return value === null ? fallback : value;
    }
    function numbers(text) {
      text = text.trim();
      return text ? text.split(/[ ,\t\n\r]+/).map(filterNumber) : [];
    }
    function pair(text) {
      var values = numbers(text);
      return values.length === 1 ? values[0] : values;
    }
    switch (node.localName.toLowerCase()) {
      case 'fegaussianblur':
        return {name: 'gaussianBlur', stdDeviation: pair(attr('stdDeviation', '0'))};
      case 'feflood':
        var color = parseColor(attr('flood-color', 'black'));
        if (!color) return null;
        var rgba = color.rgba;
        return {name: 'colorMatrix', values: [
          0,0,0,0,rgba[0], 0,0,0,0,rgba[1], 0,0,0,0,rgba[2],
          0,0,0,0,rgba[3] * Math.min(1, Math.max(0, +attr('flood-opacity', 1)))]};
      case 'fedropshadow':
        return {name: 'dropShadow', dx: attr('dx', 2), dy: attr('dy', 2),
                stdDeviation: pair(attr('stdDeviation', '2')), floodColor: attr('flood-color', 'black'),
                floodOpacity: attr('flood-opacity', 1)};
      case 'fecolormatrix':
        var type = attr('type', 'matrix');
        var values = attr('values', type === 'saturate' ? '1' : '0');
        if (type === 'matrix' && !node.hasAttribute('values')) return {name: 'colorMatrix', type: 'saturate', values: 1};
        return {name: 'colorMatrix', type: type, values: type === 'matrix' ? numbers(values) : values};
      case 'fecomponenttransfer':
        var item = {name: 'componentTransfer'};
        for (var f = node.firstElementChild; f; f = f.nextElementSibling) {
          var match = /^fefunc([rgba])$/i.exec(f.localName);
          if (!match) return null;
          var channel = {type: f.getAttribute('type') || 'identity'};
          ['slope', 'intercept', 'amplitude', 'exponent', 'offset', 'tableValues'].forEach(function(k) {
            var v = f.getAttribute(k);
            if (v !== null) channel[k] = k === 'tableValues' ? numbers(v) : v;
          });
          item['func' + match[1].toUpperCase()] = channel;
        }
        return item;
      case 'feconvolvematrix':
        var dims = filterPair(pair(attr('order', '3'))), rows = [], weights = numbers(attr('kernelMatrix', ''));
        if (!(dims[0] > 0 && dims[1] > 0) || dims[0] * dims[1] !== weights.length ||
            !Number.isInteger(dims[0]) || !Number.isInteger(dims[1])) return null;
        for (var i = 0; i < weights.length; i += dims[0]) rows.push(weights.slice(i, i + dims[0]));
        return {name: 'convolveMatrix', kernelMatrix: rows, divisor: attr('divisor', 0), bias: attr('bias', 0),
                edgeMode: attr('edgeMode', 'duplicate'), targetX: attr('targetX', dims[0] / 2),
                targetY: attr('targetY', dims[1] / 2), preserveAlpha: attr('preserveAlpha', '') === 'true'};
      case 'feturbulence':
        return {name: 'turbulence', baseFrequency: pair(attr('baseFrequency', '0')),
                numOctaves: attr('numOctaves', 1), seed: attr('seed', 0),
                type: attr('type', 'turbulence'), stitchTiles: attr('stitchTiles', 'noStitch')};
      default:
        return null;
    }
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
    var defaults = defaultState();
    rec.stack.push({ layer: true, outer: copyState(rec.state), taints: !!payload.taints });
    rec.layerDepth++;
    ['composite', 'globalAlpha', 'filter', 'filterTaints', 'shadowOffsetX', 'shadowOffsetY', 'shadowBlur',
     'shadowColor'].forEach(function(k) { rec.state[k] = defaults[k]; });
    emit(rec, [OP.BEGIN_LAYER].concat(payload));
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
