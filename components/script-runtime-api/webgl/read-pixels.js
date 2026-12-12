// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

var typedBuffer = O.getOwnPropertyDescriptor(O.getPrototypeOf(U8.prototype), 'buffer').get;
var typedByteOffset = O.getOwnPropertyDescriptor(O.getPrototypeOf(U8.prototype), 'byteOffset').get;

function installReadPixels(prototype) {
  prototype.readPixels = function(x, y, w, h, format, type, dst) {
    var ctx = contextState(this);
    var left = i32(x), bottom = i32(y), width = i32(w), height = i32(h);
    var pixelFormat = u32(format), pixelType = u32(type);
    if (dst != null && !isView(dst)) {
      if (ctx.profile !== 2 || arguments.length > 7) throw new TypeError('WebGL ArrayBufferView required');
      send(ctx, 'readPixels', left, bottom, width, height, pixelFormat, pixelType, number(dst), 3);
      return;
    }
    var name = dst == null ? null : apply(typedArrayName, dst, []);
    var kind = name === null ? 0 : 2;
    var elementBytes = 1;
    if (name === 'Uint8Array' || name === 'Uint8ClampedArray') kind = 1;
    if (name === 'Int32Array' || name === 'Uint32Array' || name === 'Float32Array') {
      kind = name === 'Int32Array' ? 4 : name === 'Uint32Array' ? 5 : 6;
      elementBytes = 4;
    }
    var offset = ctx.profile === 2 && arguments.length > 7
      ? (Math.trunc(number(arguments[7])) || 0) * elementBytes : 0;
    var length = 0, destBytes;
    if (kind === 1 || kind === 4 || kind === 5 || kind === 6) {
      length = apply(typedByteLength, dst, []);
      if (offset < 0 || offset > length) {
        kind = 2;
        length = 0;
      } else {
        length -= offset;
        destBytes = new U8(apply(typedBuffer, dst, []),
          apply(typedByteOffset, dst, []) + offset, length);
      }
    }
    var reply = send(ctx, 'readPixels', left, bottom, width, height, pixelFormat, pixelType,
      length, kind, destBytes);
    if (!reply) return;
    var start = reply.indexOf(';') + 1;
    var fields = reply.slice(0, start - 1).split(',');
    var xOffset = N(fields[0]) * (pixelFormat === 0x8D99 || pixelType === 0x1406 ? 16 : 4);
    var yOffset = N(fields[1]), rowBytes = N(fields[2]), stride = N(fields[3]);
    var rows = (reply.length - start) / rowBytes;
    for (var row = 0; row < rows; row++) {
      var dest = (yOffset + row) * stride + xOffset;
      for (var i = 0; i < rowBytes; i++) destBytes[dest + i] = apply(charCode, reply, [start++]);
    }
  };
}
