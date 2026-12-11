// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  var blockElementSizes = { __proto__: null, Int16Array: 2, Uint16Array: 2, Float16Array: 2,
    Int32Array: 4, Uint32Array: 4, Float32Array: 4, Float64Array: 8, BigInt64Array: 8, BigUint64Array: 8 };
  function clientBytes(ctx, source, offset, length) {
    if (!isView(source)) throw new TypeError('WebGL compressed data requires an ArrayBufferView');
    var elementBytes = blockElementSizes[apply(typedArrayName, source, [])] || 1;
    return [new U8(bytes(source)), elementBytes, ctx.profile === 2 ? number(offset) : 0,
      ctx.profile === 2 ? u32(length) : 0];
  }
  function blockSource(ctx, source, offset, length) {
    if (ctx.profile === 2 && typeof source === 'number') return [1, i32(source), number(offset)];
    return [0, ...clientBytes(ctx, source, offset, length)];
  }
  P.bufferSubData = function(target, offset, data) {
    var ctx = contextState(this);
    if (arguments.length < 3) throw new TypeError('WebGL buffer subdata required');
    send(ctx, 'bufferSubData', u32(target), number(offset),
      ...clientBytes(ctx, data, arguments[3], arguments[4]));
  };
  P.compressedTexImage2D = function(target, level, format, width, height, border, data) {
    var ctx = contextState(this);
    if (arguments.length < 7) throw new TypeError('Compressed texture image required');
    send(ctx, 'compressedTextureImage', u32(target), i32(level), u32(format), i32(width), i32(height),
      1, i32(border), 0, ...blockSource(ctx, data, arguments[7], arguments[8]));
  };
  P.compressedTexSubImage2D = function(target, level, x, y, width, height, format, data) {
    var ctx = contextState(this);
    if (arguments.length < 8) throw new TypeError('Compressed texture subimage required');
    send(ctx, 'compressedTextureSubImage', u32(target), i32(level), u32(format), i32(x), i32(y), 0,
      i32(width), i32(height), 1, 0, ...blockSource(ctx, data, arguments[8], arguments[9]));
  };
  WebGL2RenderingContext.prototype.compressedTexImage3D = function(target, level, format, width, height, depth, border, data) {
    var ctx = contextState(this);
    if (ctx.profile !== 2 || arguments.length < 8) throw new TypeError('WebGL2 compressed texture image required');
    send(ctx, 'compressedTextureImage', u32(target), i32(level), u32(format), i32(width), i32(height),
      i32(depth), i32(border), 1, ...blockSource(ctx, data, arguments[8], arguments[9]));
  };
  WebGL2RenderingContext.prototype.compressedTexSubImage3D = function(target, level, x, y, z, width, height, depth, format, data) {
    var ctx = contextState(this);
    if (ctx.profile !== 2 || arguments.length < 10) throw new TypeError('WebGL2 compressed texture subimage required');
    send(ctx, 'compressedTextureSubImage', u32(target), i32(level), u32(format), i32(x), i32(y), i32(z),
      i32(width), i32(height), i32(depth), 1, ...blockSource(ctx, data, arguments[10], arguments[11]));
  };
  P.generateMipmap = function(target) { send(contextState(this), 'generateMipmap', u32(target)); };
