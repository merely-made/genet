// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

  var O = Object, W = WeakMap, N = Number, S = String;
  var parseJSON = JSON.parse;
  var create = O.create, define = O.defineProperty;
  var max = Math.max, parseInteger = parseInt;
  var charCode = S.prototype.charCodeAt;
  var wmGet = W.prototype.get, wmSet = W.prototype.set;
  var wmHas = W.prototype.has, apply = Reflect.apply;
  function get(map, key) { return apply(wmGet, map, [key]); }
  function set(map, key, value) { apply(wmSet, map, [key, value]); return value; }
  function has(map, key) { return apply(wmHas, map, [key]); }
  var agent = globalThis.__agentTimers;
  var canvasBridge = agent.webglCanvasBridge;
  delete agent.webglCanvasBridge;
  var instances = [];
  var Weak = typeof WeakRef === 'function' ? WeakRef : null;
  var deref = Weak && Weak.prototype.deref;
  var registry = Weak && typeof FinalizationRegistry === 'function'
    ? new FinalizationRegistry(function(stale) {
      if (stale.cache[stale.id] === stale.entry) delete stale.cache[stale.id];
    }) : null;
  var register = registry && FinalizationRegistry.prototype.register;
  var contexts = agent.webglContexts || (agent.webglContexts = new W());
  var canvasContexts = agent.webglCanvasContexts || (agent.webglCanvasContexts = new W());
  var resources = agent.webglResources || (agent.webglResources = new W());
  var lifetimes = agent.webglRealmLifetimes || (agent.webglRealmLifetimes = create(null));
  var realm = globalThis.__realmId || 0;
  // Each bootstrap owns its record even if the realm id is later reused.
  // Snapshot restoration rotates only the record's current token, leaving
  // inherited contexts tied to the old token.
  var realmRecord = lifetimes[realm] = { current: { live: true }, closed: false };
  function lifetime() {
    if (realmRecord.closed || !realmRecord.current.live)
      throw new TypeError('WebGL realm is gone');
    return realmRecord.current;
  }
  // Surface::set_function makes these setup-only globals configurable. After
  // capture, authored script cannot call the registry-indexed native sinks.
  function sink(name) {
    var fn = globalThis[name];
    if (typeof fn !== 'function' || !delete globalThis[name])
      throw new TypeError('WebGL native sink was not hidden');
    return fn;
  }
  var createContext = sink('__webgl_create_context');
  var restoreContext = sink('__webgl_restore_context');
  var nativeDispatch = sink('__webgl_dispatch');
  function send(ctx, command, ...args) {
    return ctx.dispatch(S(ctx.id), command, ...args);
  }
  function setDrawingBuffer(state, reply) {
    if (!reply) return;
    var fields = reply.split(',');
    state.width = N(fields[0]);
    state.height = N(fields[1]);
    state.externalTextureKey = fields[2];
  }
  var attributeNames = ['alpha', 'depth', 'stencil', 'antialias', 'premultipliedAlpha',
    'preserveDrawingBuffer', 'failIfMajorPerformanceCaveat', 'desynchronized'];
  function contextOptions(options) {
    var flags = 0, defaults = 27, options = options == null ? {} : O(options);
    for (var i = 0; i < attributeNames.length; i++) {
      var value = options[attributeNames[i]], bit = 1 << i;
      if (value === undefined ? defaults & bit : value) flags |= bit;
    }
    var power = options.powerPreference === undefined ? 'default' : S(options.powerPreference);
    if (power !== 'default' && power !== 'low-power' && power !== 'high-performance')
      throw new TypeError('Invalid WebGL power preference');
    return [flags, power];
  }
  // WebGL enum values; the backend validates them by profile.
  var K = {
    DEPTH_BUFFER_BIT: 0x0100, STENCIL_BUFFER_BIT: 0x0400, COLOR_BUFFER_BIT: 0x4000,
    POINTS: 0x0000, LINES: 0x0001, LINE_LOOP: 0x0002, LINE_STRIP: 0x0003,
    TRIANGLES: 0x0004, TRIANGLE_STRIP: 0x0005, TRIANGLE_FAN: 0x0006,
    ARRAY_BUFFER: 0x8892, ELEMENT_ARRAY_BUFFER: 0x8893,
    ARRAY_BUFFER_BINDING: 0x8894, ELEMENT_ARRAY_BUFFER_BINDING: 0x8895,
    FRAMEBUFFER_BINDING: 0x8CA6, FRAMEBUFFER: 0x8D40, COLOR_ATTACHMENT0: 0x8CE0,
    CURRENT_PROGRAM: 0x8B8D,
    FRAMEBUFFER_COMPLETE: 0x8CD5, FRAMEBUFFER_INCOMPLETE_ATTACHMENT: 0x8CD6,
    FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT: 0x8CD7,
    VERTEX_ATTRIB_ARRAY_ENABLED: 0x8622, VERTEX_ATTRIB_ARRAY_SIZE: 0x8623,
    VERTEX_ATTRIB_ARRAY_STRIDE: 0x8624, VERTEX_ATTRIB_ARRAY_TYPE: 0x8625,
    CURRENT_VERTEX_ATTRIB: 0x8626, VERTEX_ATTRIB_ARRAY_POINTER: 0x8645,
    VERTEX_ATTRIB_ARRAY_NORMALIZED: 0x886A, VERTEX_ATTRIB_ARRAY_BUFFER_BINDING: 0x889F,
    STATIC_DRAW: 0x88E4, DYNAMIC_DRAW: 0x88E8, STREAM_DRAW: 0x88E0,
    BYTE: 0x1400, FLOAT: 0x1406, INT: 0x1404, SHORT: 0x1402,
    UNSIGNED_BYTE: 0x1401, UNSIGNED_SHORT: 0x1403, UNSIGNED_INT: 0x1405,
    VERTEX_SHADER: 0x8B31, FRAGMENT_SHADER: 0x8B30,
    SHADER_TYPE: 0x8B4F, DELETE_STATUS: 0x8B80, COMPILE_STATUS: 0x8B81, LINK_STATUS: 0x8B82,
    ATTACHED_SHADERS: 0x8B85, ACTIVE_UNIFORMS: 0x8B86, ACTIVE_ATTRIBUTES: 0x8B89,
    FLOAT_VEC2: 0x8B50, FLOAT_VEC3: 0x8B51, FLOAT_VEC4: 0x8B52,
    SAMPLER_2D: 0x8B5E, SAMPLER_CUBE: 0x8B60,
    INT_VEC2: 0x8B53, INT_VEC3: 0x8B54, INT_VEC4: 0x8B55,
    BOOL: 0x8B56, BOOL_VEC2: 0x8B57, BOOL_VEC3: 0x8B58, BOOL_VEC4: 0x8B59,
    NO_ERROR: 0x0000, INVALID_ENUM: 0x0500, INVALID_VALUE: 0x0501,
    INVALID_OPERATION: 0x0502, INVALID_FRAMEBUFFER_OPERATION: 0x0506,
    CONTEXT_LOST_WEBGL: 0x9242,
    // Capabilities for enable/disable/isEnabled.
    CULL_FACE: 0x0B44, DEPTH_TEST: 0x0B71, BLEND: 0x0BE2,
    DEPTH_RANGE: 0x0B70, DEPTH_WRITEMASK: 0x0B72,
    DEPTH_CLEAR_VALUE: 0x0B73, DEPTH_FUNC: 0x0B74,
    DITHER: 0x0BD0, SCISSOR_TEST: 0x0C11, STENCIL_TEST: 0x0B90,
    POLYGON_OFFSET_FILL: 0x8037, SAMPLE_ALPHA_TO_COVERAGE: 0x809E,
    SAMPLE_COVERAGE: 0x80A0,
    FRONT: 0x0404, BACK: 0x0405, FRONT_AND_BACK: 0x0408,
    CW: 0x0900, CCW: 0x0901,
    NEVER: 0x0200, LESS: 0x0201, EQUAL: 0x0202, LEQUAL: 0x0203,
    GREATER: 0x0204, NOTEQUAL: 0x0205, GEQUAL: 0x0206, ALWAYS: 0x0207,
    KEEP: 0x1E00, REPLACE: 0x1E01, INCR: 0x1E02, DECR: 0x1E03,
    INVERT: 0x150A, INCR_WRAP: 0x8507, DECR_WRAP: 0x8508,
    STENCIL_BITS: 0x0D57, STENCIL_CLEAR_VALUE: 0x0B91, STENCIL_FUNC: 0x0B92,
    STENCIL_VALUE_MASK: 0x0B93, STENCIL_FAIL: 0x0B94, STENCIL_PASS_DEPTH_FAIL: 0x0B95,
    STENCIL_PASS_DEPTH_PASS: 0x0B96, STENCIL_REF: 0x0B97, STENCIL_WRITEMASK: 0x0B98,
    STENCIL_BACK_FUNC: 0x8800, STENCIL_BACK_FAIL: 0x8801, STENCIL_BACK_PASS_DEPTH_FAIL: 0x8802,
    STENCIL_BACK_PASS_DEPTH_PASS: 0x8803, STENCIL_BACK_REF: 0x8CA3,
    STENCIL_BACK_VALUE_MASK: 0x8CA4, STENCIL_BACK_WRITEMASK: 0x8CA5,
    ZERO: 0, ONE: 1, SRC_ALPHA: 0x0302, ONE_MINUS_SRC_ALPHA: 0x0303,
    // Textures.
    TEXTURE_2D: 0x0DE1, TEXTURE_CUBE_MAP: 0x8513, RGBA: 0x1908, RGB: 0x1907,
    TEXTURE_CUBE_MAP_POSITIVE_X: 0x8515, TEXTURE_CUBE_MAP_NEGATIVE_X: 0x8516,
    TEXTURE_CUBE_MAP_POSITIVE_Y: 0x8517, TEXTURE_CUBE_MAP_NEGATIVE_Y: 0x8518,
    TEXTURE_CUBE_MAP_POSITIVE_Z: 0x8519, TEXTURE_CUBE_MAP_NEGATIVE_Z: 0x851A,
    DEPTH_COMPONENT: 0x1902, ALPHA: 0x1906, LUMINANCE: 0x1909, LUMINANCE_ALPHA: 0x190A,
    UNSIGNED_SHORT_4_4_4_4: 0x8033, UNSIGNED_SHORT_5_5_5_1: 0x8034, UNSIGNED_SHORT_5_6_5: 0x8363,
    TEXTURE0: 0x84C0, TEXTURE1: 0x84C1, TEXTURE2: 0x84C2, ACTIVE_TEXTURE: 0x84E0,
    TEXTURE_BINDING_2D: 0x8069, TEXTURE_BINDING_CUBE_MAP: 0x8514,
    TEXTURE_MIN_FILTER: 0x2801, TEXTURE_MAG_FILTER: 0x2800,
    PACK_ALIGNMENT: 0x0D05, UNPACK_ALIGNMENT: 0x0CF5,
    VENDOR: 0x1F00, RENDERER: 0x1F01, VERSION: 0x1F02, SHADING_LANGUAGE_VERSION: 0x8B8C,
    MAX_TEXTURE_SIZE: 0x0D33, MAX_CUBE_MAP_TEXTURE_SIZE: 0x851C,
    MAX_VERTEX_ATTRIBS: 0x8869, MAX_TEXTURE_IMAGE_UNITS: 0x8872,
    MAX_COMBINED_TEXTURE_IMAGE_UNITS: 0x8B4D, IMPLEMENTATION_COLOR_READ_TYPE: 0x8B9A,
    IMPLEMENTATION_COLOR_READ_FORMAT: 0x8B9B,
    UNPACK_FLIP_Y_WEBGL: 0x9240, UNPACK_PREMULTIPLY_ALPHA_WEBGL: 0x9241,
    UNPACK_COLORSPACE_CONVERSION_WEBGL: 0x9243, BROWSER_DEFAULT_WEBGL: 0x9244, NONE: 0,
    TEXTURE_WRAP_S: 0x2802, TEXTURE_WRAP_T: 0x2803,
    NEAREST: 0x2600, LINEAR: 0x2601, CLAMP_TO_EDGE: 0x812F, REPEAT: 0x2901,
    NEAREST_MIPMAP_NEAREST: 0x2700, LINEAR_MIPMAP_NEAREST: 0x2701,
    NEAREST_MIPMAP_LINEAR: 0x2702, LINEAR_MIPMAP_LINEAR: 0x2703, MIRRORED_REPEAT: 0x8370,
  };

  // Public constructors carry no authority. Only the private maps do.
  function WebGLBuffer() { throw new TypeError('Illegal constructor'); }
  function WebGLShader() { throw new TypeError('Illegal constructor'); }
  function WebGLProgram() { throw new TypeError('Illegal constructor'); }
  function WebGLTexture() { throw new TypeError('Illegal constructor'); }
  function WebGLUniformLocation() { throw new TypeError('Illegal constructor'); }
  function WebGLActiveInfo() { throw new TypeError('Illegal constructor'); }
  function WebGLVertexArrayObject() { throw new TypeError('Illegal constructor'); }
  function WebGLFramebuffer() { throw new TypeError('Illegal constructor'); }
  var activeInfos = new W();
  ['name', 'size', 'type'].forEach(function(name, index) {
    define(WebGLActiveInfo.prototype, name, { enumerable: true, configurable: true,
      get: function() {
        var record = get(activeInfos, this);
        if (!record) throw new TypeError('Illegal WebGLActiveInfo receiver');
        return record[index];
      }
    });
  });
  function contextState(value) {
    if (!has(contexts, value)) throw new TypeError('Illegal WebGL receiver');
    var state = get(contexts, value);
    if (!state.life.live) throw new TypeError('WebGL context is gone');
    return state;
  }
  var FOREIGN_ID = '18446744073709551615';
  function resourceId(ctx, value, kind, nullable) {
    if (nullable && value == null) return '0';
    var state = get(resources, value);
    if (!state || state.kind !== kind) throw new TypeError('Invalid WebGL resource');
    if (state.owner !== ctx || state.generation !== ctx.generation) return FOREIGN_ID;
    return state.id;
  }
  function makeResource(ctx, constructor, kind, id) {
    if (id == null) return null;
    var value = create(constructor.prototype);
    set(resources, value, { owner: ctx, generation: ctx.lost ? null : ctx.generation, kind: kind, id: id });
    if (!ctx.lost && (kind === 'buffer' || kind === 'vertexArray' || kind === 'vertexArrayOES' || kind === 'framebuffer' ||
        kind === 'texture' || kind === 'renderbuffer' || kind === 'transformFeedback' || kind === 'query' ||
        kind === 'program' || kind === 'shader')) {
      var cache = ctx.queryWrappers;
      var entry = cache[id] = Weak ? new Weak(value) : value;
      if (registry) apply(register, registry, [value, { cache: cache, id: id, entry: entry }]);
    }
    return value;
  }
  function number(value) { return +value; }
  function u32(value) { return number(value) >>> 0; }
  function i32(value) { return number(value) | 0; }
  var F32 = Float32Array, U8 = Uint8Array, U32 = Uint32Array, AB = ArrayBuffer;
  var typedArrayName = O.getOwnPropertyDescriptor(O.getPrototypeOf(U8.prototype), Symbol.toStringTag).get;
  var typedByteLength = O.getOwnPropertyDescriptor(O.getPrototypeOf(U8.prototype), 'byteLength').get;
  var isView = AB.isView;
  function bytes(view) {
    if (isView(view)) return new U8(view.buffer, view.byteOffset, view.byteLength);
    if (view instanceof AB) return new U8(view);
    if (Array.isArray(view)) return bytes(new F32(view));
    throw new TypeError('WebGL buffer source required');
  }
  var constructionToken = {};
  function initContext(token, self, id, width, height, profile, attributes) {
    if (token !== constructionToken) throw new TypeError('Illegal constructor');
    var state = { id: id, life: lifetime(), generation: 0, lost: false,
      notify: false, eligible: false, pendingError: 0, canvas: null, width: width, height: height,
      profile: profile, attributes: attributes, externalTextureKey: '', dispatch: nativeDispatch,
      queryWrappers: create(null), wrapQueryResult: wrapQueryResult, makeVertexExtension: makeVertexExtension };
    instances[instances.length] = Weak ? new Weak(self) : self;
    set(contexts, self, state);
    setDrawingBuffer(state, send(state, 'drawingBuffer'));
    define(self, '_externalTextureKey', { get: function() { return contextState(this).externalTextureKey; } });
  }
  function WebGLRenderingContext(token, id, w, h, attributes) {
    initContext(token, this, id, w, h, 1, attributes);
  }
  function WebGL2RenderingContext(token, id, w, h, attributes) {
    initContext(token, this, id, w, h, 2, attributes);
  }
  var P = {};
  function defineBaseConstants(constructor) {
    for (var k in K) define(constructor, k, { value: K[k], enumerable: true });
  }
  defineBaseConstants(WebGLRenderingContext);
  defineBaseConstants(WebGL2RenderingContext);
  function exposeBaseMixin() {
    // WebIDL mixins contribute own properties, not another prototype in the chain.
    var descriptors = O.getOwnPropertyDescriptors(P);
    O.defineProperties(WebGLRenderingContext.prototype, descriptors);
    O.defineProperties(WebGL2RenderingContext.prototype, descriptors);
  }
  var core2 = { DRAW_FRAMEBUFFER: 0x8CA9, READ_FRAMEBUFFER: 0x8CA8,
    DRAW_FRAMEBUFFER_BINDING: 0x8CA6, READ_FRAMEBUFFER_BINDING: 0x8CAA,
    PIXEL_UNPACK_BUFFER: 0x88EC, PIXEL_UNPACK_BUFFER_BINDING: 0x88EF,
    PIXEL_PACK_BUFFER: 0x88EB, PIXEL_PACK_BUFFER_BINDING: 0x88ED,
    UNSIGNED_INT_24_8: 0x84FA,
    PACK_ROW_LENGTH: 0x0D02, PACK_SKIP_ROWS: 0x0D03, PACK_SKIP_PIXELS: 0x0D04,
    UNSIGNED_INT_VEC2: 0x8DC6, UNSIGNED_INT_VEC3: 0x8DC7, UNSIGNED_INT_VEC4: 0x8DC8,
    FLOAT_MAT2x3: 0x8B65, FLOAT_MAT2x4: 0x8B66, FLOAT_MAT3x2: 0x8B67,
    FLOAT_MAT3x4: 0x8B68, FLOAT_MAT4x2: 0x8B69, FLOAT_MAT4x3: 0x8B6A,
    RED: 0x1903, RG: 0x8227, R8: 0x8229, RG8: 0x822B, RGB8: 0x8051,
    RGBA8: 0x8058, SRGB8: 0x8C41, SRGB8_ALPHA8: 0x8C43, RGB565: 0x8D62, RGBA4: 0x8056, RGB5_A1: 0x8057,
    VERTEX_ARRAY_BINDING: 0x85B5, VERTEX_ATTRIB_ARRAY_INTEGER: 0x88FD,
    VERTEX_ATTRIB_ARRAY_DIVISOR: 0x88FE, HALF_FLOAT: 0x140B,
    INT_2_10_10_10_REV: 0x8D9F, UNSIGNED_INT_2_10_10_10_REV: 0x8368,
    UNSIGNED_INT_10F_11F_11F_REV: 0x8C3B, UNSIGNED_INT_5_9_9_9_REV: 0x8C3E,
    UNPACK_ROW_LENGTH: 0x0CF2, UNPACK_SKIP_ROWS: 0x0CF3, UNPACK_SKIP_PIXELS: 0x0CF4,
    UNPACK_SKIP_IMAGES: 0x806D, UNPACK_IMAGE_HEIGHT: 0x806E, MAX_3D_TEXTURE_SIZE: 0x8073,
    TEXTURE_3D: 0x806F, TEXTURE_BINDING_3D: 0x806A, TEXTURE_2D_ARRAY: 0x8C1A,
    TEXTURE_BINDING_2D_ARRAY: 0x8C1D, MAX_ARRAY_TEXTURE_LAYERS: 0x88FF,
    TEXTURE_IMMUTABLE_FORMAT: 0x912F, TEXTURE_IMMUTABLE_LEVELS: 0x82DF,
    SAMPLER_3D: 0x8B5F, SAMPLER_2D_SHADOW: 0x8B62, SAMPLER_2D_ARRAY: 0x8DC1,
    SAMPLER_2D_ARRAY_SHADOW: 0x8DC4, SAMPLER_CUBE_SHADOW: 0x8DC5,
    INT_SAMPLER_2D: 0x8DCA, INT_SAMPLER_3D: 0x8DCB, INT_SAMPLER_CUBE: 0x8DCC, INT_SAMPLER_2D_ARRAY: 0x8DCF,
    UNSIGNED_INT_SAMPLER_2D: 0x8DD2, UNSIGNED_INT_SAMPLER_3D: 0x8DD3,
    UNSIGNED_INT_SAMPLER_CUBE: 0x8DD4, UNSIGNED_INT_SAMPLER_2D_ARRAY: 0x8DD7,
    R16F: 0x822D, R32F: 0x822E, RG16F: 0x822F, RG32F: 0x8230,
    RGB16F: 0x881B, RGB32F: 0x8815, RGBA16F: 0x881A, RGBA32F: 0x8814,
    R11F_G11F_B10F: 0x8C3A, RGB9_E5: 0x8C3D, RGB10_A2: 0x8059, RGB10_A2UI: 0x906F,
    RED_INTEGER: 0x8D94, RG_INTEGER: 0x8228, RGB_INTEGER: 0x8D98, RGBA_INTEGER: 0x8D99,
    R8I: 0x8231, R8UI: 0x8232, R16I: 0x8233, R16UI: 0x8234, R32I: 0x8235, R32UI: 0x8236,
    RG8I: 0x8237, RG8UI: 0x8238, RG16I: 0x8239, RG16UI: 0x823A, RG32I: 0x823B, RG32UI: 0x823C,
    RGB8I: 0x8D8F, RGB8UI: 0x8D7D, RGB16I: 0x8D89, RGB16UI: 0x8D77, RGB32I: 0x8D83, RGB32UI: 0x8D71,
    RGBA8I: 0x8D8E, RGBA8UI: 0x8D7C, RGBA16I: 0x8D88, RGBA16UI: 0x8D76, RGBA32I: 0x8D82, RGBA32UI: 0x8D70 };
  for (var name in core2) {
    define(WebGL2RenderingContext, name, { value: core2[name], enumerable: true });
    define(WebGL2RenderingContext.prototype, name, { value: core2[name], enumerable: true });
  }
  P._resizeDrawingBuffer = function(width, height) {
    var ctx = contextState(this), w = max(1, u32(width)), h = max(1, u32(height));
    ctx.width = w; ctx.height = h;
    if (!ctx.lost) setDrawingBuffer(ctx, send(ctx, 'resize', w, h));
  };

  // State / framebuffer.
  P.clearColor = function(r, g, b, a) {
    var ctx = contextState(this);
    send(ctx, 'clearColor', number(r), number(g), number(b), number(a));
  };
  installDepth(P);
  P.clear = function(mask) { var ctx = contextState(this); send(ctx, 'clear', u32(mask)); };
  P.enable = function(cap) { var ctx = contextState(this); send(ctx, 'enable', u32(cap)); };
  P.disable = function(cap) { var ctx = contextState(this); send(ctx, 'disable', u32(cap)); };
  P.isEnabled = function(cap) {
    var ctx = contextState(this);
    return send(ctx, 'isEnabled', u32(cap)) === '1';
  };
  P.blendFunc = function(src, dst) { send(contextState(this), 'blendFunc', u32(src), u32(dst)); };
  P.cullFace = function(mode) { send(contextState(this), 'cullFace', u32(mode)); };
  P.frontFace = function(mode) { send(contextState(this), 'frontFace', u32(mode)); };
  P.colorMask = function(r, g, b, a) {
    var ctx = contextState(this);
    send(ctx, 'colorMask',
      r ? '1' : '0', g ? '1' : '0', b ? '1' : '0', a ? '1' : '0');
  };
  P.viewport = function(x, y, w, h) {
    var ctx = contextState(this);
    send(ctx, 'viewport', i32(x), i32(y), i32(w), i32(h));
  };
  P.isContextLost = function() { var ctx = contextState(this); return ctx.lost || send(ctx, 'isContextLost') === '1'; };
  P.getError = function() {
    var ctx = contextState(this), error = ctx.pendingError;
    ctx.pendingError = K.NO_ERROR;
    return error || (ctx.lost ? K.NO_ERROR : parseInteger(send(ctx, 'getError'), 10) | 0);
  };
  P.readPixels = function(x, y, w, h, format, type, dst) {
    var ctx = contextState(this), width = i32(w), height = i32(h);
    if (dst != null && !isView(dst)) {
      if (ctx.profile !== 2 || arguments.length > 7) throw new TypeError('WebGL ArrayBufferView required');
      send(ctx, 'readPixels', i32(x), i32(y), width, height, u32(format), u32(type), number(dst), 3);
      return;
    }
    var viewName = dst == null ? null : apply(typedArrayName, dst, []);
    var kind = dst == null ? 0 : viewName === 'Uint8Array' || viewName === 'Uint8ClampedArray' ? 1 : 2;
    var length = kind === 1 ? apply(typedByteLength, dst, []) : 0;
    var dstOffset = ctx.profile === 2 && arguments.length > 7 ? Math.trunc(number(arguments[7])) || 0 : 0;
    if (kind === 1 && (dstOffset < 0 || dstOffset > length)) {
      send(ctx, 'readPixels', i32(x), i32(y), width, height, u32(format), u32(type), 0, 2);
      return;
    }
    var reply = send(ctx, 'readPixels', i32(x), i32(y), width, height, u32(format), u32(type),
      length - dstOffset, kind);
    if (!reply) return;
    var start = reply.indexOf(';') + 1;
    var fields = reply.slice(0, start - 1).split(',');
    var left = N(fields[0]), bottom = N(fields[1]), rowBytes = N(fields[2]), stride = N(fields[3]);
    var rows = (reply.length - start) / rowBytes;
    for (var row = 0; row < rows; row++) {
      var offset = dstOffset + (bottom + row) * stride + left * 4;
      for (var i = 0; i < rowBytes; i++) dst[offset + i] = apply(charCode, reply, [start++]);
    }
  };
  P.scissor = function(x, y, w, h) { send(contextState(this), 'scissor', i32(x), i32(y), i32(w), i32(h)); };
  P.getContextAttributes = function() {
    var reply = send(contextState(this), 'getContextAttributes');
    if (!reply) return null;
    var fields = reply.split(','), result = { powerPreference: fields[1] };
    for (var i = 0; i < attributeNames.length; i++) result[attributeNames[i]] = fields[0][i] === '1';
    return result;
  };

  // Buffers.
  P.createBuffer = function() {
    var ctx = contextState(this);
    return makeResource(ctx, WebGLBuffer, 'buffer', send(ctx, 'createBuffer'));
  };
  P.bindBuffer = function(target, buf) {
    var ctx = contextState(this);
    var targetValue = u32(target);
    send(ctx, 'bindBuffer', targetValue, resourceId(ctx, buf, 'buffer', true));
  };
  P.bufferData = function(target, value, usage) {
    var ctx = contextState(this), source = typeof value === 'object' && value !== null;
    send(ctx, 'bufferData', u32(target), source ? bytes(value) : number(value), u32(usage), +source);
  };

  // Shaders.
  P.createShader = function(stage) {
    var ctx = contextState(this);
    return makeResource(ctx, WebGLShader, 'shader', send(ctx, 'createShader', u32(stage)));
  };
  P.shaderSource = function(shader, source) {
    var ctx = contextState(this);
    var text = S(source);
    send(ctx, 'shaderSource', resourceId(ctx, shader, 'shader'), text);
  };
  P.compileShader = function(shader) {
    var ctx = contextState(this);
    send(ctx, 'compileShader', resourceId(ctx, shader, 'shader'));
  };
  P.getShaderParameter = function(shader, pname) {
    var ctx = contextState(this), name = u32(pname);
    var reply = send(ctx, 'getShaderParameter', resourceId(ctx, shader, 'shader'), name);
    if (reply === null) return null;
    return name === K.SHADER_TYPE ? N(reply) : reply === '1';
  };
  P.getShaderInfoLog = function(shader) {
    var ctx = contextState(this);
    return send(ctx, 'getShaderInfoLog', resourceId(ctx, shader, 'shader'));
  };
  P.getShaderSource = function(shader) {
    var ctx = contextState(this);
    return send(ctx, 'getShaderSource', resourceId(ctx, shader, 'shader'));
  };

  // Programs.
  P.createProgram = function() {
    var ctx = contextState(this);
    return makeResource(ctx, WebGLProgram, 'program', send(ctx, 'createProgram'));
  };
  P.attachShader = function(program, shader) {
    var ctx = contextState(this);
    send(ctx, 'attachShader', resourceId(ctx, program, 'program'), resourceId(ctx, shader, 'shader'));
  };
  P.detachShader = function(program, shader) {
    var ctx = contextState(this);
    send(ctx, 'detachShader', resourceId(ctx, program, 'program'), resourceId(ctx, shader, 'shader'));
  };
  P.getAttachedShaders = function(program) {
    var ctx = contextState(this), reply = send(ctx, 'getAttachedShaders', resourceId(ctx, program, 'program'));
    if (reply === null) return null;
    var ids = parseJSON(reply), shaders = [];
    for (var i = 0; i < ids.length; ++i) shaders[i] = ctx.wrapQueryResult(ctx, 'shader', ids[i]);
    return shaders;
  };
  P.linkProgram = function(program) {
    var ctx = contextState(this);
    send(ctx, 'linkProgram', resourceId(ctx, program, 'program'));
  };
  P.getProgramParameter = function(program, pname) {
    var ctx = contextState(this), name = u32(pname);
    var reply = send(ctx, 'getProgramParameter', resourceId(ctx, program, 'program'), name);
    if (reply === null) return null;
    return name === K.LINK_STATUS || name === K.DELETE_STATUS ? reply === '1' : N(reply);
  };
  P.getProgramInfoLog = function(program) {
    var ctx = contextState(this);
    return send(ctx, 'getProgramInfoLog', resourceId(ctx, program, 'program'));
  };
  P.useProgram = function(program) {
    var ctx = contextState(this);
    send(ctx, 'useProgram', resourceId(ctx, program, 'program', true));
  };
  function activeInfo(ctx, command, program, index) {
    var reply = send(ctx, command, resourceId(ctx, program, 'program'), u32(index));
    if (reply === null) return null;
    var info = create(WebGLActiveInfo.prototype);
    set(activeInfos, info, parseJSON(reply));
    return info;
  }
  P.getActiveAttrib = function(program, index) {
    return activeInfo(contextState(this), 'getActiveAttrib', program, index);
  };
  P.getActiveUniform = function(program, index) {
    return activeInfo(contextState(this), 'getActiveUniform', program, index);
  };
  WebGL2RenderingContext.prototype.getFragDataLocation = function(program, name) {
    var ctx = contextState(this);
    if (ctx.profile !== 2) throw new TypeError('WebGL2RenderingContext required');
    if (ctx.lost) return -1;
    var reply = send(ctx, 'getFragDataLocation', resourceId(ctx, program, 'program'), S(name));
    return reply === null ? -1 : N(reply);
  };

  // Attributes / uniforms.
  P.getAttribLocation = function(program, name) {
    var ctx = contextState(this);
    var text = S(name);
    var s = send(ctx, 'getAttribLocation', resourceId(ctx, program, 'program'), text);
    return s === null ? -1 : parseInteger(s, 10) | 0;
  };
  installVertexArrays(P);
  installUniforms(P, WebGL2RenderingContext.prototype);
  installStencil(P);
  installFramebuffers(P, WebGL2RenderingContext.prototype);

  // Textures.
  P.createTexture = function() {
    var ctx = contextState(this);
    return makeResource(ctx, WebGLTexture, 'texture', send(ctx, 'createTexture'));
  };
  P.bindTexture = function(target, texture) {
    var ctx = contextState(this);
    send(ctx, 'bindTexture', u32(target), resourceId(ctx, texture, 'texture', true));
  };
  P.activeTexture = function(unit) { send(contextState(this), 'activeTexture', u32(unit)); };
  installTextureImages(P, WebGL2RenderingContext.prototype);

  // Draw.
  P.drawElements = function(mode, count, type, offset) {
    send(contextState(this), 'drawElements', u32(mode), i32(count), u32(type), number(offset));
  };
  P.drawArrays = function(mode, first, count) {
    var ctx = contextState(this);
    send(ctx, 'drawArrays', u32(mode), i32(first), i32(count));
  };

  var queryConstructors = { buffer: WebGLBuffer, vertexArray: WebGLVertexArrayObject, program: WebGLProgram,
    framebuffer: WebGLFramebuffer, renderbuffer: WebGLRenderbuffer, texture: WebGLTexture, shader: WebGLShader };
  function wrapQueryResult(ctx, kind, id) {
    if (id === null) return null;
    var entry = ctx.queryWrappers[id];
    var found = entry && (Weak ? apply(deref, entry, []) : entry);
    return found || makeResource(ctx, queryConstructors[kind], kind, id);
  }
  function decodeQuery(ctx, reply, kind) {
    if (reply === null) return null;
    switch (reply[0]) {
      case 'i': return N(reply.slice(1));
      case 'b': return reply[1] === '1';
      case 's': return reply.slice(1);
      case 'o': return ctx.wrapQueryResult(ctx, kind, reply.slice(1));
      case 'f': return new F32(new U32(reply.slice(1).split(',')).buffer);
      case 'u': return new U32(parseJSON(reply.slice(1)));
      default: return null;
    }
  }
  P.getParameter = function(pname) {
    var ctx = contextState(this), name = u32(pname);
    var kind = 'buffer';
    if (name === core2.VERTEX_ARRAY_BINDING) kind = ctx.profile === 2 ? 'vertexArray' : 'vertexArrayOES';
    else if (name === K.CURRENT_PROGRAM) kind = 'program';
    else if (name === K.FRAMEBUFFER_BINDING || name === core2.READ_FRAMEBUFFER_BINDING) kind = 'framebuffer';
    else if (name === renderbufferEnums.RENDERBUFFER_BINDING) kind = 'renderbuffer';
    else if (feedbackConstants && name === feedbackConstants.TRANSFORM_FEEDBACK_BINDING) kind = 'transformFeedback';
    else if (name === K.TEXTURE_BINDING_2D || name === K.TEXTURE_BINDING_CUBE_MAP ||
      name === core2.TEXTURE_BINDING_3D || name === core2.TEXTURE_BINDING_2D_ARRAY) kind = 'texture';
    return decodeQuery(ctx, send(ctx, 'getParameter', name), kind);
  };
  P.bindAttribLocation = function(program, index, name) {
    var ctx = contextState(this);
    send(ctx, 'bindAttribLocation', resourceId(ctx, program, 'program'), u32(index), S(name));
  };
  P.pixelStorei = function(pname, param) { send(contextState(this), 'pixelStorei', u32(pname), i32(param)); };
  P.deleteProgram = function(p) { var ctx = contextState(this); send(ctx, 'delete', 'program', resourceId(ctx, p, 'program', true)); };
  P.deleteShader = function(s) { var ctx = contextState(this); send(ctx, 'delete', 'shader', resourceId(ctx, s, 'shader', true)); };
  P.deleteBuffer = function(b) { var ctx = contextState(this); send(ctx, 'delete', 'buffer', resourceId(ctx, b, 'buffer', true)); };
  P.deleteTexture = function(t) { var ctx = contextState(this); send(ctx, 'delete', 'texture', resourceId(ctx, t, 'texture', true)); };
  P.isProgram = function(p) { var ctx = contextState(this); return send(ctx, 'isObject', 'program', resourceId(ctx, p, 'program', true)) === '1'; };
  P.isShader = function(s) { var ctx = contextState(this); return send(ctx, 'isObject', 'shader', resourceId(ctx, s, 'shader', true)) === '1'; };
  P.isBuffer = function(b) { var ctx = contextState(this); return send(ctx, 'isObject', 'buffer', resourceId(ctx, b, 'buffer', true)) === '1'; };
  P.isTexture = function(t) { var ctx = contextState(this); return send(ctx, 'isObject', 'texture', resourceId(ctx, t, 'texture', true)) === '1'; };
  P.flush = function() { send(contextState(this), 'flush'); };
  P.finish = function() { send(contextState(this), 'finish'); };

  // Loss suppresses commands and uses the WebGL return values for the
  // represented getter types. Invalidated resources on a restored context
  // report INVALID_OPERATION without issuing their old numeric handle.
  var unavailable = { __proto__: null, getProgramParameter: null, getUniform: null,
    getTexParameter: null, getRenderbufferParameter: null, getFramebufferAttachmentParameter: null,
    getShaderParameter: null, getUniformLocation: null, getAttribLocation: -1,
    getActiveAttrib: null, getActiveUniform: null, getVertexAttrib: null, getVertexAttribOffset: 0,
    getProgramInfoLog: null, getShaderInfoLog: null, getShaderSource: null, getAttachedShaders: null, getExtension: null,
    getSupportedExtensions: null, getParameter: null, getContextAttributes: null, isEnabled: false,
    isProgram: false, isShader: false, isBuffer: false, isTexture: false, isFramebuffer: false, isRenderbuffer: false };
  function guarded(name, original) {
    return function() {
      var ctx = contextState(this);
      if (ctx.lost) {
        switch (name) {
          case 'createBuffer': return makeResource(ctx, WebGLBuffer, 'buffer', '0');
          case 'createFramebuffer': return makeResource(ctx, WebGLFramebuffer, 'framebuffer', '0');
          case 'createRenderbuffer': return makeResource(ctx, WebGLRenderbuffer, 'renderbuffer', '0');
          case 'createProgram': return makeResource(ctx, WebGLProgram, 'program', '0');
          case 'createTexture': return makeResource(ctx, WebGLTexture, 'texture', '0');
          case 'createShader':
            var stage = u32(arguments[0]);
            return stage === K.VERTEX_SHADER || stage === K.FRAGMENT_SHADER
              ? makeResource(ctx, WebGLShader, 'shader', '0') : null;
          default: return unavailable[name];
        }
      }
      return apply(original, this, arguments);
    };
  }
  for (var method in P) {
    if (method !== '_resizeDrawingBuffer' && method !== 'isContextLost' && method !== 'getError') {
      P[method] = guarded(method, P[method]);
    }
  }
  for (var k in K) define(P, k, { value: K[k], enumerable: true });
  define(P, 'canvas', { enumerable: true, configurable: true, get: function() { return contextState(this).canvas; } });
  define(P, 'drawingBufferWidth', { enumerable: true, configurable: true,
    get: function() { var ctx = contextState(this); return ctx.lost ? 0 : ctx.width; } });
  define(P, 'drawingBufferHeight', { enumerable: true, configurable: true,
    get: function() { var ctx = contextState(this); return ctx.lost ? 0 : ctx.height; } });
  // Constructors on the global so tests can `instanceof` them.
  globalThis.WebGLRenderingContext = WebGLRenderingContext;
  globalThis.WebGL2RenderingContext = WebGL2RenderingContext;
  globalThis.WebGLBuffer = WebGLBuffer;
  globalThis.WebGLShader = WebGLShader;
  globalThis.WebGLProgram = WebGLProgram;
  globalThis.WebGLTexture = WebGLTexture;
  globalThis.WebGLUniformLocation = WebGLUniformLocation;
  globalThis.WebGLActiveInfo = WebGLActiveInfo;
  globalThis.WebGLVertexArrayObject = WebGLVertexArrayObject;
  globalThis.WebGLFramebuffer = WebGLFramebuffer;

  // Host / test helper: a bare context at the given drawing-buffer size
  // (defaults to the HTML canvas 300x150). A missing or refusing factory
  // returns null without constructing a JS context.
  function makeWebGLContext(width, height, profile = 1, options = undefined) {
    lifetime();
    // A canvas resize can deliberately pass zero, which the host clamps to
    // one pixel. Keep the same dimensions for bare and canvas contexts.
    var w = width === undefined ? 300 : max(1, u32(width));
    var h = height === undefined ? 150 : max(1, u32(height));
    var attributes = contextOptions(options);
    var contextId = createContext(w, h, profile, attributes[0], attributes[1]);
    if (contextId === null) return null;
    var constructor = profile === 2 ? WebGL2RenderingContext : WebGLRenderingContext;
    return new constructor(constructionToken, contextId, w, h, attributes);
  }
  globalThis.__createWebGLContext = makeWebGLContext;
