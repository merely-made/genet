// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  // Cache documents, never resolved nodes. A redirect changes the base of
  // relative image URLs inside an external filter.
  var loadFilterDocument = null;
  var Serializer = isWindow && globalThis.XMLSerializer;
  var serializeFragment = Serializer && Serializer.prototype.serializeToString;
  var Encoder = globalThis.TextEncoder, encodeFragment = Encoder && Encoder.prototype.encode;

  function svgResource(url, doc, base, required) {
    if (!isWindow) badGraph();
    var hash = url.indexOf('#');
    if (hash < 0) badGraph();
    var id = decodeURIComponent(url.slice(hash + 1));
    if (hash) {
      var src = new svgURL(url, base).href.split('#')[0];
      var here = doc === document ? document.URL : base;
      if (src !== here.split('#')[0]) {
        var resource = loadFilterDocument && loadFilterDocument(src);
        if (!resource) {
          if (required) badGraph();
          return null;
        }
        doc = resource.doc;
        base = resource.base;
      }
    }
    var target = id && doc.getElementById(id);
    if (!target || target.namespaceURI !== svgNamespace) target = null;
    return { doc: doc, base: base, target: target };
  }

  // Referenced SVG elements instantiate like <use>, not standalone images.
  // The inert decoder disables nested image I/O. Keep defs and style rules
  // in scope without altering the live tree or painting its other children.
  function svgFragment(target, filter, security) {
    if (!serializeFragment || !encodeFragment || target === filter || target.contains(filter)) return null;
    var name = target.localName.toLowerCase();
    if (!/^(svg|symbol|g|use|a|switch|path|rect|circle|ellipse|line|polyline|polygon|text|image)$/.test(name)) return null;
    var root = target;
    while (root.parentElement && root.parentElement.namespaceURI === svgNamespace) root = root.parentElement;
    if (root.localName.toLowerCase() !== 'svg') return null;
    var source = apply(serializeFragment, new Serializer(), [root]);
    var id = target.getAttribute('id').replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;');
    // Render the filter region rather than clipping the referenced geometry
    // to the destination. A later offset can bring those pixels into view.
    var w = +security.canvas.width, h = +security.canvas.height;
    var object = svgAttr(filter, 'primitiveUnits', '') === 'objectBoundingBox';
    var region = svgRect(filter), relative = svgAttr(filter, 'filterUnits', 'objectBoundingBox') === 'objectBoundingBox';
    function length(i, fallback) {
      var unit = region[2*i], v = region[2*i+1];
      if (!unit) return fallback;
      return unit === 2 || unit === 1 && relative ? v * (i % 2 ? h : w) : v;
    }
    var x = length(0, -0.1*w), y = length(1, -0.1*h);
    var width = Math.ceil(x + length(2, 1.2*w)) - Math.floor(x);
    var height = Math.ceil(y + length(3, 1.2*h)) - Math.floor(y);
    if (!(width > 0 && height > 0)) return null;
    x = Math.floor(x); y = Math.floor(y);
    var scale = object ? ' transform="scale(' + w + ' ' + h + ')"' : '';
    var xml = '<svg xmlns="' + svgNamespace + '" xmlns:xlink="http://www.w3.org/1999/xlink" width="' +
        width + '" height="' + height + '" viewBox="' + [x,y,width,height].join(' ') +
        '"><defs>' + source + '</defs><use xlink:href="#' + id + '"' + scale + '/></svg>';
    var bytes = apply(encodeFragment, new Encoder(), [xml]);
    var handle = native.Image(3, bytes, scratchBytes, 'image/svg+xml');
    if (handle === null) return null;
    security.temp.push(+handle);
    if (/\bcurrentcolor\b|:visited\b/i.test(source)) security.taints = true;
    return [22, +handle, x, y];
  }
