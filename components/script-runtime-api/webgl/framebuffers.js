// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

function WebGLRenderbuffer() { throw new TypeError('Illegal constructor'); }
globalThis.WebGLRenderbuffer = WebGLRenderbuffer;
// Install enums after bootstrap has wrapped the shared methods.
var renderbufferEnums = {
  RENDERBUFFER: 0x8D41, RENDERBUFFER_BINDING: 0x8CA7, MAX_RENDERBUFFER_SIZE: 0x84E8,
  RENDERBUFFER_WIDTH: 0x8D42, RENDERBUFFER_HEIGHT: 0x8D43, RENDERBUFFER_INTERNAL_FORMAT: 0x8D44,
  RENDERBUFFER_RED_SIZE: 0x8D50, RENDERBUFFER_GREEN_SIZE: 0x8D51, RENDERBUFFER_BLUE_SIZE: 0x8D52,
  RENDERBUFFER_ALPHA_SIZE: 0x8D53, RENDERBUFFER_DEPTH_SIZE: 0x8D54, RENDERBUFFER_STENCIL_SIZE: 0x8D55,
  RGBA4: 0x8056, RGB5_A1: 0x8057, RGB565: 0x8D62, DEPTH_COMPONENT16: 0x81A5,
  STENCIL_INDEX8: 0x8D48, DEPTH_STENCIL: 0x84F9, TEXTURE: 0x1702,
  FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE: 0x8CD0, FRAMEBUFFER_ATTACHMENT_OBJECT_NAME: 0x8CD1,
  FRAMEBUFFER_ATTACHMENT_TEXTURE_LEVEL: 0x8CD2, FRAMEBUFFER_ATTACHMENT_TEXTURE_CUBE_MAP_FACE: 0x8CD3,
  FRAMEBUFFER_INCOMPLETE_DIMENSIONS: 0x8CD9, FRAMEBUFFER_UNSUPPORTED: 0x8CDD,
  DEPTH_ATTACHMENT: 0x8D00, STENCIL_ATTACHMENT: 0x8D20, DEPTH_STENCIL_ATTACHMENT: 0x821A,
  RED_BITS: 0x0D52, GREEN_BITS: 0x0D53, BLUE_BITS: 0x0D54, ALPHA_BITS: 0x0D55,
  DEPTH_BITS: 0x0D56, STENCIL_BITS: 0x0D57, COLOR_CLEAR_VALUE: 0x0C22
};
var renderbufferEnums2 = {
  MAX_SAMPLES: 0x8D57, FRAMEBUFFER_INCOMPLETE_MULTISAMPLE: 0x8D56,
  RENDERBUFFER_SAMPLES: 0x8CAB, DEPTH_COMPONENT24: 0x81A6, DEPTH_COMPONENT32F: 0x8CAC,
  DEPTH24_STENCIL8: 0x88F0, DEPTH32F_STENCIL8: 0x8CAD, FRAMEBUFFER_DEFAULT: 0x8218,
  FLOAT_32_UNSIGNED_INT_24_8_REV: 0x8DAD,
  FRAMEBUFFER_ATTACHMENT_TEXTURE_LAYER: 0x8CD4, FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING: 0x8210,
  FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE: 0x8211, FRAMEBUFFER_ATTACHMENT_RED_SIZE: 0x8212,
  FRAMEBUFFER_ATTACHMENT_GREEN_SIZE: 0x8213, FRAMEBUFFER_ATTACHMENT_BLUE_SIZE: 0x8214,
  FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE: 0x8215, FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE: 0x8216,
  FRAMEBUFFER_ATTACHMENT_STENCIL_SIZE: 0x8217, SRGB: 0x8C40, UNSIGNED_NORMALIZED: 0x8C17,
  DEPTH: 0x1801, STENCIL: 0x1802, MAX_COLOR_ATTACHMENTS: 0x8CDF, MAX_DRAW_BUFFERS: 0x8824
};

function exposeRenderbufferEnums(constructor, constants) {
  for (var name in constants) {
    var descriptor = { value: constants[name], enumerable: true };
    if (!O.getOwnPropertyDescriptor(constructor, name)) define(constructor, name, descriptor);
    if (!O.getOwnPropertyDescriptor(constructor.prototype, name)) define(constructor.prototype, name, descriptor);
  }
}
exposeRenderbufferEnums(WebGLRenderingContext, renderbufferEnums);
exposeRenderbufferEnums(WebGL2RenderingContext, renderbufferEnums);
exposeRenderbufferEnums(WebGL2RenderingContext, renderbufferEnums2);

function installFramebuffers(P, P2) {
  var sampleCountsArray = Int32Array;
  P.sampleCoverage = function(value, invert) {
    var ctx = contextState(this);
    if (arguments.length < 2) throw new TypeError('Sample coverage and inversion are required');
    if (!ctx.lost) send(ctx, 'sampleCoverage', number(value), invert ? 1 : 0);
  };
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
  P2.invalidateFramebuffer = function(target, attachments) {
    var ctx = contextState(this);
    if (ctx.profile !== 2 || arguments.length < 2) throw new TypeError('WebGL2 framebuffer attachments required');
    if (!ctx.lost) send(ctx, 'invalidateFramebuffer', u32(target), bytes(typedInput(attachments, U32, 'Uint32Array')));
  };
  P2.invalidateSubFramebuffer = function(target, attachments, x, y, width, height) {
    var ctx = contextState(this);
    if (ctx.profile !== 2 || arguments.length < 6) throw new TypeError('WebGL2 framebuffer attachments and rectangle required');
    if (!ctx.lost) send(ctx, 'invalidateSubFramebuffer', u32(target), bytes(typedInput(attachments, U32, 'Uint32Array')),
      i32(x), i32(y), i32(width), i32(height));
  };
  P.createRenderbuffer = function() {
    var ctx = contextState(this);
    return ctx.lost ? null : ctx.wrapQueryResult(ctx, 'renderbuffer', send(ctx, 'createRenderbuffer'));
  };
  P.bindRenderbuffer = function(target, renderbuffer) {
    var ctx = contextState(this);
    if (arguments.length < 2) throw new TypeError('Renderbuffer target and object required');
    if (!ctx.lost) send(ctx, 'bindRenderbuffer', u32(target), resourceId(ctx, renderbuffer, 'renderbuffer', true));
  };
  P.deleteRenderbuffer = function(renderbuffer) {
    var ctx = contextState(this);
    if (!arguments.length) throw new TypeError('Renderbuffer object required');
    if (!ctx.lost) send(ctx, 'delete', 'renderbuffer', resourceId(ctx, renderbuffer, 'renderbuffer', true));
  };
  P.isRenderbuffer = function(renderbuffer) {
    var ctx = contextState(this);
    if (!arguments.length) throw new TypeError('Renderbuffer object required');
    return !ctx.lost && send(ctx, 'isObject', 'renderbuffer', resourceId(ctx, renderbuffer, 'renderbuffer', true)) === '1';
  };
  P.renderbufferStorage = function(target, internalFormat, width, height) {
    var ctx = contextState(this);
    if (arguments.length < 4) throw new TypeError('Renderbuffer storage format and dimensions required');
    if (!ctx.lost) send(ctx, 'renderbufferStorage', u32(target), u32(internalFormat), i32(width), i32(height));
  };
  P.getRenderbufferParameter = function(target, pname) {
    var ctx = contextState(this);
    if (arguments.length < 2) throw new TypeError('Renderbuffer target and parameter required');
    var reply = ctx.lost ? null : send(ctx, 'getRenderbufferParameter', u32(target), u32(pname));
    return reply === null ? null : N(reply);
  };
  P2.renderbufferStorageMultisample = function(target, samples, internalFormat, width, height) {
    var ctx = contextState(this);
    if (ctx.profile !== 2 || arguments.length < 5) throw new TypeError('Multisample renderbuffer storage required');
    if (!ctx.lost) send(ctx, 'renderbufferStorageMultisample',
      u32(target), i32(samples), u32(internalFormat), i32(width), i32(height));
  };
  P2.getInternalformatParameter = function(target, internalFormat, pname) {
    var ctx = contextState(this);
    if (ctx.profile !== 2 || arguments.length < 3) throw new TypeError('Internal renderbuffer format and parameter required');
    var reply = ctx.lost ? null : send(ctx, 'getInternalformatParameter', u32(target), u32(internalFormat), u32(pname));
    return reply === null ? null : new sampleCountsArray(parseJSON(reply.slice(1)));
  };
  P.framebufferRenderbuffer = function(target, attachment, renderbufferTarget, renderbuffer) {
    var ctx = contextState(this);
    if (arguments.length < 4) throw new TypeError('Framebuffer renderbuffer attachment required');
    if (!ctx.lost) send(ctx, 'framebufferRenderbuffer', u32(target), u32(attachment),
      u32(renderbufferTarget), resourceId(ctx, renderbuffer, 'renderbuffer', true));
  };
  P.getFramebufferAttachmentParameter = function(target, attachment, pname) {
    var ctx = contextState(this);
    if (arguments.length < 3) throw new TypeError('Framebuffer attachment and parameter required');
    if (ctx.lost) return null;
    target = u32(target); attachment = u32(attachment); pname = u32(pname);
    var reply = send(ctx, 'getFramebufferAttachmentParameter', target, attachment, pname);
    if (reply === null) return null;
    if (pname !== renderbufferEnums.FRAMEBUFFER_ATTACHMENT_OBJECT_NAME) return N(reply);
    var kind = N(send(ctx, 'getFramebufferAttachmentParameter', target, attachment,
      renderbufferEnums.FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE));
    return ctx.wrapQueryResult(ctx, kind === renderbufferEnums.RENDERBUFFER ? 'renderbuffer' : 'texture', reply);
  };
}
