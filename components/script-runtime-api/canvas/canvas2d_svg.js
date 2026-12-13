// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  // SVG filter references. The command buffer carries an acyclic graph of
  // numeric handles, never nodes, names, URLs or mutable style objects.
  var loadFilterImage = null;
  var svgComputed = isWindow && globalThis.getComputedStyle;
  var svgURL = isWindow && globalThis.URL;
  var svgNamespace = 'http://www.w3.org/2000/svg';

  function badGraph() { throw new TypeError('Invalid SVG filter graph'); }
  function svgAttr(node, name, fallback) {
    var value = node.getAttribute(name);
    return value === null ? fallback : value.trim();
  }
  function svgStyle(node, key) {
    var value = svgComputed && svgComputed(node).getPropertyValue(key);
    return value || (node.style && node.style.getPropertyValue(key)) || svgAttr(node, key, '');
  }
  function svgLinear(node) {
    for (var el = node; el && el.namespaceURI === svgNamespace; el = el.parentElement) {
      var value = svgStyle(el, 'color-interpolation-filters').toLowerCase();
      if (value === 'srgb') return 0;
      if (value === 'linearrgb' || value === 'initial' || value === 'auto') return 1;
    }
    return 1;
  }

  // Taint even a graph rejected before this paint would execute. Never
  // query link color or visited state; use the DOM's explicit color, with
  // a neutral fallback if the color would depend on browsing history.
  function svgPaint(node, lighting, security) {
    var key = lighting ? 'lighting-color' : 'flood-color';
    var raw = svgAttr(node, key, '') + ' ' + svgAttr(node, 'style', '');
    if (/\bcurrentcolor\b/i.test(raw)) security.taints = true;
    var text = svgStyle(node, key) || (lighting ? 'white' : 'black');
    if (/\bcurrentcolor\b/i.test(text)) {
      security.taints = true;
      var color = 'black';
      for (var el = node; el && el.namespaceURI === svgNamespace; el = el.parentElement) {
        var local = (el.style && el.style.getPropertyValue('color')) || svgAttr(el, 'color', '');
        if (local && !/\bcurrentcolor\b/i.test(local)) { color = local; break; }
      }
      text = text.replace(/\bcurrentcolor\b/gi, color);
    }
    var parsed = parseColor(text);
    if (!parsed) return null;
    if (!lighting) {
      var opacity = svgStyle(node, 'flood-opacity') || '1';
      var fraction = opacity.endsWith('%') ? svgNumber(opacity.slice(0, -1)) / 100 : svgNumber(opacity);
      parsed.rgba[3] *= Math.max(0, Math.min(1, fraction));
    }
    return parsed.rgba;
  }
  function svgNumber(s) {
    if (typeof s !== 'number' && !/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$/i.test(s)) badGraph();
    return filterNumber(s);
  }
  function svgNumbers(text) {
    if (!text) return [];
    return text.split(/\s*,\s*|\s+/).map(svgNumber);
  }
  function svgPair(text) {
    var pair = svgNumbers(text);
    if (pair.length === 1) pair.push(pair[0]);
    if (pair.length !== 2 || pair[0] < 0 || pair[1] < 0) badGraph();
    return pair;
  }
  function svgChoice(value, names) {
    var index = names.indexOf(value);
    return index < 0 ? badGraph() : index;
  }
  function svgRect(node) {
    var rect = [];
    ['x', 'y', 'width', 'height'].forEach(function(key, i) {
      var text = svgAttr(node, key, null);
      if (text === null) { rect.push(0, 0); return; }
      var match = /^(.+?)(%|px|in|cm|mm|pt|pc|q)?$/i.exec(text);
      if (!match) badGraph();
      var value = svgNumber(match[1]), unit = (match[2] || '').toLowerCase();
      if (i > 1 && value < 0) badGraph();
      if (unit === '%') rect.push(2, value / 100);
      else if (unit) rect.push(3, filterNumber(value * PX[unit]));
      else rect.push(1, value);
    });
    return rect;
  }
  function svgFilterElement(url) {
    if (!isWindow || url.indexOf('#') === -1) badGraph();
    var hash = url.indexOf('#');
    if (hash && new svgURL(url, document.baseURI).href.split('#')[0] !== document.URL.split('#')[0])
      badGraph();
    var id = decodeURIComponent(url.slice(hash + 1));
    var element = id && document.getElementById(id);
    if (!element || element.namespaceURI !== svgNamespace || element.localName.toLowerCase() !== 'filter')
      badGraph();
    return element;
  }
  function svgGraph(url, security) {
    var filter = svgFilterElement(url), entries = [];
    for (var node = filter.firstElementChild; node; node = node.nextElementSibling) {
      var tag = node.localName.toLowerCase();
      if (node.namespaceURI !== svgNamespace || tag.slice(0, 2) !== 'fe') continue;
      var entry = { node: node, tag: tag, paint: null, image: null };
      // Check all origin-sensitive nodes before validating edges. This
      // includes unreachable branches and malformed intermediate steps.
      try {
        if (tag === 'feflood' || tag === 'fedropshadow')
          entry.paint = svgPaint(node, false, security);
        if (tag === 'fediffuselighting' || tag === 'fespecularlighting')
          entry.paint = svgPaint(node, true, security);
        if (tag === 'feimage') entry.image = svgImage(node, security);
      } catch (_) { entry.invalid = true; }
      entries.push(entry);
    }
    if (!entries.length) badGraph();
    var units = ['userSpaceOnUse', 'objectBoundingBox'];
    var result = [11, entries.length,
      svgChoice(svgAttr(filter, 'filterUnits', units[1]), units),
      svgChoice(svgAttr(filter, 'primitiveUnits', units[0]), units)].concat(svgRect(filter));
    var names = create(null), previous = 0;
    names.SourceGraphic = 0;
    names.SourceAlpha = 1;
    function input(el, key) {
      var name = svgAttr(el, key, '');
      if (!name) return previous;
      if (names[name] === undefined) badGraph();
      return names[name];
    }
    for (var i = 0; i < entries.length; i++) {
      var step = entries[i], child = step.node;
      if (step.invalid) badGraph();
      var primitive = svgPrimitive(step, input);
      var a = input(child, 'in'), b = input(child, 'in2');
      result.push(a, b, svgLinear(child));
      var body = svgRect(child).concat(primitive);
      for (var j = 0; j < body.length; j++) result.push(body[j]);
      previous = i + 2;
      var name = svgAttr(child, 'result', '');
      if (name && name !== 'SourceGraphic' && name !== 'SourceAlpha') names[name] = previous;
    }
    return result;
  }

  function svgImage(node, security) {
    var href = svgAttr(node, 'href', '') || node.getAttributeNS('http://www.w3.org/1999/xlink', 'href');
    // Element references need SVG subtree rasterization, not a fetch of
    // the enclosing document. Never substitute a page-visible fetch.
    if (!href || href.charAt(0) === '#' || !loadFilterImage) badGraph();
    var image = loadFilterImage(node, href);
    if (!image) return [20, 0, 0, 0, 0];
    if (!image.clean) security.taints = true;
    var aspect = svgAttr(node, 'preserveAspectRatio', 'xMidYMid meet').split(/\s+/);
    var aligns = ['none', 'xMinYMin', 'xMidYMin', 'xMaxYMin', 'xMinYMid', 'xMidYMid',
                  'xMaxYMid', 'xMinYMax', 'xMidYMax', 'xMaxYMax'];
    if (aspect.length > 2) badGraph();
    return [21, image.id, svgChoice(aspect[0], aligns), svgChoice(aspect[1] || 'meet', ['meet', 'slice'])];
  }

  function svgLighting(node, specular, color) {
    var light = node.firstElementChild;
    if (!color || !light) badGraph();
    function field(n, key, fallback) { return svgNumber(svgAttr(n, key, fallback)); }
    var constant = field(node, specular ? 'specularConstant' : 'diffuseConstant', 1);
    var exponent = specular ? field(node, 'specularExponent', 1) : 1;
    if (constant < 0 || exponent < 1 || exponent > 128) badGraph();
    var result = [19, specular ? 1 : 0, field(node, 'surfaceScale', 1), constant, exponent,
                  color[0], color[1], color[2]];
    var type = svgChoice(light.localName.toLowerCase(), ['fedistantlight', 'fepointlight', 'fespotlight']);
    result.push(type);
    if (type === 0) result.push(field(light, 'azimuth', 0), field(light, 'elevation', 0));
    else {
      result.push(field(light, 'x', 0), field(light, 'y', 0), field(light, 'z', 0));
      if (type === 2) result.push(field(light, 'pointsAtX', 0), field(light, 'pointsAtY', 0),
        field(light, 'pointsAtZ', 0), field(light, 'specularExponent', 1), field(light, 'limitingConeAngle', 180));
    }
    return result;
  }

  function svgPrimitive(entry, input) {
    var node = entry.node;
    function attr(key, fallback) { return svgAttr(node, key, fallback); }
    function number(key, fallback) { return svgNumber(attr(key, fallback)); }
    function choice(key, names) { return svgChoice(attr(key, names[0]), names); }
    switch (entry.tag) {
      case 'feimage':
        return entry.image;
      case 'feoffset':
        return [12, number('dx', 0), number('dy', 0)];
      case 'fecomposite':
        return [13, choice('operator', ['over', 'in', 'out', 'atop', 'xor', 'arithmetic', 'lighter']),
                number('k1', 0), number('k2', 0), number('k3', 0), number('k4', 0)];
      case 'feblend':
        return [14, choice('mode', ['normal', 'multiply', 'screen', 'darken', 'lighten', 'overlay',
          'color-dodge', 'color-burn', 'hard-light', 'soft-light', 'difference', 'exclusion',
          'hue', 'saturation', 'color', 'luminosity'])];
      case 'femerge':
        var merge = [15, 0];
        for (var m = node.firstElementChild; m; m = m.nextElementSibling) {
          if (m.localName.toLowerCase() === 'femergenode') merge.push(input(m, 'in'));
        }
        merge[1] = merge.length - 2;
        return merge;
      case 'femorphology':
        return [16, choice('operator', ['erode', 'dilate'])].concat(svgPair(attr('radius', '0')));
      case 'fedisplacementmap':
        var channels = ['R', 'G', 'B', 'A'];
        return [17, number('scale', 0), svgChoice(attr('xChannelSelector', 'A'), channels),
                svgChoice(attr('yChannelSelector', 'A'), channels)];
      case 'fetile':
        return [18];
      case 'fediffuselighting':
      case 'fespecularlighting':
        return svgLighting(node, entry.tag === 'fespecularlighting', entry.paint);
      case 'fegaussianblur':
        return [1].concat(svgPair(attr('stdDeviation', '0')));
      case 'feflood':
        if (!entry.paint) badGraph();
        return [20].concat(entry.paint);
      case 'fedropshadow':
        if (!entry.paint) badGraph();
        return [2, number('dx', 2), number('dy', 2)].concat(svgPair(attr('stdDeviation', '2')), entry.paint);
      case 'fecolormatrix':
        var type = attr('type', 'matrix');
        var values = attr('values', type === 'saturate' ? '1' : '0');
        if (type === 'matrix' && !node.hasAttribute('values')) return [5, 1];
        return filterPrimitive({name: 'colorMatrix', type: type,
          values: type === 'matrix' ? svgNumbers(values) : svgNumber(values)});
      case 'fecomponenttransfer':
        var item = {name: 'componentTransfer'};
        for (var f = node.firstElementChild; f; f = f.nextElementSibling) {
          var match = /^fefunc([rgba])$/i.exec(f.localName);
          if (!match) continue;
          var channel = {type: svgAttr(f, 'type', 'identity')};
          ['slope', 'intercept', 'amplitude', 'exponent', 'offset', 'tableValues'].forEach(function(k) {
            var v = svgAttr(f, k, null);
            if (v !== null) channel[k] = k === 'tableValues' ? svgNumbers(v) : svgNumber(v);
          });
          item['func' + match[1].toUpperCase()] = channel;
        }
        return filterPrimitive(item);
      case 'feconvolvematrix':
        var dims = svgPair(attr('order', '3')), rows = [], weights = svgNumbers(attr('kernelMatrix', ''));
        if (!dims[0] || !dims[1] || dims[0] * dims[1] !== weights.length ||
            !Number.isInteger(dims[0]) || !Number.isInteger(dims[1])) badGraph();
        for (var i = 0; i < weights.length; i += dims[0]) rows.push(weights.slice(i, i + dims[0]));
        var divisor = number('divisor', 0);
        if (divisor === 0 && node.hasAttribute('divisor')) badGraph();
        return filterPrimitive({name: 'convolveMatrix', kernelMatrix: rows, divisor: divisor, bias: number('bias', 0),
          edgeMode: attr('edgeMode', 'duplicate'), targetX: number('targetX', dims[0] / 2),
          targetY: number('targetY', dims[1] / 2), preserveAlpha: attr('preserveAlpha', 'false') === 'true'});
      case 'feturbulence':
        return filterPrimitive({name: 'turbulence', baseFrequency: svgPair(attr('baseFrequency', '0')),
          numOctaves: number('numOctaves', 1), seed: number('seed', 0),
          type: attr('type', 'turbulence'), stitchTiles: attr('stitchTiles', 'noStitch')});
      default:
        badGraph();
    }
  }
