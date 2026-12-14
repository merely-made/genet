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
  // Hardware loss marks all realms before notifying any of them. Simulated
  // loss uses the same transitions, but queues events only for its owner.
  var queueWebGLTask = globalThis.__queueTask;
  function markLost(state, simulated) {
    state.lost = true;
    state.simulated = simulated;
    state.generation++;
    state.queryWrappers = create(null);
    state.pendingError = K.CONTEXT_LOST_WEBGL;
    state.invalidLossOperation = false;
    state.externalTextureKey = '';
    state.notify = true;
    if (state.canvas && !state.offscreen) canvasBridge.update(state.canvas, '');
  }
  P.isContextLost = function() {
    var ctx = contextState(this);
    if (!ctx.lost && send(ctx, 'isContextLost') === '1') markLost(ctx, false);
    return ctx.lost;
  };
  P.getError = function() {
    var ctx = contextState(this), error = ctx.pendingError;
    ctx.pendingError = K.NO_ERROR;
    if (error) return error;
    if (ctx.invalidLossOperation) {
      ctx.invalidLossOperation = false;
      return K.INVALID_OPERATION;
    }
    if (ctx.lost) return K.NO_ERROR;
    error = parseInteger(send(ctx, 'getError'), 10) | 0;
    if (error === K.CONTEXT_LOST_WEBGL) {
      markLost(ctx, false);
      ctx.pendingError = K.NO_ERROR; // Consumed here, before the loss task.
    }
    return error;
  };
  function notifyLost(state) {
    if (!state.life.live || !state.notify) return;
    state.notify = false;
    // Eligibility starts only after dispatch has finished, even if a
    // listener has already called preventDefault().
    state.eligible = !!state.canvas && !canvasBridge.event(state.canvas, 'webglcontextlost', state.offscreen);
  }
  function restoreDrawingBuffer(state) {
    if (!state.life.live || !state.eligible) return;
    if (restoreContext(S(state.id), state.width, state.height, state.profile,
        state.attributes[0], state.attributes[1]) !== '1') {
      // A device transition can suspend the factory between tasks.
      state.retryRestore = true;
      return;
    }
    state.retryRestore = false;
    state.lost = state.simulated = state.eligible = false;
    state.pendingError = K.NO_ERROR;
    state.invalidLossOperation = false;
    setDrawingBuffer(state, send(state, 'drawingBuffer'));
    if (state.placeholder) attachPlaceholder(S(state.id), S(state.placeholder));
    if (!state.offscreen) canvasBridge.update(state.canvas, state.externalTextureKey);
    canvasBridge.event(state.canvas, 'webglcontextrestored', state.offscreen);
  }

  // Methods can be borrowed across realms. Route the operation through
  // the owner's closure so native handles and events stay in its realm.
  var lossOwners = agent.webglLossOwners || (agent.webglLossOwners = new W());
  function lossOwner(receiver) {
    var owner = get(lossOwners, receiver);
    if (!owner || !owner.state.life.live) throw new TypeError('Invalid WebGL extension receiver');
    return owner;
  }
  var lossMethods = {
    loseContext: function loseContext() {
      lossOwner(this).lose();
    },
    restoreContext: function restoreContext() {
      lossOwner(this).restore();
    }
  };
  define(lossMethods, Symbol.toStringTag, { configurable: true, value: 'WEBGL_lose_context' });
  function makeLossExtension(state) {
    var extension = create(lossMethods), queued = false;
    set(lossOwners, extension, {
      state: state,
      lose: function() {
        if (state.lost) { state.invalidLossOperation = true; return; }
        send(state, 'loseContext');
        markLost(state, true);
        queueWebGLTask(function() { notifyLost(state); });
      },
      restore: function() {
        if (!state.simulated || !state.eligible) { state.invalidLossOperation = true; return; }
        if (queued) return;
        queued = true;
        queueWebGLTask(function() {
          queued = false;
          restoreDrawingBuffer(state);
        });
      }
    });
    return extension;
  }

  globalThis.__webglDeviceTransition = function(phase, id) {
    var count = 0;
    for (var i = 0, length = instances.length; i < length; i++) {
      var context = Weak ? apply(deref, instances[i], []) : instances[i];
      if (!context) continue;
      instances[count++] = instances[i];
      var state = get(contexts, context);
      if (!state.life.live) continue;
      if (phase === 'evict' && state.id === id) {
        if (!state.lost) markLost(state, false);
        notifyLost(state);
      }
      if (phase === 'mark-lost' && !state.lost) markLost(state, false);
      if (phase === 'notify-lost' && !state.simulated) notifyLost(state);
      if (phase === 'restore' && (!state.simulated || state.retryRestore)) restoreDrawingBuffer(state);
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
