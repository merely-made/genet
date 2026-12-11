// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

var colorBufferConstants = { COLOR: 0x1800, READ_BUFFER: 0x0C02 };
for (var i = 0; i < 16; i++) {
  colorBufferConstants['COLOR_ATTACHMENT' + i] = 0x8CE0 + i;
  colorBufferConstants['DRAW_BUFFER' + i] = 0x8825 + i;
}
exposeRenderbufferEnums(WebGL2RenderingContext, colorBufferConstants);

var clearBufferI32 = Int32Array;
function colorBufferContext(value) {
  var ctx = contextState(value);
  if (ctx.profile !== 2) throw new TypeError('WebGL2RenderingContext required');
  return ctx;
}

var colorBufferPrototype = WebGL2RenderingContext.prototype;
colorBufferPrototype.drawBuffers = function(values) {
  var ctx = colorBufferContext(this);
  if (ctx.lost) return;
  send(ctx, 'drawBuffers', bytes(typedInput(values, U32, 'Uint32Array')));
};
colorBufferPrototype.readBuffer = function(buffer) {
  var ctx = colorBufferContext(this);
  if (ctx.lost) return;
  if (arguments.length === 0) throw new TypeError('Read buffer is required');
  send(ctx, 'readBuffer', u32(buffer));
};
colorBufferPrototype.blitFramebuffer = function(
  srcX0, srcY0, srcX1, srcY1, dstX0, dstY0, dstX1, dstY1, mask, filter
) {
  var ctx = colorBufferContext(this);
  if (ctx.lost) return;
  if (arguments.length < 10) throw new TypeError('Blit rectangles, mask, and filter are required');
  send(ctx, 'blitFramebuffer', i32(srcX0), i32(srcY0), i32(srcX1), i32(srcY1),
    i32(dstX0), i32(dstY0), i32(dstX1), i32(dstY1), u32(mask), u32(filter));
};
function typedClearBuffer(method, type, name) {
  return function(buffer, drawBuffer, values, srcOffset = 0) {
    var ctx = colorBufferContext(this);
    if (ctx.lost) return;
    if (arguments.length < 3) throw new TypeError('Clear buffer and values are required');
    send(ctx, method, u32(buffer), i32(drawBuffer),
      bytes(typedInput(values, type, name)), number(srcOffset), 0);
  };
}
colorBufferPrototype.clearBufferfv = typedClearBuffer('clearBufferfv', F32, 'Float32Array');
colorBufferPrototype.clearBufferiv = typedClearBuffer('clearBufferiv', clearBufferI32, 'Int32Array');
colorBufferPrototype.clearBufferuiv = typedClearBuffer('clearBufferuiv', U32, 'Uint32Array');
colorBufferPrototype.clearBufferfi = function(buffer, drawBuffer, depth, stencil) {
  var ctx = colorBufferContext(this);
  if (ctx.lost) return;
  if (arguments.length < 4) throw new TypeError('Clear buffer, depth, and stencil are required');
  send(ctx, 'clearBufferfi', u32(buffer), i32(drawBuffer), number(depth), i32(stencil));
};
