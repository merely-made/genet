// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

// ImageBitmap, createImageBitmap, OffscreenCanvas and the canvas encoders
// (toDataURL, toBlob, convertToBlob), over canvas2d.js and the image
// registry. Runs after canvas2d.js in window and worker realms.
(function() {
  'use strict';
  var O = Object, create = O.create, define = O.defineProperty, apply = Reflect.apply;
  var agent = globalThis.__agentTimers || {};
  var c2d = agent.canvas2d;
  delete agent.canvas2d;
  var webgl = agent.webglOffscreen;
  delete agent.webglOffscreen;
  var FormOps = globalThis.__formsPrivate;
  var NativePromise = Promise, U8 = Uint8Array, F64 = Float64Array, U8C = Uint8ClampedArray;
  var fromCharCode = String.fromCharCode, btoa = globalThis.btoa;
  var EventTargetCtor = globalThis.EventTarget;
  var setTimer = globalThis.setTimeout;
  var floor = Math.floor, ceil = Math.ceil, abs = Math.abs, min = Math.min;
  var wmGet = WeakMap.prototype.get, wmSet = WeakMap.prototype.set;
  function get(map, key) { return apply(wmGet, map, [key]); }
  function set(map, key, value) { apply(wmSet, map, [key, value]); return value; }
  var domError = c2d.domError, method = c2d.method, attribute = c2d.attribute;
  var enumValue = c2d.enumValue, Q = c2d.Q, imageOp = c2d.imageOp;
  var IMG = { FROM_DATA: 0, CROP: 1, ENCODE: 2, DECODE: 3, PLACEHOLDER: 10 };
  var scratch = new F64(3), scratchBytes = new U8(scratch.buffer);
  function illegal() { throw new TypeError('Illegal constructor'); }
  function needs(args, count, name) {
    if (args.length < count)
      throw new TypeError(name + ': ' + count + ' arguments required, but only ' + args.length + ' present.');
  }
  function enforceRange(v, max, what) {
    var n = +v;
    if (!Number.isFinite(n)) throw new TypeError(what + ' is not a finite number');
    n = Math.trunc(n);
    if (n < 0 || n > max) throw new TypeError(what + ' is out of range');
    return n;
  }
  var MAX_LONG_LONG = Number.MAX_SAFE_INTEGER, MAX_LONG = 4294967295;

  // ----- ImageBitmap -------------------------------------------------------
  // Bitmaps share registry images by id; the last close releases one.
  var bitmaps = new WeakMap(), refs = create(null);
  function retain(id) { refs[id] = (refs[id] || 0) + 1; }
  function release(id) {
    if (id < 0 || --refs[id] > 0) return;
    delete refs[id];
    c2d.releaseImage(id);
  }
  var finalizer = typeof FinalizationRegistry === 'function'
    ? new FinalizationRegistry(function(id) { release(id); }) : null;
  function makeBitmap(id, width, height, clean, premultiplied) {
    var object = create(ImageBitmap.prototype),
      slot = { id: id, width: width, height: height, closed: false, clean: clean !== false,
        premultiplied: premultiplied !== false };
    set(bitmaps, object, slot);
    if (id >= 0) {
      retain(id);
      if (finalizer) finalizer.register(object, id, slot);
    }
    return object;
  }
  function bitmapSlot(self) {
    var slot = get(bitmaps, self);
    if (!slot) throw new TypeError('Illegal invocation');
    return slot;
  }
  function ImageBitmap() { illegal(); }
  attribute(ImageBitmap.prototype, 'width', function() { var s = bitmapSlot(this); return s.closed ? 0 : s.width; });
  attribute(ImageBitmap.prototype, 'height', function() { var s = bitmapSlot(this); return s.closed ? 0 : s.height; });
  method(ImageBitmap.prototype, 'close', function close() {
    var slot = bitmapSlot(this);
    if (slot.closed) return;
    slot.closed = true;
    if (finalizer && slot.id >= 0) finalizer.unregister(slot);
    if (slot.id >= 0) release(slot.id);
  });
  c2d.exposeInterface('ImageBitmap', ImageBitmap);
  c2d.sourceHooks.push(function(image) {
    var slot = get(bitmaps, image);
    if (!slot) return undefined;
    if (slot.closed) throw domError('InvalidStateError', 'The ImageBitmap has been closed.');
    return slot.id < 0 ? null : { id: slot.id, width: slot.width, height: slot.height, temp: false, clean: slot.clean };
  });

  // ----- OffscreenCanvas ---------------------------------------------------
  var canvases = new WeakMap();
  var CONTEXT_IDS = ['2d', 'bitmaprenderer', 'webgl', 'webgl2', 'webgpu'];
  function canvasSlot(self) {
    var slot = get(canvases, self);
    if (!slot) throw new TypeError('Illegal invocation');
    return slot;
  }
  function liveSlot(self) {
    var slot = canvasSlot(self);
    if (slot.detached) throw domError('InvalidStateError', 'The OffscreenCanvas has been detached.');
    return slot;
  }
  function OffscreenCanvas(width, height) {
    if (!new.target) throw new TypeError("Failed to construct 'OffscreenCanvas': Please use the 'new' operator.");
    needs(arguments, 2, 'OffscreenCanvas');
    var w = enforceRange(width, MAX_LONG_LONG, 'width'), h = enforceRange(height, MAX_LONG_LONG, 'height');
    var self = Reflect.construct(EventTargetCtor, [], new.target);
    set(canvases, self, { width: w, height: h, mode: 'none', context: null, detached: false, placeholder: 0, handlers: create(null) });
    return self;
  }
  OffscreenCanvas.prototype = create(EventTargetCtor.prototype, {
    constructor: { configurable: true, writable: true, value: OffscreenCanvas }
  });
  O.setPrototypeOf(OffscreenCanvas, EventTargetCtor);
  function contextRecord(slot) { return slot.mode === '2d' ? get(c2d.records, slot.context) : null; }
  function isWebGL(slot) { return slot.mode === 'webgl' || slot.mode === 'webgl2'; }
  function webglImage(slot, replace) {
    if (!slot.width || !slot.height) return null;
    var pixels = webgl.snapshot(slot.context, replace);
    if (!pixels) return null;
    var id = imageOp(IMG.FROM_DATA, pixels.bytes, pixels.width, pixels.height, pixels.premultiplied ? 1 : 0);
    return id === null ? null : { id: +id, width: pixels.width, height: pixels.height, temp: true, clean: true };
  }
  ['width', 'height'].forEach(function(name) {
    attribute(OffscreenCanvas.prototype, name, function() { return canvasSlot(this)[name]; }, function(v) {
      var slot = liveSlot(this);
      slot[name] = enforceRange(v, MAX_LONG_LONG, name);
      var rec = contextRecord(slot);
      if (rec) c2d.resize(rec, slot.width, slot.height);
      else if (isWebGL(slot)) webgl.resize(slot.context, slot.width, slot.height);
    });
  });
  method(OffscreenCanvas.prototype, 'getContext', function getContext(contextId) {
    var slot = canvasSlot(this);
    needs(arguments, 1, 'getContext');
    var kind = enumValue(contextId, CONTEXT_IDS, 'OffscreenRenderingContextId');
    if (slot.detached) throw domError('InvalidStateError', 'The OffscreenCanvas has been detached.');
    if (slot.mode !== 'none') return slot.mode === kind ? slot.context : null;
    var context;
    if (kind === '2d') {
      var attributes = c2d.attributes(arguments[1]);
      context = c2d.makeContext(c2d.OffscreenContext, this, null, [slot.width, slot.height], attributes, slot.placeholder);
    } else if (kind === 'webgl' || kind === 'webgl2') {
      context = webgl.make(this, slot.width, slot.height, kind === 'webgl2' ? 2 : 1, arguments[1], slot.placeholder);
    } else return null;
    if (!context) return null;
    slot.mode = kind;
    slot.context = context;
    return context;
  });
  method(OffscreenCanvas.prototype, 'transferToImageBitmap', function transferToImageBitmap() {
    var slot = liveSlot(this);
    if (slot.mode === 'none') throw domError('InvalidStateError', 'The OffscreenCanvas has no rendering context.');
    if (isWebGL(slot)) {
      var image = webglImage(slot, true);
      return image ? makeBitmap(image.id, image.width, image.height, true) : makeBitmap(-1, slot.width, slot.height);
    }
    var rec = contextRecord(slot);
    if (!rec || !slot.width || !slot.height) return makeBitmap(-1, slot.width, slot.height);
    if (rec.layerDepth) throw domError('InvalidStateError', 'Canvas has open layers.');
    var id = c2d.query(rec, Q.SNAPSHOT);
    c2d.query(rec, Q.CLEAR);
    return id === null ? makeBitmap(-1, slot.width, slot.height) : makeBitmap(+id, slot.width, slot.height, !rec.tainted);
  });
  method(OffscreenCanvas.prototype, 'convertToBlob', function convertToBlob() {
    var self = this, options = arguments[0];
    return new NativePromise(function(resolve, reject) {
      var slot = liveSlot(self);
      var type = options && options.type !== undefined ? String(options.type) : 'image/png';
      var quality = options && options.quality !== undefined ? +options.quality : NaN;
      if (!slot.width || !slot.height) throw domError('IndexSizeError', 'The canvas has no pixels.');
      var rec = contextRecord(slot);
      if (rec && rec.layerDepth) throw domError('InvalidStateError', 'Canvas has open layers.');
      if (rec && rec.tainted) throw domError('SecurityError', 'The canvas has been tainted by cross-origin data.');
      var snapshot = isWebGL(slot) ? webglImage(slot, false) : null;
      var image = snapshot ? snapshot.id : canvasImage(rec, slot.width, slot.height);
      var blob = encodeBlob(image, type, quality);
      if (!blob) throw domError('EncodingError', 'The image could not be encoded.');
      setTimer(function() { resolve(blob); }, 0);
    });
  });
  ['contextlost', 'contextrestored'].forEach(function(type) {
    attribute(OffscreenCanvas.prototype, 'on' + type, function() {
      var h = canvasSlot(this).handlers[type];
      return h ? h.callback : null;
    }, function(value) {
      var slot = canvasSlot(this), old = slot.handlers[type];
      if (old) this.removeEventListener(type, old.listener);
      if (typeof value !== 'function' && (typeof value !== 'object' || value === null)) {
        slot.handlers[type] = null;
        return;
      }
      var listener = function(event) {
        return typeof value === 'function' ? apply(value, this, [event]) : undefined;
      };
      slot.handlers[type] = { callback: value, listener: listener };
      this.addEventListener(type, listener);
    });
  });
  c2d.exposeInterface('OffscreenCanvas', OffscreenCanvas);
  c2d.sourceHooks.push(function(image) {
    var slot = get(canvases, image);
    if (!slot) return undefined;
    if (slot.detached) throw domError('InvalidStateError', 'The OffscreenCanvas has been detached.');
    if (isWebGL(slot)) return webglImage(slot, false);
    return c2d.snapshot(contextRecord(slot), slot.width, slot.height);
  });

  // ----- Encoding ----------------------------------------------------------
  // A canvas bitmap as a temporary registry image: a snapshot, or a blank
  // one for a canvas without a context. Callers release it.
  function canvasImage(rec, width, height) {
    if (rec) {
      if (rec.layerDepth) throw domError('InvalidStateError', 'Canvas has open layers.');
      var id = c2d.query(rec, Q.SNAPSHOT);
      if (id !== null) return +id;
    }
    var blank = imageOp(IMG.FROM_DATA, new U8C(width * height * 4), width, height);
    return blank === null ? -1 : +blank;
  }
  // [mime, bytes] for a registry image, or null.
  function encode(id, type, quality) {
    if (id < 0) return null;
    var packed = imageOp(IMG.ENCODE, id, type, quality);
    c2d.releaseImage(id);
    if (packed === null) return null;
    var split = packed.indexOf('\0'), bytes = new U8(packed.length - split - 1);
    for (var i = 0; i < bytes.length; i++) bytes[i] = packed.charCodeAt(split + 1 + i);
    return [packed.slice(0, split), bytes];
  }
  function encodeBlob(id, type, quality) {
    var out = encode(id, type, quality);
    return out && FormOps ? FormOps.makeBlob(out[1], out[0]) : null;
  }
  function base64(bytes) {
    var parts = [];
    for (var i = 0; i < bytes.length; i += 8192)
      parts.push(apply(fromCharCode, null, Array.prototype.slice.call(bytes, i, i + 8192)));
    return btoa(parts.join(''));
  }
  var HTMLCanvas = globalThis.window === globalThis ? globalThis.HTMLCanvasElement : undefined;
  if (typeof HTMLCanvas === 'function') {
    var elementRecord = function(canvas) {
      var context = c2d.elementContext(canvas);
      return context ? get(c2d.records, context) : null;
    };
    method(HTMLCanvas.prototype, 'toDataURL', function toDataURL() {
      if (!(this instanceof HTMLCanvas)) throw new TypeError('Illegal invocation');
      var w = this.width, h = this.height, rec = elementRecord(this);
      if (rec && rec.layerDepth) throw domError('InvalidStateError', 'Canvas has open layers.');
      if (rec && rec.tainted) throw domError('SecurityError', 'The canvas has been tainted by cross-origin data.');
      if (!w || !h) return 'data:,';
      var type = arguments.length ? String(arguments[0]) : 'image/png';
      var out = encode(canvasImage(rec, w, h), type, +arguments[1]);
      return out ? 'data:' + out[0] + ';base64,' + base64(out[1]) : 'data:,';
    });
    method(HTMLCanvas.prototype, 'toBlob', function toBlob(callback) {
      if (!(this instanceof HTMLCanvas)) throw new TypeError('Illegal invocation');
      needs(arguments, 1, 'toBlob');
      if (typeof callback !== 'function') throw new TypeError("parameter 1 is not of type 'BlobCallback'.");
      var rec = elementRecord(this);
      if (rec && rec.layerDepth) throw domError('InvalidStateError', 'Canvas has open layers.');
      if (rec && rec.tainted) throw domError('SecurityError', 'The canvas has been tainted by cross-origin data.');
      var w = this.width, h = this.height, blob = null;
      if (w && h) {
        var type = arguments[1] === undefined ? 'image/png' : String(arguments[1]);
        blob = encodeBlob(canvasImage(rec, w, h), type, +arguments[2]);
      }
      setTimer(function() { callback(blob); }, 0);
    });

    // transferControlToOffscreen: the element becomes a placeholder that
    // shows the frames the returned OffscreenCanvas commits, in this agent
    // or in whichever worker it is transferred to.
    var placeholders = new WeakMap();
    var isPlaceholder = function(canvas) { return get(placeholders, canvas) !== undefined; };
    method(HTMLCanvas.prototype, 'transferControlToOffscreen', function transferControlToOffscreen() {
      if (!(this instanceof HTMLCanvas)) throw new TypeError('Illegal invocation');
      var id = isPlaceholder(this) ? null : c2d.placeholder(this.__ref);
      if (id === null) throw domError('InvalidStateError', 'The canvas already has a rendering context or was transferred.');
      set(placeholders, this, +id);
      var offscreen = new OffscreenCanvas(this.width, this.height);
      canvasSlot(offscreen).placeholder = +id;
      return offscreen;
    });
    // As an image source, a placeholder shows its latest committed frame.
    c2d.sourceHooks.unshift(function(image) {
      if (!(image instanceof HTMLCanvas) || !isPlaceholder(image)) return undefined;
      var id = imageOp(IMG.PLACEHOLDER, get(placeholders, image), scratchBytes);
      if (id === null) {
        if (!image.width || !image.height) throw domError('InvalidStateError', 'The image source has no pixels.');
        return null;
      }
      return { id: +id, width: scratch[0], height: scratch[1], temp: true, clean: scratch[2] !== 0 };
    });
    var getContextMethod = HTMLCanvas.prototype.getContext;
    method(HTMLCanvas.prototype, 'getContext', function getContext(contextId) {
      if (this instanceof HTMLCanvas && isPlaceholder(this)) {
        if (!arguments.length) throw new TypeError('Canvas context identifier required');
        throw domError('InvalidStateError', 'The canvas has transferred control to an OffscreenCanvas.');
      }
      return apply(getContextMethod, this, arguments);
    });
    ['width', 'height'].forEach(function(name) {
      var d = O.getOwnPropertyDescriptor(HTMLCanvas.prototype, name);
      if (!d || !d.set) return;
      var setter = d.set, guarded = function(v) {
        if (this instanceof HTMLCanvas && isPlaceholder(this))
          throw domError('InvalidStateError', 'The canvas has transferred control to an OffscreenCanvas.');
        apply(setter, this, [v]);
      };
      define(guarded, 'name', { configurable: true, value: 'set ' + name });
      attribute(HTMLCanvas.prototype, name, d.get, guarded);
    });
  }

  // ----- createImageBitmap -------------------------------------------------
  var ORIENTATIONS = ['from-image', 'flipY', 'none'];
  var PREMULTIPLY = ['none', 'premultiply', 'default'];
  var CONVERSIONS = ['none', 'default'];
  var QUALITIES = ['pixelated', 'low', 'medium', 'high'];
  function bitmapOptions(o) {
    if (o === undefined || o === null) o = {};
    else if (typeof o !== 'object' && typeof o !== 'function') throw new TypeError('ImageBitmapOptions must be an object');
    var out = {
      orientation: o.imageOrientation === undefined ? 'from-image' : enumValue(o.imageOrientation, ORIENTATIONS, 'ImageOrientation'),
      premultiply: o.premultiplyAlpha === undefined ? 'default' : enumValue(o.premultiplyAlpha, PREMULTIPLY, 'PremultiplyAlpha'),
      conversion: o.colorSpaceConversion === undefined ? 'default' : enumValue(o.colorSpaceConversion, CONVERSIONS, 'ColorSpaceConversion'),
      width: o.resizeWidth === undefined ? undefined : enforceRange(o.resizeWidth, MAX_LONG, 'resizeWidth'),
      height: o.resizeHeight === undefined ? undefined : enforceRange(o.resizeHeight, MAX_LONG, 'resizeHeight'),
      quality: o.resizeQuality === undefined ? 'low' : enumValue(o.resizeQuality, QUALITIES, 'ResizeQuality')
    };
    if (out.width === 0 || out.height === 0) throw domError('InvalidStateError', 'The resize size is zero.');
    return out;
  }
  // A source for createImageBitmap: { id, width, height, temp } or a
  // promise of one (Blob), or null for a source with no pixels yet.
  function bitmapSource(image, options) {
    if (image !== null && typeof image === 'object') {
      var data = get(c2d.imageData, image);
      if (data) {
        if (!data.width || !data.height || data.data.length !== data.width * data.height * 4)
          throw domError('InvalidStateError', 'The ImageData has been detached.');
        // Resample the original representation before choosing the output's
        // alpha mode. An unscaled, premultiplied copy needs no straight data.
        var straight = options.premultiply === 'none' ||
          options.width !== undefined || options.height !== undefined;
        var id = imageOp(IMG.FROM_DATA, data.data, data.width, data.height, straight ? 2 : 0);
        return id === null ? null : { id: +id, width: data.width, height: data.height, temp: true };
      }
      if (FormOps && FormOps.isBlob(image)) {
        var blob = FormOps.blob(image), bytes = blob.bytes, mime = blob.type;
        return new NativePromise(function(resolve, reject) {
          setTimer(function() {
            var decoded = imageOp(IMG.DECODE, bytes, scratchBytes, mime);
            if (decoded === null) reject(domError('InvalidStateError', 'The image could not be decoded.'));
            else resolve({ id: +decoded, width: scratch[0], height: scratch[1], temp: true });
          }, 0);
        });
      }
    }
    var source = c2d.imageSource(image);
    if (source && (!source.width || !source.height))
      throw domError('InvalidStateError', 'The image source has no pixels.');
    return source;
  }
  function cropped(source, rect, options) {
    var sx = 0, sy = 0, sw = source.width, sh = source.height;
    if (rect) {
      sx = rect[2] < 0 ? rect[0] + rect[2] : rect[0];
      sy = rect[3] < 0 ? rect[1] + rect[3] : rect[1];
      sw = abs(rect[2]); sh = abs(rect[3]);
    }
    var w = options.width, h = options.height;
    if (w === undefined && h === undefined) { w = sw; h = sh; }
    else if (w === undefined) w = ceil(sw * h / sh);
    else if (h === undefined) h = ceil(sh * w / sw);
    var quality = options.quality === 'pixelated' ? -1 : QUALITIES.indexOf(options.quality) - 1;
    var keepStraight = options.premultiply === 'none';
    var id = imageOp(IMG.CROP, source.id, sx, sy, sw, sh, w, h, quality,
      options.orientation === 'flipY' ? 1 : 0, +keepStraight);
    if (source.temp) c2d.releaseImage(source.id);
    if (id === null) throw domError('InvalidStateError', 'The ImageBitmap could not be allocated.');
    return makeBitmap(+id, w, h, source.clean, !keepStraight);
  }
  function createImageBitmap(image) {
    var args = arguments;
    return new NativePromise(function(resolve) {
      needs(args, 1, 'createImageBitmap');
      var rect = null, options;
      if (args.length >= 3) {
        needs(args, 5, 'createImageBitmap');
        rect = [];
        for (var i = 1; i < 5; i++) rect.push(+args[i] | 0);
        if (!rect[2] || !rect[3]) throw new RangeError('The crop width or height is zero.');
        options = bitmapOptions(args[5]);
      } else {
        options = bitmapOptions(args[1]);
      }
      var source = bitmapSource(image, options);
      if (source === null) throw domError('InvalidStateError', 'The image source has no pixels.');
      if (source instanceof NativePromise) {
        resolve(source.then(function(s) { return cropped(s, rect, options); }));
        return;
      }
      // The bitmap is made now; the promise settles in a later task.
      var bitmap = cropped(source, rect, options);
      setTimer(function() { resolve(bitmap); }, 0);
    });
  }
  define(globalThis, 'createImageBitmap', {
    configurable: true, enumerable: true, writable: true, value: createImageBitmap
  });

  var wmHas = WeakMap.prototype.has;
  function view(map) {
    return { has: function(v) { return v !== null && typeof v === 'object' && apply(wmHas, map, [v]); },
      get: function(v) { return get(map, v); } };
  }
  agent.canvasImages = {
    canvasSlot: canvasSlot, bitmaps: view(bitmaps), makeBitmap: makeBitmap, canvases: view(canvases),
    imageData: view(c2d.imageData), newImageData: c2d.newImageData, c2d: c2d };
})();
