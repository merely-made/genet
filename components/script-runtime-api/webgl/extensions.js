// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  define(P, 'COMPRESSED_TEXTURE_FORMATS', { value: 0x86A3, enumerable: true });
  define(WebGLRenderingContext, 'COMPRESSED_TEXTURE_FORMATS', { value: 0x86A3, enumerable: true });
  define(WebGL2RenderingContext, 'COMPRESSED_TEXTURE_FORMATS', { value: 0x86A3, enumerable: true });
  var hintConstants = { DONT_CARE: 0x1100, FASTEST: 0x1101, NICEST: 0x1102, GENERATE_MIPMAP_HINT: 0x8192 };
  for (var name in hintConstants) {
    var desc = { value: hintConstants[name], enumerable: true };
    define(P, name, desc);
    define(WebGLRenderingContext, name, desc);
    define(WebGL2RenderingContext, name, desc);
  }
  var derivativeHint = { value: 0x8B8B, enumerable: true };
  define(WebGL2RenderingContext, 'FRAGMENT_SHADER_DERIVATIVE_HINT', derivativeHint);
  define(WebGL2RenderingContext.prototype, 'FRAGMENT_SHADER_DERIVATIVE_HINT', derivativeHint);
  P.hint = function(target, mode) {
    var ctx = contextState(this);
    if (arguments.length < 2) throw new TypeError('WebGL hint requires target and mode');
    void send(ctx, 'hint', u32(target), u32(mode));
  };
  var privateExtensions = agent.webglExtensions || (agent.webglExtensions = new W());
  P.getSupportedExtensions = function() {
    var ctx = contextState(this);
    var reply = ctx.lost ? null : send(ctx, 'getSupportedExtensions');
    return reply === null ? null : parseJSON(reply);
  };
  var methodOwners = agent.webglMethodOwners || (agent.webglMethodOwners = new W());
  function extensionReceiver(value, name, count, required) {
    var owner = get(methodOwners, value);
    if (!owner || owner.name !== name || !owner.context.life.live)
      throw new TypeError('Invalid WebGL extension receiver');
    if (count < required) throw new TypeError('Not enough WebGL extension arguments');
    return !owner.context.lost && owner.generation === owner.context.generation ? owner.context : null;
  }
  var methodPrototypes = create(null);
  methodPrototypes.WEBGL_draw_buffers = {
    drawBuffersWEBGL: function drawBuffersWEBGL(buffers) {
      var ctx = extensionReceiver(this, 'WEBGL_draw_buffers', arguments.length, 1);
      if (ctx) send(ctx, 'drawBuffers', bytes(typedInput(buffers, U32, 'Uint32Array')));
    }
  };
  methodPrototypes.WEBGL_debug_shaders = {
    getTranslatedShaderSource: function getTranslatedShaderSource(shader) {
      var ctx = extensionReceiver(this, 'WEBGL_debug_shaders', arguments.length, 1);
      return ctx ? send(ctx, 'getTranslatedShaderSource', resourceId(ctx, shader, 'shader')) : '';
    }
  };
  methodPrototypes.EXT_polygon_offset_clamp = {
    polygonOffsetClampEXT: function polygonOffsetClampEXT(factor, units, clamp) {
      var ctx = extensionReceiver(this, 'EXT_polygon_offset_clamp', arguments.length, 3);
      if (ctx) send(ctx, 'polygonOffsetClamp', number(factor), number(units), number(clamp));
    }
  };
  methodPrototypes.WEBGL_polygon_mode = {
    polygonModeWEBGL: function polygonModeWEBGL(face, mode) {
      var ctx = extensionReceiver(this, 'WEBGL_polygon_mode', arguments.length, 2);
      if (ctx) send(ctx, 'polygonMode', u32(face), u32(mode));
    }
  };
  for (var extensionName in methodPrototypes)
    define(methodPrototypes[extensionName], Symbol.toStringTag, { value: extensionName, configurable: true });
  P.getExtension = function(name) {
    var ctx = contextState(this);
    if (!arguments.length) throw new TypeError('WebGL extension name required');
    name = S(name);
    var reply = ctx.lost ? null : send(ctx, 'getExtension', name);
    if (reply === null) return null;
    var definition = parseJSON(reply), canonical = definition[0], constants = definition[1];
    if (canonical === 'WEBGL_lose_context') {
      if (!ctx.lossExtension) ctx.lossExtension = ctx.makeLossExtension(ctx);
      return ctx.lossExtension;
    }
    var registry = get(privateExtensions, ctx);
    if (!registry || registry.generation !== ctx.generation) {
      registry = { generation: ctx.generation, objects: create(null) };
      set(privateExtensions, ctx, registry);
    }
    if (registry.objects[canonical]) return registry.objects[canonical];
    var extension;
    if (methodPrototypes[canonical]) {
      extension = create(methodPrototypes[canonical]);
      set(methodOwners, extension, { name: canonical, context: ctx, generation: ctx.generation });
    } else extension = ctx.makeVertexExtension(ctx, canonical) || {};
    for (var i = 0; i < constants.length; ++i) {
      define(extension, constants[i][0], { value: constants[i][1], enumerable: true });
    }
    registry.objects[canonical] = extension;
    return extension;
  };
