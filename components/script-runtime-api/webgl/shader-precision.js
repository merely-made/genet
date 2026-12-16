// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  function WebGLShaderPrecisionFormat() { throw new TypeError('Illegal constructor'); }
  var precisionFormats = new W();
  ['rangeMin', 'rangeMax', 'precision'].forEach(function(name, index) {
    define(WebGLShaderPrecisionFormat.prototype, name, { enumerable: true, configurable: true,
      get: function() {
        var record = get(precisionFormats, this);
        if (!record) throw new TypeError('Illegal WebGLShaderPrecisionFormat receiver');
        return record[index];
      }
    });
  });
  define(WebGLShaderPrecisionFormat.prototype, Symbol.toStringTag,
    { value: 'WebGLShaderPrecisionFormat', configurable: true });
  globalThis.WebGLShaderPrecisionFormat = WebGLShaderPrecisionFormat;

  ['LOW_FLOAT', 'MEDIUM_FLOAT', 'HIGH_FLOAT', 'LOW_INT', 'MEDIUM_INT', 'HIGH_INT']
    .forEach(function(name, index) {
      define(P, name, { value: 0x8df0 + index, enumerable: true });
    });
  P.getShaderPrecisionFormat = function(shaderType, precisionType) {
    var ctx = contextState(this);
    if (arguments.length < 2) throw new TypeError('Shader stage and precision are required');
    shaderType = u32(shaderType);
    precisionType = u32(precisionType);
    if (ctx.lost) return null;
    var reply = send(ctx, 'getShaderPrecisionFormat', shaderType, precisionType);
    if (reply === null) return null;
    var result = create(WebGLShaderPrecisionFormat.prototype);
    set(precisionFormats, result, parseJSON(reply));
    return result;
  };
