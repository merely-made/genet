// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  var blockElementSizes = { __proto__: null, Int16Array: 2, Uint16Array: 2, Float16Array: 2,
    Int32Array: 4, Uint32Array: 4, Float32Array: 4, Float64Array: 8, BigInt64Array: 8, BigUint64Array: 8 };
  var bufferLength = O.getOwnPropertyDescriptor(AB.prototype, 'byteLength').get;
  var sharedBufferLength = typeof SharedArrayBuffer === 'function'
    ? O.getOwnPropertyDescriptor(SharedArrayBuffer.prototype, 'byteLength').get : null;
  var bufferTypedProto = O.getPrototypeOf(U8.prototype);
  var bufferTyped = O.getOwnPropertyDescriptor(bufferTypedProto, 'buffer').get;
  var bufferTypedOffset = O.getOwnPropertyDescriptor(bufferTypedProto, 'byteOffset').get;
  var bufferDataView = O.getOwnPropertyDescriptor(DataView.prototype, 'buffer').get;
  var bufferDataOffset = O.getOwnPropertyDescriptor(DataView.prototype, 'byteOffset').get;
  var bufferDataLength = O.getOwnPropertyDescriptor(DataView.prototype, 'byteLength').get;
  function bufferViewBytes(source) {
    if (apply(typedArrayName, source, []) !== undefined) {
      return new U8(apply(bufferTyped, source, []), apply(bufferTypedOffset, source, []),
        apply(typedByteLength, source, []));
    }
    var buffer;
    try { buffer = apply(bufferDataView, source, []); } catch (_) { return null; }
    return new U8(buffer, apply(bufferDataOffset, source, []), apply(bufferDataLength, source, []));
  }
  function bufferElementBytes(source) { return blockElementSizes[apply(typedArrayName, source, [])] || 1; }
  function clientViewBytes(ctx, source, view, offset, length) {
    return [new U8(view), bufferElementBytes(source), ctx.profile === 2 ? number(offset) : 0,
      ctx.profile === 2 ? u32(length) : 0];
  }
  function blockSource(ctx, source, offset, length) {
    if (ctx.profile === 2 && typeof source === 'number') return [1, i32(source), number(offset)];
    var view = bufferViewBytes(source);
    if (!view) throw new TypeError('WebGL compressed data requires an ArrayBufferView');
    return [0, ...clientViewBytes(ctx, source, view, offset, length)];
  }
  function isRawBuffer(source) {
    if (source === null || typeof source !== 'object') return false;
    try { apply(bufferLength, source, []); return true; } catch (_) {}
    if (!sharedBufferLength) return false;
    try { apply(sharedBufferLength, source, []); return true; } catch (_) { return false; }
  }
  P.bufferData = function(target, value, usage) {
    var ctx = contextState(this);
    if (arguments.length < 3) throw new TypeError('WebGL buffer data and usage required');
    target = u32(target);
    var kind = value === null || value === undefined ? 2 : 0;
    var view = kind === 2 ? null : bufferViewBytes(value);
    if (view) { value = new U8(view); kind = 1; }
    else if (isRawBuffer(value)) { value = new U8(new U8(value)); kind = 1; }
    else if (kind === 0) value = number(value);
    send(ctx, 'bufferData', target, value, u32(usage), kind);
  };
  P.bufferSubData = function(target, offset, data) {
    var ctx = contextState(this);
    if (arguments.length < 3) throw new TypeError('WebGL buffer subdata required');
    target = u32(target);
    offset = number(offset);
    var source, view = bufferViewBytes(data);
    if (view) source = clientViewBytes(ctx, data, view, arguments[3], arguments[4]);
    else {
      if (ctx.profile === 2 && arguments.length >= 4)
        throw new TypeError('WebGL buffer sub-range requires an ArrayBufferView');
      if (!isRawBuffer(data)) throw new TypeError('WebGL buffer source required');
      source = [new U8(new U8(data)), 1, 0, 0];
    }
    send(ctx, 'bufferSubData', target, offset, ...source);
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
