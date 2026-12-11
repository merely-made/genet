// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

// Installed inside the bootstrap closure so locations retain the private
// resource brand and dispatch through the receiver context's native sink.
var webglListIterator = Symbol.iterator;
function typedInput(value, arrayType, typeName) {
  if (value === null || (typeof value !== 'object' && typeof value !== 'function'))
    throw new TypeError('WebGL numeric list required');
  // Snapshot typed inputs, including shared backing buffers, into the
  // ordinary typed arrays the native bridge can copy on both engines.
  if (apply(typedArrayName, value, []) === typeName) return new arrayType(value);
  var iter = value[webglListIterator];
  if (typeof iter !== 'function') throw new TypeError('WebGL numeric list required');
  return new arrayType({ [webglListIterator]: function() { return apply(iter, value, []); } });
}
function installUniforms(P, P2) {
  var I32 = Int32Array, U32 = Uint32Array;
  function sourceRange(ctx, offset, length) {
    return ctx.profile === 2 ? [number(offset), u32(length)] : [0, 0];
  }
  function profile2Context(value) {
    var ctx = contextState(value);
    if (ctx.profile !== 2) throw new TypeError('WebGL2RenderingContext required');
    return ctx;
  }
  P.getUniformLocation = function(program, name) {
    var ctx = contextState(this);
    var id = send(ctx, 'getUniformLocation', resourceId(ctx, program, 'program'), S(name));
    return makeResource(ctx, WebGLUniformLocation, 'uniform', id);
  };
  P.getUniform = function(program, location) {
    var ctx = contextState(this);
    var reply = send(ctx, 'getUniform', resourceId(ctx, program, 'program'), resourceId(ctx, location, 'uniform'));
    if (reply === null) return null;
    var result = parseJSON(reply), data = result[1];
    if (result[0] === 'f') data = new F32(new U32(data).buffer);
    if (data.length === 1) return data[0];
    if (result[0] === 'i') return new I32(data);
    return result[0] === 'u' ? new U32(data) : data;
  };
  P.uniform1f = function(loc, x) {
    var ctx = contextState(this);
    send(ctx, 'uniform1f', resourceId(ctx, loc, 'uniform', true), number(x));
  };
  P.uniform2f = function(loc, x, y) {
    var ctx = contextState(this);
    send(ctx, 'uniform2f', resourceId(ctx, loc, 'uniform', true), number(x), number(y));
  };
  P.uniform3f = function(loc, x, y, z) {
    var ctx = contextState(this);
    send(ctx, 'uniform3f', resourceId(ctx, loc, 'uniform', true), number(x), number(y), number(z));
  };
  P.uniform4f = function(loc, x, y, z, w) {
    var ctx = contextState(this);
    send(ctx, 'uniform4f', resourceId(ctx, loc, 'uniform', true), number(x), number(y), number(z), number(w));
  };
  ['uniform1fv', 'uniform2fv', 'uniform3fv', 'uniform4fv'].forEach(function(name) {
    P[name] = function(loc, value) {
      var ctx = contextState(this), id = resourceId(ctx, loc, 'uniform', true);
      var data = typedInput(value, F32, 'Float32Array');
      send(ctx, name, id, data, ...sourceRange(ctx, arguments[2], arguments[3]));
    };
  });
  ['uniformMatrix2fv', 'uniformMatrix3fv', 'uniformMatrix4fv'].forEach(function(name) {
    P[name] = function(loc, transpose, value) {
      var ctx = contextState(this), id = resourceId(ctx, loc, 'uniform', true);
      var data = typedInput(value, F32, 'Float32Array');
      send(ctx, name, id, +!!transpose, data, ...sourceRange(ctx, arguments[3], arguments[4]));
    };
  });
  ['uniformMatrix2x3fv', 'uniformMatrix2x4fv', 'uniformMatrix3x2fv',
    'uniformMatrix3x4fv', 'uniformMatrix4x2fv', 'uniformMatrix4x3fv'].forEach(function(name) {
    P2[name] = function(loc, transpose, value) {
      var ctx = profile2Context(this);
      if (ctx.lost) return;
      var id = resourceId(ctx, loc, 'uniform', true), data = typedInput(value, F32, 'Float32Array');
      send(ctx, name, id, +!!transpose, data, ...sourceRange(ctx, arguments[3], arguments[4]));
    };
  });
  P.uniform1i = function(loc, x) {
    var ctx = contextState(this);
    send(ctx, 'uniform1i', resourceId(ctx, loc, 'uniform', true), i32(x));
  };
  P.uniform2i = function(loc, x, y) {
    var ctx = contextState(this);
    send(ctx, 'uniform2i', resourceId(ctx, loc, 'uniform', true), i32(x), i32(y));
  };
  P.uniform3i = function(loc, x, y, z) {
    var ctx = contextState(this);
    send(ctx, 'uniform3i', resourceId(ctx, loc, 'uniform', true), i32(x), i32(y), i32(z));
  };
  P.uniform4i = function(loc, x, y, z, w) {
    var ctx = contextState(this);
    send(ctx, 'uniform4i', resourceId(ctx, loc, 'uniform', true), i32(x), i32(y), i32(z), i32(w));
  };
  ['uniform1iv', 'uniform2iv', 'uniform3iv', 'uniform4iv'].forEach(function(name) {
    P[name] = function(loc, value) {
      var ctx = contextState(this), id = resourceId(ctx, loc, 'uniform', true);
      var data = typedInput(value, I32, 'Int32Array');
      send(ctx, name, id, bytes(data), ...sourceRange(ctx, arguments[2], arguments[3]));
    };
  });
  function setUnsigned(receiver, name, loc, values) {
    var ctx = profile2Context(receiver);
    if (ctx.lost) return;
    var id = resourceId(ctx, loc, 'uniform', true);
    for (var i = 0; i < values.length; ++i) values[i] = u32(values[i]);
    send(ctx, name, id, ...values);
  }
  P2.uniform1ui = function(loc, x) { setUnsigned(this, 'uniform1ui', loc, [x]); };
  P2.uniform2ui = function(loc, x, y) { setUnsigned(this, 'uniform2ui', loc, [x, y]); };
  P2.uniform3ui = function(loc, x, y, z) { setUnsigned(this, 'uniform3ui', loc, [x, y, z]); };
  P2.uniform4ui = function(loc, x, y, z, w) { setUnsigned(this, 'uniform4ui', loc, [x, y, z, w]); };
  ['uniform1uiv', 'uniform2uiv', 'uniform3uiv', 'uniform4uiv'].forEach(function(name) {
    P2[name] = function(loc, value) {
      var ctx = profile2Context(this);
      if (ctx.lost) return;
      var id = resourceId(ctx, loc, 'uniform', true), data = typedInput(value, U32, 'Uint32Array');
      send(ctx, name, id, bytes(data), ...sourceRange(ctx, arguments[2], arguments[3]));
    };
  });
}
