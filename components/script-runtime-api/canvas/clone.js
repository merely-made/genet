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
  var c2d = images.c2d;
  var IMG = { FROM_DATA: 0, READ: 4, BEGIN: 5, STAGE_IMAGE: 6, STAGE_BYTES: 7, TAKE_IMAGE: 8, TAKE_BYTES: 9 };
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

  // On the worker wire, pixels ride as binary attachments named by index
  // (`a`); same-agent records carry them inline as base64 (`b`).
  globalThis.__sc_onWireBegin(function() { c2d.imageOp(IMG.BEGIN); });
  delete globalThis.__sc_onWireBegin;
  function stage(op, value, mode) {
    var at = c2d.imageOp(op, value, mode);
    if (at === null) throw dataClone('An attachment');
    return +at;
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
    serialize: function(v, wire) {
      var d = images.imageData.get(v);
      if (wire) return { w: d.width, h: d.height, c: d.colorSpace, a: stage(IMG.STAGE_BYTES, d.data) };
      return { w: d.width, h: d.height, c: d.colorSpace, b: b64(d.data) };
    },
    deserialize: function(r, token) {
      if (r.a === undefined) return images.newImageData(r.w, r.h, unb64(r.b, U8C), r.c);
      var data = new U8C(r.w * r.h * 4);
      if (token === null || c2d.imageOp(IMG.TAKE_BYTES, token, r.a, data) === null) throw dataClone('An ImageData');
      return images.newImageData(r.w, r.h, data, r.c);
    }
  });

  // ImageBitmap: serializable (shares pixels) and transferable (detaches).
  function bitmapSlot(v) {
    var slot = images.bitmaps.get(v);
    if (slot.closed) throw dataClone('A closed ImageBitmap');
    // HTML: a bitmap that is not origin-clean is neither serializable nor transferable.
    if (slot.clean === false) throw dataClone('A non-origin-clean ImageBitmap');
    return slot;
  }
  function bitmapRecord(slot, wire) {
    if (slot.id < 0) return { w: slot.width, h: slot.height, p: slot.premultiplied, b: null };
    var straight = !slot.premultiplied;
    // Unmarked records retain the old premultiplied image/byte representation.
    if (wire) return { w: slot.width, h: slot.height, p: !straight, s: straight,
      a: stage(IMG.STAGE_IMAGE, slot.id, straight ? 2 : 0) };
    var bytes = new U8(slot.width * slot.height * 4);
    c2d.imageOp(IMG.READ, slot.id, bytes, straight ? 2 : 1);
    return { w: slot.width, h: slot.height, p: slot.premultiplied, s: straight, b: b64(bytes) };
  }
  function bitmapFromRecord(r, token) {
    if (r.b === null) return images.makeBitmap(-1, r.w, r.h, true, r.p);
    var id;
    if (r.a === undefined) {
      id = c2d.imageOp(IMG.FROM_DATA, unb64(r.b, U8), r.w, r.h, r.s === true ? 2 : 1);
    } else if (token !== null && r.s === true) {
      var bytes = new U8(r.w * r.h * 4);
      if (c2d.imageOp(IMG.TAKE_BYTES, token, r.a, bytes) !== null)
        id = c2d.imageOp(IMG.FROM_DATA, bytes, r.w, r.h, 2);
    } else if (token !== null) {
      id = c2d.imageOp(IMG.TAKE_IMAGE, token, r.a);
    }
    if (id == null) throw dataClone('An ImageBitmap');
    return images.makeBitmap(+id, r.w, r.h, true, r.p);
  }
  register({
    tag: 'imagebitmap', name: 'ImageBitmap',
    is: function(v) { return images.bitmaps.has(v); },
    clone: function(v) {
      var s = bitmapSlot(v);
      return images.makeBitmap(s.id, s.width, s.height, true, s.premultiplied);
    },
    serialize: function(v, wire) { return bitmapRecord(bitmapSlot(v), wire); },
    deserialize: bitmapFromRecord
  });
  var registerTransferable = globalThis.__sc_registerTransferable;
  registerTransferable({
    ctor: globalThis.ImageBitmap, name: 'ImageBitmap', tag: 'imagebitmap',
    transfer: function(v) {
      var s = bitmapSlot(v), moved = images.makeBitmap(s.id, s.width, s.height, true, s.premultiplied);
      apply(closeBitmap, v, []);
      return moved;
    },
    serialize: function(v, wire) { return bitmapRecord(images.bitmaps.get(v), wire); },
    deserialize: bitmapFromRecord
  });

  // OffscreenCanvas: transferable while it has no context.
  function canvasSlot(v) {
    var slot = images.canvases.get(v);
    if (slot.detached) throw dataClone('A detached OffscreenCanvas');
    if (slot.mode !== 'none') throw new NativeDOMException('An OffscreenCanvas with a context cannot be transferred.', 'InvalidStateError');
    return slot;
  }
  // Transfer detaches and keeps the record; the wire serializes the
  // detached original, so it reads the record back from the slot.
  function detach(slot) {
    var record = { w: slot.width, h: slot.height, p: slot.placeholder };
    slot.moved = record;
    slot.detached = true;
    slot.width = 0;
    slot.height = 0;
    return record;
  }
  function fromRecord(r) {
    var canvas = new Offscreen(r.w, r.h);
    images.canvasSlot(canvas).placeholder = +r.p || 0;
    return canvas;
  }
  registerTransferable({
    ctor: Offscreen, name: 'OffscreenCanvas', tag: 'offscreencanvas',
    transfer: function(v) { return fromRecord(detach(canvasSlot(v))); },
    serialize: function(v) {
      var slot = images.canvases.get(v);
      return slot.moved || (slot.detached ? { w: 0, h: 0, p: 0 } : detach(slot));
    },
    deserialize: function(r) { return fromRecord(r); }
  });
})();
