// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

(function() {
  'use strict';
  var agent = globalThis.__agentTimers;
  var install = agent.installWebGlImageSource;
  var snapshotWebGlCanvas = agent.snapshotWebGlCanvas;
  delete agent.installWebGlImageSource;
  delete agent.snapshotWebGlCanvas;
  var images = agent.canvasImages;
  if (!images) return;
  var U8 = Uint8Array, c2d = images.c2d;
  var FROM_DATA = 0;
  c2d.sourceHooks.unshift(function(value) {
    var snapshot = snapshotWebGlCanvas(value);
    if (!snapshot) return snapshot;
    var id = c2d.imageOp(FROM_DATA, snapshot.bytes, snapshot.width, snapshot.height, +snapshot.premultiplied);
    if (!id) return null;
    return { id: +id, width: snapshot.width, height: snapshot.height, temp: true, clean: true };
  });
  function unavailable() { return { width: 0, height: 0, args: [null, 11] }; }
  install(function(value) {
    var imageData = images.imageData.get(value);
    if (imageData) {
      if (imageData.data.length !== imageData.width * imageData.height * 4) return unavailable();
      return {
        width: imageData.width, height: imageData.height,
        args: [new U8(imageData.data), 9, imageData.width, imageData.height, 2]
      };
    }
    var source;
    try {
      source = c2d.imageSource(value);
    } catch (error) {
      if (error.name === 'InvalidStateError') return unavailable();
      throw error;
    }
    if (source === null) return unavailable();
    if (source.clean === false) {
      if (source.temp) c2d.releaseImage(source.id);
      throw c2d.domError('SecurityError', 'The texture source is not origin-clean.');
    }
    var bitmap = images.bitmaps.get(value);
    // Canvas stores premultiplied pixels. ImageBitmap supplies its own
    // alpha and orientation choices instead of taking WebGL unpack flags.
    var flags = bitmap ? (bitmap.premultiplied ? 1 : 4) : 3;
    return {
      width: source.width, height: source.height,
      args: [source.id, 10, source.width, source.height, flags],
      release: source.temp ? function() { c2d.releaseImage(source.id); } : null
    };
  });
})();
