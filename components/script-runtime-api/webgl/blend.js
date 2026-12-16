// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

function exposeBlendConstants(constructor, target, constants) {
  for (var name in constants) {
    var descriptor = { value: constants[name], enumerable: true };
    define(constructor, name, descriptor);
    define(target, name, descriptor);
  }
}

var blendConstants = {
  SRC_COLOR: 0x0300, ONE_MINUS_SRC_COLOR: 0x0301,
  SRC_ALPHA: 0x0302, ONE_MINUS_SRC_ALPHA: 0x0303,
  DST_ALPHA: 0x0304, ONE_MINUS_DST_ALPHA: 0x0305,
  DST_COLOR: 0x0306, ONE_MINUS_DST_COLOR: 0x0307, SRC_ALPHA_SATURATE: 0x0308,
  CONSTANT_COLOR: 0x8001, ONE_MINUS_CONSTANT_COLOR: 0x8002,
  CONSTANT_ALPHA: 0x8003, ONE_MINUS_CONSTANT_ALPHA: 0x8004,
  BLEND_COLOR: 0x8005, FUNC_ADD: 0x8006,
  BLEND_EQUATION: 0x8009, BLEND_EQUATION_RGB: 0x8009, BLEND_EQUATION_ALPHA: 0x883D,
  FUNC_SUBTRACT: 0x800A, FUNC_REVERSE_SUBTRACT: 0x800B,
  BLEND_DST_RGB: 0x80C8, BLEND_SRC_RGB: 0x80C9, BLEND_DST_ALPHA: 0x80CA, BLEND_SRC_ALPHA: 0x80CB
};
exposeBlendConstants(WebGLRenderingContext, WebGLRenderingContext.prototype, blendConstants);
exposeBlendConstants(WebGL2RenderingContext, WebGL2RenderingContext.prototype, blendConstants);
exposeBlendConstants(WebGL2RenderingContext, WebGL2RenderingContext.prototype, { MIN: 0x8007, MAX: 0x8008 });

function installBlend(prototype) {
  prototype.blendColor = function(red, green, blue, alpha) {
    var ctx = contextState(this);
    if (arguments.length < 4) throw new TypeError('Four blend color channels are required');
    send(ctx, 'blendColor', number(red), number(green), number(blue), number(alpha));
  };
  prototype.blendEquation = function(mode) {
    var ctx = contextState(this);
    if (arguments.length < 1) throw new TypeError('Blend equation is required');
    send(ctx, 'blendEquation', u32(mode));
  };
  prototype.blendEquationSeparate = function(rgb, alpha) {
    var ctx = contextState(this);
    if (arguments.length < 2) throw new TypeError('RGB and alpha blend equations are required');
    send(ctx, 'blendEquationSeparate', u32(rgb), u32(alpha));
  };
  prototype.blendFunc = function(src, dst) {
    var ctx = contextState(this);
    if (arguments.length < 2) throw new TypeError('Source and destination blend factors are required');
    send(ctx, 'blendFunc', u32(src), u32(dst));
  };
  prototype.blendFuncSeparate = function(srcRGB, dstRGB, srcAlpha, dstAlpha) {
    var ctx = contextState(this);
    if (arguments.length < 4) throw new TypeError('Four blend factors are required');
    send(ctx, 'blendFuncSeparate', u32(srcRGB), u32(dstRGB), u32(srcAlpha), u32(dstAlpha));
  };
}
