// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

// Structured clone and transfer for ImageData, ImageBitmap and
// OffscreenCanvas. Runs after structured_clone.rs installs its registries.
(function() {
  'use strict';
  var agent = globalThis.__agentTimers || {};
  var images = agent.canvasImages;
  delete agent.canvasImages;
  if (!images) return;
  var c2d = images.c2d, IMG = { FROM_DATA: 0, READ: 4 };
  var U8 = Uint8Array, U8C = Uint8ClampedArray, apply = Reflect.apply;
  var fromCharCode = String.fromCharCode, charCodeAt = String.prototype.charCodeAt;
  var encode64 = globalThis.btoa, decode64 = globalThis.atob, slice = Array.prototype.slice;
  var NativeDOMException = DOMException, Offscreen = globalThis.OffscreenCanvas;
  var closeBitmap = globalThis.ImageBitmap.prototype.close;
  function dataClone(what) { return new NativeDOMException(what + ' could not be cloned.', 'DataCloneError'); }
  function b64(bytes) {
    var parts = [];
    for (var i = 0; i < bytes.length; i += 8192) parts.push(apply(fromCharCode, null, apply(slice, bytes, [i, i + 8192])));
    return encode64(parts.join(''));
  }
  function unb64(text, Out) {
    var bin = decode64(text), out = new Out(bin.length);
    for (var i = 0; i < bin.length; i++) out[i] = apply(charCodeAt, bin, [i]);
    return out;
  }

  // ImageData: serializable.
  var register = globalThis.__sc_registerSerializable;
  register({
    tag: 'imagedata', name: 'ImageData',
    is: function(v) { return images.imageData.has(v); },
    clone: function(v) {
      var d = images.imageData.get(v);
      return images.newImageData(d.width, d.height, new U8C(d.data), d.colorSpace);
    },
    serialize: function(v) {
      var d = images.imageData.get(v);
      return { w: d.width, h: d.height, c: d.colorSpace, b: b64(d.data) };
    },
    deserialize: function(r) { return images.newImageData(r.w, r.h, unb64(r.b, U8C), r.c); }
  });

  // ImageBitmap: serializable (shares pixels) and transferable (detaches).
  function bitmapSlot(v) {
    var slot = images.bitmaps.get(v);
    if (slot.closed) throw dataClone('A closed ImageBitmap');
    return slot;
  }
  function bitmapRecord(slot) {
    if (slot.id < 0) return { w: slot.width, h: slot.height, b: null };
    var bytes = new U8(slot.width * slot.height * 4);
    c2d.imageOp(IMG.READ, slot.id, bytes);
    return { w: slot.width, h: slot.height, b: b64(bytes) };
  }
  function bitmapFromRecord(r) {
    if (r.b === null) return images.makeBitmap(-1, r.w, r.h);
    var id = c2d.imageOp(IMG.FROM_DATA, unb64(r.b, U8), r.w, r.h, 1);
    if (id === null) throw dataClone('An ImageBitmap');
    return images.makeBitmap(+id, r.w, r.h);
  }
  register({
    tag: 'imagebitmap', name: 'ImageBitmap',
    is: function(v) { return images.bitmaps.has(v); },
    clone: function(v) { var s = bitmapSlot(v); return images.makeBitmap(s.id, s.width, s.height); },
    serialize: function(v) { return bitmapRecord(bitmapSlot(v)); },
    deserialize: bitmapFromRecord
  });
  var registerTransferable = globalThis.__sc_registerTransferable;
  registerTransferable({
    ctor: globalThis.ImageBitmap, name: 'ImageBitmap', tag: 'imagebitmap',
    transfer: function(v) {
      var s = bitmapSlot(v), moved = images.makeBitmap(s.id, s.width, s.height);
      apply(closeBitmap, v, []);
      return moved;
    },
    serialize: function(v) { return bitmapRecord(images.bitmaps.get(v)); },
    deserialize: bitmapFromRecord
  });

  // OffscreenCanvas: transferable while it has no context.
  function canvasSlot(v) {
    var slot = images.canvases.get(v);
    if (slot.detached) throw dataClone('A detached OffscreenCanvas');
    if (slot.mode !== 'none') throw new NativeDOMException('An OffscreenCanvas with a context cannot be transferred.', 'InvalidStateError');
    return slot;
  }
  function detach(slot) {
    var record = { w: slot.width, h: slot.height };
    slot.detached = true;
    slot.width = 0;
    slot.height = 0;
    return record;
  }
  registerTransferable({
    ctor: Offscreen, name: 'OffscreenCanvas', tag: 'offscreencanvas',
    transfer: function(v) {
      var record = detach(canvasSlot(v));
      return new Offscreen(record.w, record.h);
    },
    serialize: function(v) {
      var slot = images.canvases.get(v);
      return slot.detached ? { w: 0, h: 0 } : detach(slot);
    },
    deserialize: function(r) { return new Offscreen(r.w, r.h); }
  });
})();
