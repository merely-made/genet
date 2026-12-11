// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  var attachPlaceholder = sink('__webgl_attach_placeholder');
  canvasBridge.bind = function(context, canvas, offscreen, placeholder) {
    if (has(contexts, context)) {
      var state = get(contexts, context);
      state.canvas = canvas;
      state.offscreen = offscreen;
      state.placeholder = placeholder;
      if (placeholder) attachPlaceholder(S(state.id), S(placeholder));
      set(canvasContexts, canvas, state);
    }
  };
  canvasBridge.profile = function(context) { return contextState(context).profile; };
  globalThis.__webglDeviceTransition = function(phase) {
    var count = 0;
    for (var i = 0, length = instances.length; i < length; i++) {
      var context = Weak ? apply(deref, instances[i], []) : instances[i];
      if (!context) continue;
      instances[count++] = instances[i];
      var state = get(contexts, context);
      if (!state.life.live) continue;
      if (phase === 'mark-lost' && !state.lost) {
        state.lost = true;
        state.generation++;
        state.queryWrappers = create(null);
        state.pendingError = K.CONTEXT_LOST_WEBGL;
        state.externalTextureKey = '';
        state.notify = true;
        if (state.canvas && !state.offscreen) canvasBridge.update(state.canvas, '');
      } else if (phase === 'notify-lost' && state.notify) {
        state.notify = false;
        state.eligible = !!state.canvas && !canvasBridge.event(state.canvas, 'webglcontextlost', state.offscreen);
      } else if (phase === 'restore' && state.lost && state.eligible) {
        if (restoreContext(S(state.id), state.width, state.height, state.profile, state.attributes[0], state.attributes[1]) !== '1') continue;
        state.lost = false;
        state.eligible = false;
        state.pendingError = K.NO_ERROR;
        setDrawingBuffer(state, send(state, 'drawingBuffer'));
        if (state.placeholder) attachPlaceholder(S(state.id), S(state.placeholder));
        if (!state.offscreen) canvasBridge.update(state.canvas, state.externalTextureKey);
        canvasBridge.event(state.canvas, 'webglcontextrestored', state.offscreen);
      }
    }
    // A restored listener may already have created additional canvases.
    for (var j = length; j < instances.length; j++) instances[count++] = instances[j];
    instances.length = count;
  };

  var splitDrawingBufferInfo = S.prototype.split;
  function canvasPixels(state) {
    if (!state.life.live || state.lost) return null;
    // Size the staging view from the backend's actual buffer, not a canvas
    // dimension that might have been changed or rejected by a resize.
    var info = send(state, 'drawingBuffer');
    if (!info) return null;
    var fields = apply(splitDrawingBufferInfo, info, [',']);
    var width = N(fields[0]), height = N(fields[1]);
    if (!width || !height || width !== state.width || height !== state.height) return null;
    var length = width * height * 4;
    var bytes = new U8(length);
    var snapshot = send(state, 'snapshotCanvas', bytes);
    if (snapshot !== '#' + S(length)) {
      // Still accept the byte-string reply from engines without native writes.
      if (typeof snapshot !== 'string' || snapshot.length !== length) return null;
      for (var i = 0; i < length; i++) bytes[i] = apply(charCode, snapshot, [i]);
    }
    return { bytes: bytes, width: width, height: height,
      premultiplied: !!(state.attributes[0] & 16) };
  }
  var resizeCanvasContext = P._resizeDrawingBuffer;
  agent.webglOffscreen = {
    make: function(canvas, width, height, profile, options, placeholder) {
      var context = makeWebGLContext(width, height, profile, options);
      if (context) canvasBridge.bind(context, canvas, true, placeholder);
      return context;
    },
    resize: function(context, width, height) {
      apply(resizeCanvasContext, context, [width, height]);
    },
    snapshot: function(context, replace) {
      var state = contextState(context), pixels = canvasPixels(state);
      if (pixels && replace) apply(resizeCanvasContext, context, [pixels.width, pixels.height]);
      return pixels;
    }
  };
