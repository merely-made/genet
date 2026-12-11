// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

function installTextureImages(P, P2) {
  var sampling = {
    TEXTURE_WRAP_R: 0x8072, TEXTURE_MIN_LOD: 0x813A, TEXTURE_MAX_LOD: 0x813B,
    TEXTURE_BASE_LEVEL: 0x813C, TEXTURE_MAX_LEVEL: 0x813D,
    TEXTURE_COMPARE_MODE: 0x884C, TEXTURE_COMPARE_FUNC: 0x884D, COMPARE_REF_TO_TEXTURE: 0x884E
  };
  for (var name in sampling) {
    define(WebGL2RenderingContext, name, { value: sampling[name], enumerable: true });
    define(P2, name, { value: sampling[name], enumerable: true });
  }
  var domSource;
  // Canvas image brands are installed later in the same realm bootstrap.
  agent.installWebGlImageSource = function(resolve) { domSource = resolve; };
  function snapshotWebGlCanvas(canvas) {
    var source = get(canvasContexts, canvas);
    if (!source) return undefined;
    if (!source.life.live || source.lost) return null;
    var pixels = send(source, 'snapshotCanvas');
    var width = source.width, height = source.height;
    if (!width || !height || pixels === null || pixels.length !== width * height * 4) return null;
    var data = new U8(pixels.length);
    for (var i = 0; i < data.length; ++i) data[i] = apply(charCode, pixels, [i]);
    return { width: width, height: height, data: data, premultiplied: !!(source.attributes[0] & 16) };
  }
  agent.snapshotWebGlCanvas = snapshotWebGlCanvas;
  var bufferKinds = { __proto__: null, Uint8Array: 1, Uint8ClampedArray: 1, Uint16Array: 2,
    Int8Array: 4, Int16Array: 5, Uint32Array: 6, Int32Array: 7, Float32Array: 8 };
  function typedPixels(value, offset) {
    if (value == null) return { args: [null, 0] };
    var kind = bufferKinds[apply(typedArrayName, value, [])] || 3;
    return { args: [new U8(bytes(value)), kind, offset] };
  }
  function resolveImage(ctx, value, shortForm, offset) {
    if (!shortForm && (value == null || isView(value))) return typedPixels(value, offset);
    if (!shortForm && ctx.profile === 2 && typeof value === 'number') return { args: [value, 12] };
    if (shortForm || ctx.profile === 2) {
      var snapshot = snapshotWebGlCanvas(value);
      if (snapshot === null) return { width: 0, height: 0, args: [null, 11] };
      if (snapshot) return {
        width: snapshot.width, height: snapshot.height,
        args: [snapshot.data, 9, snapshot.width, snapshot.height, snapshot.premultiplied ? 3 : 2]
      };
      if (domSource) return domSource(value);
    }
    throw new TypeError('Invalid WebGL texture source');
  }
  function upload(ctx, method, parameters, source) {
    try {
      send(ctx, method, ...parameters, ...source.args);
    } finally {
      if (source.release) source.release();
    }
  }
  function webgl2Context(value) {
    var ctx = contextState(value);
    if (ctx.profile !== 2) throw new TypeError('WebGL2RenderingContext required');
    return ctx;
  }
  P.texImage2D = function(target, level, internal, arg3, arg4, arg5) {
    var ctx = contextState(this), shortForm = arguments.length === 6;
    if (!shortForm && arguments.length < 9) throw new TypeError('Invalid texImage2D argument count');
    target = u32(target);
    level = i32(level);
    internal = u32(internal);
    var width = shortForm ? 0 : i32(arg3), height = shortForm ? 0 : i32(arg4);
    var border = shortForm ? 0 : i32(arg5);
    var format = u32(shortForm ? arg3 : arguments[6]), type = u32(shortForm ? arg4 : arguments[7]);
    var offset = !shortForm && ctx.profile === 2 ? number(arguments[9]) : 0;
    var source = resolveImage(ctx, shortForm ? arg5 : arguments[8], shortForm, offset);
    if (shortForm) { width = source.width; height = source.height; }
    upload(ctx, 'texImage2D', [target, level, internal, width, height, border, format, type], source);
  };
  P.texSubImage2D = function(target, level, x, y, arg4, arg5, arg6) {
    var ctx = contextState(this), shortForm = arguments.length === 7;
    if (!shortForm && arguments.length < 9) throw new TypeError('Invalid texSubImage2D argument count');
    target = u32(target);
    level = i32(level);
    x = i32(x);
    y = i32(y);
    var width = shortForm ? 0 : i32(arg4), height = shortForm ? 0 : i32(arg5);
    var format = u32(shortForm ? arg4 : arg6), type = u32(shortForm ? arg5 : arguments[7]);
    var offset = !shortForm && ctx.profile === 2 ? number(arguments[9]) : 0;
    var source = resolveImage(ctx, shortForm ? arg6 : arguments[8], shortForm, offset);
    if (shortForm) { width = source.width; height = source.height; }
    upload(ctx, 'texSubImage2D', [target, level, x, y, width, height, format, type], source);
  };
  P2.texStorage2D = function(target, levels, internal, width, height) {
    var ctx = webgl2Context(this);
    if (!ctx.lost) send(ctx, 'texStorage2D', u32(target), i32(levels), u32(internal), i32(width), i32(height));
  };
  P.getTexParameter = function(target, pname) {
    var ctx = contextState(this);
    return decodeQuery(ctx, send(ctx, 'getTexParameter', u32(target), u32(pname)), 'texture');
  };
  P.texParameteri = function(target, pname, param) {
    var ctx = contextState(this);
    if (!ctx.lost) send(ctx, 'setTexParameter', u32(target), u32(pname), i32(param));
  };
  P.texParameterf = function(target, pname, param) {
    var ctx = contextState(this);
    if (!ctx.lost) send(ctx, 'setTexParameter', u32(target), u32(pname), number(param));
  };
  P.copyTexImage2D = function(target, level, internal, x, y, width, height, border) {
    send(contextState(this), 'copyTexImage2D', u32(target), i32(level), u32(internal), i32(x), i32(y),
      i32(width), i32(height), i32(border));
  };
  P.copyTexSubImage2D = function(target, level, xOffset, yOffset, x, y, width, height) {
    send(contextState(this), 'copyTexSubImage2D', u32(target), i32(level), i32(xOffset), i32(yOffset),
      i32(x), i32(y), i32(width), i32(height));
  };
  P2.texImage3D = function(target, level, internal, width, height, depth, border, format, type, pixels) {
    var ctx = webgl2Context(this);
    if (ctx.lost) return;
    if (arguments.length < 10) throw new TypeError('Invalid texImage3D argument count');
    var parameters = [u32(target), i32(level), u32(internal), i32(width), i32(height), i32(depth),
      i32(border), u32(format), u32(type)];
    upload(ctx, 'texImage3D', parameters, resolveImage(ctx, pixels, false, number(arguments[10])));
  };
  P2.texSubImage3D = function(target, level, x, y, z, width, height, depth, format, type, pixels) {
    var ctx = webgl2Context(this);
    if (ctx.lost) return;
    if (arguments.length < 11) throw new TypeError('Invalid texSubImage3D argument count');
    var parameters = [u32(target), i32(level), i32(x), i32(y), i32(z), i32(width), i32(height), i32(depth),
      u32(format), u32(type)];
    upload(ctx, 'texSubImage3D', parameters, resolveImage(ctx, pixels, false, number(arguments[11])));
  };
  P2.texStorage3D = function(target, levels, internal, width, height, depth) {
    var ctx = webgl2Context(this);
    if (!ctx.lost)
      send(ctx, 'texStorage3D', u32(target), i32(levels), u32(internal), i32(width), i32(height), i32(depth));
  };
  P2.copyTexSubImage3D = function(target, level, xOffset, yOffset, zOffset, x, y, width, height) {
    var ctx = webgl2Context(this);
    if (!ctx.lost)
      send(ctx, 'copyTexSubImage3D', u32(target), i32(level), i32(xOffset), i32(yOffset), i32(zOffset),
        i32(x), i32(y), i32(width), i32(height));
  };
}
