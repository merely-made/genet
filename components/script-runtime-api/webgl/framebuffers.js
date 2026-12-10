// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

function installFramebuffers(P, P2) {
  P.createFramebuffer = function() {
    var ctx = contextState(this);
    return ctx.lost ? null : ctx.wrapQueryResult(ctx, 'framebuffer', send(ctx, 'createFramebuffer'));
  };
  P.bindFramebuffer = function(target, framebuffer) {
    var ctx = contextState(this);
    if (arguments.length < 2) throw new TypeError('Framebuffer target and object required');
    if (!ctx.lost) send(ctx, 'bindFramebuffer', u32(target), resourceId(ctx, framebuffer, 'framebuffer', true));
  };
  P.deleteFramebuffer = function(framebuffer) {
    var ctx = contextState(this);
    if (!arguments.length) throw new TypeError('Framebuffer object required');
    if (!ctx.lost) {
      var id = resourceId(ctx, framebuffer, 'framebuffer', true);
      send(ctx, 'delete', 'framebuffer', id);
      delete ctx.queryWrappers[id];
    }
  };
  P.isFramebuffer = function(framebuffer) {
    var ctx = contextState(this);
    if (!arguments.length) throw new TypeError('Framebuffer object required');
    return !ctx.lost && send(ctx, 'isObject', 'framebuffer', resourceId(ctx, framebuffer, 'framebuffer', true)) === '1';
  };
  P.checkFramebufferStatus = function(target) {
    var ctx = contextState(this);
    if (!arguments.length) throw new TypeError('Framebuffer target required');
    return N(send(ctx, 'checkFramebufferStatus', u32(target)));
  };
  P.framebufferTexture2D = function(target, attachment, textureTarget, texture, level) {
    var ctx = contextState(this);
    if (arguments.length < 5) throw new TypeError('Framebuffer texture image required');
    if (!ctx.lost) send(ctx, 'framebufferTexture2D', u32(target), u32(attachment), u32(textureTarget),
      resourceId(ctx, texture, 'texture', true), i32(level));
  };
  P2.framebufferTextureLayer = function(target, attachment, texture, level, layer) {
    var ctx = contextState(this);
    if (ctx.profile !== 2 || arguments.length < 5) throw new TypeError('WebGL2 framebuffer texture layer required');
    if (!ctx.lost) send(ctx, 'framebufferTextureLayer', u32(target), u32(attachment),
      resourceId(ctx, texture, 'texture', true), i32(level), i32(layer));
  };
}
