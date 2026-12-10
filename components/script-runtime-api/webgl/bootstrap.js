// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

(function() {
  'use strict';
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
  var contexts = agent.webglContexts || (agent.webglContexts = new W());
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
    STATIC_DRAW: 0x88E4, DYNAMIC_DRAW: 0x88E8, STREAM_DRAW: 0x88E0,
    FLOAT: 0x1406, INT: 0x1404, UNSIGNED_BYTE: 0x1401, UNSIGNED_SHORT: 0x1403,
    VERTEX_SHADER: 0x8B31, FRAGMENT_SHADER: 0x8B30,
    COMPILE_STATUS: 0x8B81, LINK_STATUS: 0x8B82,
    ATTACHED_SHADERS: 0x8B85, ACTIVE_UNIFORMS: 0x8B86, ACTIVE_ATTRIBUTES: 0x8B89,
    FLOAT_VEC2: 0x8B50, FLOAT_VEC3: 0x8B51, FLOAT_VEC4: 0x8B52,
    INT_VEC2: 0x8B53, INT_VEC3: 0x8B54, INT_VEC4: 0x8B55,
    BOOL: 0x8B56, BOOL_VEC2: 0x8B57, BOOL_VEC3: 0x8B58, BOOL_VEC4: 0x8B59,
    NO_ERROR: 0x0000, INVALID_ENUM: 0x0500, INVALID_VALUE: 0x0501,
    INVALID_OPERATION: 0x0502, INVALID_FRAMEBUFFER_OPERATION: 0x0506,
    CONTEXT_LOST_WEBGL: 0x9242,
    // Capabilities for enable/disable/isEnabled.
    CULL_FACE: 0x0B44, DEPTH_TEST: 0x0B71, BLEND: 0x0BE2,
    DITHER: 0x0BD0, SCISSOR_TEST: 0x0C11, STENCIL_TEST: 0x0B90,
    POLYGON_OFFSET_FILL: 0x8037, SAMPLE_ALPHA_TO_COVERAGE: 0x809E,
    SAMPLE_COVERAGE: 0x80A0,
    FRONT: 0x0404, BACK: 0x0405, FRONT_AND_BACK: 0x0408,
    CW: 0x0900, CCW: 0x0901,
    ZERO: 0, ONE: 1, SRC_ALPHA: 0x0302, ONE_MINUS_SRC_ALPHA: 0x0303,
    // Textures.
    TEXTURE_2D: 0x0DE1, TEXTURE_CUBE_MAP: 0x8513, RGBA: 0x1908, RGB: 0x1907,
    ALPHA: 0x1906, LUMINANCE: 0x1909, LUMINANCE_ALPHA: 0x190A,
    UNSIGNED_SHORT_4_4_4_4: 0x8033, UNSIGNED_SHORT_5_5_5_1: 0x8034, UNSIGNED_SHORT_5_6_5: 0x8363,
    TEXTURE0: 0x84C0, TEXTURE1: 0x84C1, TEXTURE2: 0x84C2,
    TEXTURE_MIN_FILTER: 0x2801, TEXTURE_MAG_FILTER: 0x2800,
    PACK_ALIGNMENT: 0x0D05, UNPACK_ALIGNMENT: 0x0CF5,
    VENDOR: 0x1F00, RENDERER: 0x1F01, VERSION: 0x1F02, SHADING_LANGUAGE_VERSION: 0x8B8C,
    MAX_TEXTURE_SIZE: 0x0D33, MAX_VERTEX_ATTRIBS: 0x8869, MAX_TEXTURE_IMAGE_UNITS: 0x8872,
    MAX_COMBINED_TEXTURE_IMAGE_UNITS: 0x8B4D, IMPLEMENTATION_COLOR_READ_TYPE: 0x8B9A,
    IMPLEMENTATION_COLOR_READ_FORMAT: 0x8B9B,
    UNPACK_FLIP_Y_WEBGL: 0x9240, UNPACK_PREMULTIPLY_ALPHA_WEBGL: 0x9241,
    UNPACK_COLORSPACE_CONVERSION_WEBGL: 0x9243, BROWSER_DEFAULT_WEBGL: 0x9244, NONE: 0,
    TEXTURE_WRAP_S: 0x2802, TEXTURE_WRAP_T: 0x2803,
    NEAREST: 0x2600, LINEAR: 0x2601, CLAMP_TO_EDGE: 0x812F, REPEAT: 0x2901,
  };

  // Public constructors carry no authority. Only the private maps do.
  function WebGLBuffer() { throw new TypeError('Illegal constructor'); }
  function WebGLShader() { throw new TypeError('Illegal constructor'); }
  function WebGLProgram() { throw new TypeError('Illegal constructor'); }
  function WebGLTexture() { throw new TypeError('Illegal constructor'); }
  function WebGLUniformLocation() { throw new TypeError('Illegal constructor'); }
  function WebGLActiveInfo() { throw new TypeError('Illegal constructor'); }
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
    return value;
  }
  function number(value) { return +value; }
  function u32(value) { return number(value) >>> 0; }
  function i32(value) { return number(value) | 0; }
  var F32 = Float32Array, I32 = Int32Array, U32 = Uint32Array, U8 = Uint8Array, AB = ArrayBuffer;
  var iterator = Symbol.iterator;
  var typedArrayName = O.getOwnPropertyDescriptor(O.getPrototypeOf(U8.prototype), Symbol.toStringTag).get;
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
      profile: profile, attributes: attributes, externalTextureKey: '', dispatch: nativeDispatch };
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
  function inheritBase(constructor) {
    constructor.prototype = create(P);
    define(constructor.prototype, 'constructor', { value: constructor, writable: true, configurable: true });
    for (var k in K) define(constructor, k, { value: K[k], enumerable: true });
  }
  inheritBase(WebGLRenderingContext);
  inheritBase(WebGL2RenderingContext);
  var core2 = { RED: 0x1903, RG: 0x8227, R8: 0x8229, RG8: 0x822B, RGB8: 0x8051,
    RGBA8: 0x8058, SRGB8: 0x8C41, SRGB8_ALPHA8: 0x8C43, RGB565: 0x8D62, RGBA4: 0x8056, RGB5_A1: 0x8057 };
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
    if (dst != null && !isView(dst)) throw new TypeError('WebGL ArrayBufferView required');
    var viewName = dst == null ? null : apply(typedArrayName, dst, []);
    var kind = dst == null ? 0 : viewName === 'Uint8Array' || viewName === 'Uint8ClampedArray' ? 1 : 2;
    var reply = send(ctx, 'readPixels', i32(x), i32(y), width, height, u32(format), u32(type),
      kind === 1 ? dst.byteLength : 0, kind);
    if (!reply) return;
    var start = reply.indexOf(';') + 1;
    var fields = reply.slice(0, start - 1).split(',');
    var left = N(fields[0]), bottom = N(fields[1]), rowBytes = N(fields[2]), stride = N(fields[3]);
    var rows = (reply.length - start) / rowBytes;
    for (var row = 0; row < rows; row++) {
      var offset = (bottom + row) * stride + left * 4;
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
    var ctx = contextState(this), reply = send(ctx, 'getShaderParameter', resourceId(ctx, shader, 'shader'), u32(pname));
    return reply === null ? null : reply === '1';
  };
  P.getShaderInfoLog = function(shader) {
    var ctx = contextState(this);
    return send(ctx, 'getShaderInfoLog', resourceId(ctx, shader, 'shader'));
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
  P.linkProgram = function(program) {
    var ctx = contextState(this);
    send(ctx, 'linkProgram', resourceId(ctx, program, 'program'));
  };
  P.getProgramParameter = function(program, pname) {
    var ctx = contextState(this), name = u32(pname);
    var reply = send(ctx, 'getProgramParameter', resourceId(ctx, program, 'program'), name);
    if (reply === null) return null;
    return name === K.LINK_STATUS ? reply === '1' : N(reply);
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
  P.getUniformLocation = function(program, name) {
    var ctx = contextState(this);
    var id = send(ctx, 'getUniformLocation', resourceId(ctx, program, 'program'), S(name));
    return makeResource(ctx, WebGLUniformLocation, 'uniform', id);
  };
  P.getUniform = function(program, location) {
    var ctx = contextState(this);
    var reply = send(ctx, 'getUniform', resourceId(ctx, program, 'program'), resourceId(ctx, location, 'uniform'));
    if (reply === null) return null;
    var result = parseJSON(reply), data = result[1];
    if (result[0] === 'f') data = new F32(new U32(data).buffer);
    if (data.length === 1) return data[0];
    return result[0] === 'i' ? new I32(data) : data;
  };
  P.enableVertexAttribArray = function(index) {
    var ctx = contextState(this);
    send(ctx, 'enableVertexAttribArray', u32(index));
  };
  P.vertexAttribPointer = function(index, size, type, normalized, stride, offset) {
    send(contextState(this), 'vertexAttribPointer', u32(index), i32(size), u32(type), +!!normalized, i32(stride), number(offset));
  };
  P.uniform1f = function(loc, x) {
    var ctx = contextState(this);
    send(ctx, 'uniform1f', resourceId(ctx, loc, 'uniform', true), number(x));
  };
  P.uniform2f = function(loc, x, y) {
    var ctx = contextState(this);
    send(ctx, 'uniform2f', resourceId(ctx, loc, 'uniform', true), number(x), number(y));
  };
  P.uniform3f = function(loc, x, y, z) {
    var ctx = contextState(this);
    send(ctx, 'uniform3f', resourceId(ctx, loc, 'uniform', true), number(x), number(y), number(z));
  };
  P.uniform4f = function(loc, x, y, z, w) {
    var ctx = contextState(this);
    send(ctx, 'uniform4f', resourceId(ctx, loc, 'uniform', true), number(x), number(y), number(z), number(w));
  };
  ['uniform1fv', 'uniform2fv', 'uniform3fv', 'uniform4fv'].forEach(function(name) {
    P[name] = function(loc, value) {
      var ctx = contextState(this);
      send(ctx, name, resourceId(ctx, loc, 'uniform', true), new F32(value));
    };
  });
  ['uniformMatrix2fv', 'uniformMatrix3fv', 'uniformMatrix4fv'].forEach(function(name) {
    P[name] = function(loc, transpose, value) {
      var ctx = contextState(this);
      send(ctx, name, resourceId(ctx, loc, 'uniform', true), +!!transpose, new F32(value));
    };
  });
  P.uniform1i = function(loc, value) {
    var ctx = contextState(this);
    send(ctx, 'uniform1i', resourceId(ctx, loc, 'uniform', true), i32(value));
  };
  P.uniform2i = function(loc, x, y) {
    var ctx = contextState(this);
    send(ctx, 'uniform2i', resourceId(ctx, loc, 'uniform', true), i32(x), i32(y));
  };
  P.uniform3i = function(loc, x, y, z) {
    var ctx = contextState(this);
    send(ctx, 'uniform3i', resourceId(ctx, loc, 'uniform', true), i32(x), i32(y), i32(z));
  };
  P.uniform4i = function(loc, x, y, z, w) {
    var ctx = contextState(this);
    send(ctx, 'uniform4i', resourceId(ctx, loc, 'uniform', true), i32(x), i32(y), i32(z), i32(w));
  };
  ['uniform1iv', 'uniform2iv', 'uniform3iv', 'uniform4iv'].forEach(function(name) {
    P[name] = function(loc, value, srcOffset, srcLength) {
      var ctx = contextState(this), id = resourceId(ctx, loc, 'uniform', true);
      if (value === null || (typeof value !== 'object' && typeof value !== 'function'))
        throw new TypeError('WebGL integer list required');
      var input = apply(typedArrayName, value, []) === 'Int32Array' ? value : null;
      if (input === null) {
        var iter = value[iterator];
        if (typeof iter !== 'function') throw new TypeError('WebGL integer list required');
        input = new I32({ [iterator]: function() { return apply(iter, value, []); } });
      }
      send(ctx, name, id, bytes(input), ctx.profile === 2 ? number(srcOffset) : 0,
        ctx.profile === 2 ? u32(srcLength) : 0);
    };
  });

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
  P.texParameteri = function() { contextState(this); };
  P.texImage2D = function(target, level, internal, w, h, border, format, type, pixels) {
    if (arguments.length < 9) throw new TypeError('Unsupported WebGL texture source overload');
    if (pixels != null && !isView(pixels)) throw new TypeError('WebGL ArrayBufferView required');
    var name = pixels == null ? null : apply(typedArrayName, pixels, []);
    var kind = pixels == null ? 0 : name === 'Uint8Array' || name === 'Uint8ClampedArray' ? 1 :
      name === 'Uint16Array' ? 2 : 3;
    send(contextState(this), 'texImage2D', u32(target), i32(level), u32(internal), i32(w), i32(h),
      i32(border), u32(format), u32(type), pixels == null ? null : bytes(pixels), kind);
  };

  // Draw.
  P.drawElements = function(mode, count, type, offset) {
    send(contextState(this), 'drawElements', u32(mode), i32(count), u32(type), number(offset));
  };
  P.drawArrays = function(mode, first, count) {
    var ctx = contextState(this);
    send(ctx, 'drawArrays', u32(mode), i32(first), i32(count));
  };

  // Extensions are not exposed yet.
  P.getExtension = function(name) { contextState(this); return null; };
  P.getSupportedExtensions = function() { contextState(this); return []; };
  P.getParameter = function(pname) {
    var reply = send(contextState(this), 'getParameter', u32(pname));
    if (reply === null) return null;
    switch (reply[0]) {
      case 'i': return N(reply.slice(1));
      case 'b': return reply[1] === '1';
      case 's': return reply.slice(1);
      default: return null;
    }
  };
  // webgl-essl assigns attribute locations in declaration order, which
  // matches how the utils bind them (0, 1, ...), so this is a safe no-op.
  P.bindAttribLocation = function(program, index, name) {
    resourceId(contextState(this), program, 'program');
  };
  P.texParameterf = function(target, pname, param) { contextState(this); };
  P.pixelStorei = function(pname, param) { send(contextState(this), 'pixelStorei', u32(pname), i32(param)); };
  P.deleteProgram = function(p) { var ctx = contextState(this); send(ctx, 'delete', 'program', resourceId(ctx, p, 'program', true)); };
  P.deleteShader = function(s) { var ctx = contextState(this); send(ctx, 'delete', 'shader', resourceId(ctx, s, 'shader', true)); };
  P.deleteBuffer = function(b) { var ctx = contextState(this); send(ctx, 'delete', 'buffer', resourceId(ctx, b, 'buffer', true)); };
  P.deleteTexture = function(t) { var ctx = contextState(this); send(ctx, 'delete', 'texture', resourceId(ctx, t, 'texture', true)); };
  P.isProgram = function(p) { var ctx = contextState(this); return send(ctx, 'isObject', 'program', resourceId(ctx, p, 'program', true)) === '1'; };
  P.isShader = function(s) { var ctx = contextState(this); return send(ctx, 'isObject', 'shader', resourceId(ctx, s, 'shader', true)) === '1'; };
  P.isBuffer = function(b) { var ctx = contextState(this); return send(ctx, 'isObject', 'buffer', resourceId(ctx, b, 'buffer', true)) === '1'; };
  P.isTexture = function(t) { var ctx = contextState(this); return send(ctx, 'isObject', 'texture', resourceId(ctx, t, 'texture', true)) === '1'; };
  P.flush = function() { contextState(this); };
  P.finish = function() { contextState(this); };

  // Loss suppresses commands and uses the WebGL return values for the
  // represented getter types. Invalidated resources on a restored context
  // report INVALID_OPERATION without issuing their old numeric handle.
  var unavailable = { __proto__: null, getProgramParameter: null, getUniform: null,
    getShaderParameter: null, getUniformLocation: null, getAttribLocation: -1,
    getActiveAttrib: null, getActiveUniform: null,
    getProgramInfoLog: null, getShaderInfoLog: null, getExtension: null,
    getSupportedExtensions: null, getParameter: null, getContextAttributes: null, isEnabled: false,
    isProgram: false, isShader: false, isBuffer: false, isTexture: false };
  function guarded(name, original) {
    return function() {
      var ctx = contextState(this);
      if (ctx.lost) {
        // Resource creation during loss returns a branded, already-invalid
        // object without allocating a native object (WebGL 1, context loss).
        switch (name) {
          case 'createBuffer': return makeResource(ctx, WebGLBuffer, 'buffer', '0');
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
  canvasBridge.bind = function(context, canvas) {
    if (has(contexts, context)) get(contexts, context).canvas = canvas;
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
        state.pendingError = K.CONTEXT_LOST_WEBGL;
        state.externalTextureKey = '';
        state.notify = true;
        if (state.canvas) canvasBridge.update(state.canvas, '');
      } else if (phase === 'notify-lost' && state.notify) {
        state.notify = false;
        state.eligible = !!state.canvas && !canvasBridge.event(state.canvas, 'webglcontextlost');
      } else if (phase === 'restore' && state.lost && state.eligible) {
        if (restoreContext(S(state.id), state.width, state.height, state.profile, state.attributes[0], state.attributes[1]) !== '1') continue;
        state.lost = false;
        state.eligible = false;
        state.pendingError = K.NO_ERROR;
        setDrawingBuffer(state, send(state, 'drawingBuffer'));
        canvasBridge.update(state.canvas, state.externalTextureKey);
        canvasBridge.event(state.canvas, 'webglcontextrestored');
      }
    }
    // A restored listener may already have created additional canvases.
    for (var j = length; j < instances.length; j++) instances[count++] = instances[j];
    instances.length = count;
  };

  // Constructors on the global so tests can `instanceof` them.
  globalThis.WebGLRenderingContext = WebGLRenderingContext;
  globalThis.WebGL2RenderingContext = WebGL2RenderingContext;
  globalThis.WebGLBuffer = WebGLBuffer;
  globalThis.WebGLShader = WebGLShader;
  globalThis.WebGLProgram = WebGLProgram;
  globalThis.WebGLTexture = WebGLTexture;
  globalThis.WebGLUniformLocation = WebGLUniformLocation;
  globalThis.WebGLActiveInfo = WebGLActiveInfo;

  // Host / test helper: a bare context at the given drawing-buffer size
  // (defaults to the HTML canvas 300x150). A missing or refusing factory
  // returns null without constructing a JS context.
  globalThis.__createWebGLContext = function(width, height, profile = 1, options = undefined) {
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
  };
})();
