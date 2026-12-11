// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  define(P, 'COMPRESSED_TEXTURE_FORMATS', { value: 0x86A3, enumerable: true });
  define(WebGLRenderingContext, 'COMPRESSED_TEXTURE_FORMATS', { value: 0x86A3, enumerable: true });
  define(WebGL2RenderingContext, 'COMPRESSED_TEXTURE_FORMATS', { value: 0x86A3, enumerable: true });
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
