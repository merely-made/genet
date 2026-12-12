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
    var extension = ctx.makeVertexExtension(ctx, canonical) || {};
    for (var i = 0; i < constants.length; ++i) {
      define(extension, constants[i][0], { value: constants[i][1], enumerable: true });
    }
    registry.objects[canonical] = extension;
    return extension;
  };
