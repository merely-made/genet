(function() {
  'use strict';
  var fetchRaw = globalThis.__fetchRaw;
  Reflect.deleteProperty(globalThis, '__fetchRaw');
  var delayLoad = globalThis.__imgDelayLoad;
  Reflect.deleteProperty(globalThis, '__imgDelayLoad');
  var queueTask = globalThis.__queueTask;
  var Img = globalThis.HTMLImageElement;
  var agent = globalThis.__agentTimers || {};
  var c2d = agent.canvas2d;
  if (typeof Img !== 'function' || globalThis.window !== globalThis || !c2d || typeof fetchRaw !== 'function') return;
  var apply = Reflect.apply, define = Object.defineProperty;
  var wmGet = WeakMap.prototype.get, wmSet = WeakMap.prototype.set;
  function get(map, key) { return apply(wmGet, map, [key]); }
  function set(map, key, value) { apply(wmSet, map, [key, value]); return value; }
  var mapGet = Map.prototype.get, mapSet = Map.prototype.set, charCodeAt = String.prototype.charCodeAt;
  var domError = c2d.domError, imageOp = c2d.imageOp, bridge = c2d.bridge;
  var NativePromise = Promise, U8 = Uint8Array, F64 = Float64Array, URLCtor = URL;
  var EventCtor = globalThis.Event, dispatch = EventTarget.prototype.dispatchEvent;
  var microtask = globalThis.queueMicrotask;
  var getAttr = Element.prototype.getAttribute, hasAttr = Element.prototype.hasAttribute;
  var lowerCase = String.prototype.toLowerCase;
  var DECODE = 3;
  var scratch = new F64(2), scratchBytes = new U8(scratch.buffer);

  var requests = new WeakMap();
  var available = new Map();
  function request(img) {
    var r = get(requests, img);
    if (!r) r = set(requests, img, { state: 'unavailable', url: '', id: -1, width: 0, height: 0,
      clean: true, token: 0, decodes: [] });
    return r;
  }

  function fire(img, type) { apply(dispatch, img, [new EventCtor(type)]); }
  function hold() {
    if (document.readyState === 'complete' || !delayLoad) return false;
    delayLoad(1);
    return true;
  }
  function release(held) { if (held) delayLoad(-1); }
  function isLazy(img) {
    var value = apply(getAttr, img, ['loading']);
    return value !== null && apply(lowerCase, value, []) === 'lazy';
  }
  function settleDecodes(r) {
    var pending = r.decodes;
    r.decodes = [];
    for (var i = 0; i < pending.length; i++) {
      if (r.state === 'complete') pending[i].resolve(undefined);
      else pending[i].reject(domError('EncodingError', 'The image could not be decoded.'));
    }
  }
  function corsMode(img) {
    var value = apply(getAttr, img, ['crossorigin']);
    if (value === null) return null;
    return String(value).toLowerCase() === 'use-credentials' ? 'include' : 'same-origin';
  }
  function finish(img, r, token, image, held) {
    if (image) {
      r.state = 'complete'; r.id = image.id; r.width = image.width; r.height = image.height;
      r.clean = image.clean;
    } else {
      r.state = 'broken'; r.id = -1; r.width = 0; r.height = 0;
    }
    queueTask(function() {
      try {
        if (r.token === token) {
          settleDecodes(r);
          fire(img, image ? 'load' : 'error');
        }
      } finally { release(held); }
    });
  }
  function decode(o, cors) {
    if (!o || (cors !== null && o.type === 'opaque')) return null;
    var body = o.body || '', bytes = new U8(body.length);
    for (var i = 0; i < body.length; i++) bytes[i] = apply(charCodeAt, body, [i]) & 0xff;
    var mime = '';
    for (var j = 0; j < o.headers.length; j++) {
      var pair = o.headers[j];
      if (apply(lowerCase, pair[0], []) === 'content-type') mime = pair[1];
    }
    var id = imageOp(DECODE, bytes, scratchBytes, mime);
    if (id === null) return null;
    return { id: +id, width: scratch[0], height: scratch[1], clean: o.type !== 'opaque' };
  }

  function update(img, href) {
    var r = request(img), token = ++r.token;
    var src = href === undefined ? apply(getAttr, img, ['src']) : href;
    if (src === null) {
      r.state = 'unavailable'; r.url = ''; r.id = -1; r.width = r.height = 0;
      settleDecodes(r);
      return;
    }
    var cors = corsMode(img), url = null;
    if (src !== '') {
      try { url = new URLCtor(String(src), document.baseURI).href; } catch (_) { url = null; }
    }
    r.url = url === null ? '' : url;
    var key = (cors || 'none') + ' ' + r.url;
    var known = url !== null ? apply(mapGet, available, [key]) : undefined;
    if (known) {
      r.state = 'complete'; r.id = known.id; r.width = known.width; r.height = known.height;
      r.clean = known.clean;
      queueTask(function() { if (r.token === token) { settleDecodes(r); fire(img, 'load'); } });
      return;
    }
    var held = !isLazy(img) && hold();
    if (url === null) {
      r.state = 'broken'; r.id = -1; r.width = r.height = 0;
      queueTask(function() {
        try {
          if (r.token === token) { settleDecodes(r); fire(img, 'error'); }
        } finally { release(held); }
      });
      return;
    }
    r.state = 'partial';
    microtask(function() {
      if (r.token !== token) { release(held); return; }
      var init = { mode: cors === null ? 'no-cors' : 'cors', credentials: cors || 'include' };
      var policy = apply(getAttr, img, ['referrerpolicy']);
      if (policy) init.referrerPolicy = String(policy).toLowerCase();
      fetchRaw(url, init, function(o) {
        queueTask(function() {
          var image = decode(o, cors);
          if (image) apply(mapSet, available, [key, image]);
          if (r.token !== token) { release(held); return; }
          finish(img, r, token, image, held);
        });
      });
    });
  }
  var documents = new Map(), Parser = globalThis.DOMParser, Decoder = globalThis.TextDecoder;
  var parseDocument = Parser && Parser.prototype.parseFromString, decodeText = Decoder.prototype.decode;
  function filterDocument(url) {
    var cached = apply(mapGet, documents, [url]);
    if (cached) return cached.document;
    var entry = { document: null }, held = hold();
    apply(mapSet, documents, [url, entry]);
    fetchRaw(url, { mode: 'cors', credentials: 'same-origin' }, function(o) {
      queueTask(function() { complete(o); });
    });
    return null;
    function complete(o) {
      try {
        if (!o || o.networkError || o.status < 200 || o.status >= 300 ||
            (o.type !== 'basic' && o.type !== 'cors' && o.type !== 'default')) return;
        var mime = '';
        for (var i = 0; i < o.headers.length; i++) {
          if (apply(lowerCase, o.headers[i][0], []) === 'content-type') mime = o.headers[i][1];
        }
        if (mime.split(';')[0].trim().toLowerCase() !== 'image/svg+xml') return;
        var bytes = new U8(o.body.length);
        for (var j = 0; j < bytes.length; j++) bytes[j] = apply(charCodeAt, o.body, [j]) & 255;
        var text = apply(decodeText, new Decoder('utf-8', { fatal: true }), [bytes]);
        var doc = apply(parseDocument, new Parser(), [text, 'image/svg+xml']);
        var root = doc.documentElement;
        if (!root || root.namespaceURI !== 'http://www.w3.org/2000/svg' || root.localName !== 'svg') return;
        entry.document = { doc: doc, base: o.url || url };
      } catch (_) {
      } finally { release(held); }
    }
  }
  c2d.installFilterImage(function(node, href) {
    var r = request(node), cors = corsMode(node), base = document.baseURI;
    if (r.svgHref !== href || r.svgCors !== cors || r.svgBase !== base) {
      r.svgHref = href; r.svgCors = cors; r.svgBase = base;
      update(node, href);
    }
    return r.state === 'complete' ? { id: r.id, clean: r.clean } : null;
  }, filterDocument);
  delete c2d.installFilterImage;
  var WATCHED = { src: 1, srcset: 1, crossorigin: 1, referrerpolicy: 1, sizes: 1 };
  function attributeChanged(element, name) {
    if (WATCHED[name] === 1 && element instanceof Img) update(element);
  }
  if (bridge) bridge.imageAttributeChanged = attributeChanged;
  var elementById = globalThis.__frameElementById;
  define(globalThis, '__imgBirths', { configurable: true, value: function(ids) {
    if (!ids || typeof elementById !== 'function') return;
    var list = ids.split(',');
    for (var i = 0; i < list.length; i++) {
      var img = elementById(list[i]);
      if (img instanceof Img && !get(requests, img) && apply(hasAttr, img, ['src'])) update(img);
    }
  } });

  function state(img) {
    if (!(img instanceof Img)) throw new TypeError('Illegal invocation');
    return get(requests, img) || null;
  }
  function getter(name, f) {
    define(Img.prototype, name, { configurable: true, enumerable: true, get: function() { return f(this, state(this)); } });
  }
  getter('complete', function(img, r) {
    if (!apply(hasAttr, img, ['src']) && !apply(hasAttr, img, ['srcset'])) return true;
    if (apply(getAttr, img, ['src']) === '') return true;
    return !!r && (r.state === 'complete' || r.state === 'broken');
  });
  getter('naturalWidth', function(img, r) { return r && r.state === 'complete' ? r.width : 0; });
  getter('naturalHeight', function(img, r) { return r && r.state === 'complete' ? r.height : 0; });
  getter('currentSrc', function(img, r) { return r ? r.url : ''; });
  var setAttr = Element.prototype.setAttribute;
  ['width', 'height'].forEach(function(name) {
    define(Img.prototype, name, { configurable: true, enumerable: true,
      get: function() {
        var r = state(this), value = apply(getAttr, this, [name]);
        if (value !== null) {
          var n = /^[\t\n\f\r ]*\+?(\d+)/.exec(value);
          return n && +n[1] <= 2147483647 ? +n[1] : 0;
        }
        return r && r.state === 'complete' ? (name === 'width' ? r.width : r.height) : 0;
      },
      set: function(v) {
        state(this);
        var n = Number(v) >>> 0;
        apply(setAttr, this, [name, String(n > 2147483647 ? 0 : n)]);
      } });
  });
  define(Img.prototype, 'decode', { configurable: true, writable: true, value: function decode() {
    var img = this;
    return new NativePromise(function(resolve, reject) {
      var r = state(img);
      if (r && r.state === 'complete') { resolve(undefined); return; }
      if (!r || r.state !== 'partial') { reject(domError('EncodingError', 'The image could not be decoded.')); return; }
      r.decodes.push({ resolve: resolve, reject: reject });
    });
  } });

  c2d.sourceHooks.push(function(image) {
    if (!(image instanceof Img)) return undefined;
    var r = get(requests, image);
    if (r && r.state === 'broken') throw domError('InvalidStateError', 'The image is broken.');
    if (!r || r.state !== 'complete' || r.id < 0) return null;
    return { id: r.id, width: r.width, height: r.height, temp: false, clean: r.clean };
  });
})();
