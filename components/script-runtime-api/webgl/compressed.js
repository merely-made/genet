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
  var truncateOffset = Math.trunc;
  function sourceOffset(value) {
    // WebIDL unsigned long long. A negative remainder wraps above the
    // largest addressable view, so it can never name a valid subrange.
    return truncateOffset(number(value)) % 18446744073709551616 || 0;
  }
  function isBufferView(source) {
    // Some engines represent shared views separately from ordinary views.
    // Use the intrinsic brands, never a page-supplied buffer or tag.
    if (isView(source) || apply(typedArrayName, source, []) !== undefined) return true;
    if (!sharedBufferLength || source === null || typeof source !== 'object') return false;
    try { apply(bufferDataView, source, []); return true; } catch (_) { return false; }
  }
  function uploadBytes(buffer, start, size) {
    var view = new U8(buffer, start, size);
    // The native decoder expects an ordinary Uint8Array. Snapshot shared
    // memory only after selecting the window; leave readback views writable.
    if (sharedBufferLength) {
      try { apply(bufferLength, buffer, []); } catch (_) { return new U8(view); }
    }
    return view;
  }
  function bufferViewBytes(source, start = 0, count = 0, upload = false) {
    if (!isBufferView(source)) return null;
    var typed = apply(typedArrayName, source, []) !== undefined;
    var buffer = apply(typed ? bufferTyped : bufferDataView, source, []);
    var base = apply(typed ? bufferTypedOffset : bufferDataOffset, source, []);
    var size = apply(typed ? typedByteLength : bufferDataLength, source, []);
    if (start < 0 || start > size || count > size - start) return null;
    // A view, not a copy. The native decoder snapshots only this window,
    // even when the underlying Wasm memory spans several GiB.
    return upload ? uploadBytes(buffer, base + start, count || size - start)
                  : new U8(buffer, base + start, count || size - start);
  }
  function bufferElementBytes(source) { return blockElementSizes[apply(typedArrayName, source, [])] || 1; }
  function clientViewBytes(ctx, source, offset, length) {
    var stride = bufferElementBytes(source);
    var first = ctx.profile === 2 ? sourceOffset(offset) : 0;
    var count = ctx.profile === 2 ? u32(length) : 0;
    var view = bufferViewBytes(source, first * stride, count * stride, true);
    // Preserve invalid ranges for backend validation and error ordering.
    return view ? [view, stride, 0, 0] : [new U8(0), stride, first, count];
  }
  function blockSource(ctx, source, offset, length) {
    if (ctx.profile === 2 && typeof source === 'number') return [1, i32(source), number(offset)];
    if (!isBufferView(source)) throw new TypeError('WebGL compressed data requires an ArrayBufferView');
    return [0, ...clientViewBytes(ctx, source, offset, length)];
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
    var isSourceView = isBufferView(value);
    if (ctx.profile === 2 && arguments.length >= 4 && !isSourceView)
      throw new TypeError('WebGL buffer sub-range requires an ArrayBufferView');
    if (isSourceView) {
      usage = u32(usage);
      var stride = bufferElementBytes(value);
      var start = ctx.profile === 2 ? sourceOffset(arguments[3]) : 0;
      var count = ctx.profile === 2 ? u32(arguments[4]) : 0;
      var view = bufferViewBytes(value, start * stride, count * stride, true);
      send(ctx, 'bufferData', target, view, usage, view ? 1 : 3);
    } else {
      var kind = value == null ? 2 : 0;
      if (isRawBuffer(value)) { value = uploadBytes(value); kind = 1; }
      else if (kind === 0) value = number(value);
      send(ctx, 'bufferData', target, value, u32(usage), kind);
    }
  };
  P.bufferSubData = function(target, offset, data) {
    var ctx = contextState(this);
    if (arguments.length < 3) throw new TypeError('WebGL buffer subdata required');
    target = u32(target);
    offset = number(offset);
    var source;
    if (isBufferView(data)) source = clientViewBytes(ctx, data, arguments[3], arguments[4]);
    else {
      if (ctx.profile === 2 && arguments.length >= 4)
        throw new TypeError('WebGL buffer sub-range requires an ArrayBufferView');
      if (!isRawBuffer(data)) throw new TypeError('WebGL buffer source required');
      source = [uploadBytes(data), 1, 0, 0];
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
