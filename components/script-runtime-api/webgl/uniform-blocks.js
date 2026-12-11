// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  var blockConstants = {
    UNIFORM_BUFFER: 0x8A11, UNIFORM_BUFFER_BINDING: 0x8A28,
    UNIFORM_BUFFER_START: 0x8A29, UNIFORM_BUFFER_SIZE: 0x8A2A,
    MAX_VERTEX_UNIFORM_COMPONENTS: 0x8B4A, MAX_FRAGMENT_UNIFORM_COMPONENTS: 0x8B49,
    MAX_VERTEX_UNIFORM_BLOCKS: 0x8A2B, MAX_FRAGMENT_UNIFORM_BLOCKS: 0x8A2D,
    MAX_COMBINED_UNIFORM_BLOCKS: 0x8A2E, MAX_UNIFORM_BUFFER_BINDINGS: 0x8A2F,
    MAX_UNIFORM_BLOCK_SIZE: 0x8A30, UNIFORM_BUFFER_OFFSET_ALIGNMENT: 0x8A34,
    ACTIVE_UNIFORM_BLOCKS: 0x8A36, UNIFORM_TYPE: 0x8A37, UNIFORM_SIZE: 0x8A38,
    UNIFORM_BLOCK_INDEX: 0x8A3A, UNIFORM_OFFSET: 0x8A3B, UNIFORM_ARRAY_STRIDE: 0x8A3C,
    UNIFORM_MATRIX_STRIDE: 0x8A3D, UNIFORM_IS_ROW_MAJOR: 0x8A3E, UNIFORM_BLOCK_BINDING: 0x8A3F,
    UNIFORM_BLOCK_DATA_SIZE: 0x8A40, UNIFORM_BLOCK_ACTIVE_UNIFORMS: 0x8A42,
    UNIFORM_BLOCK_ACTIVE_UNIFORM_INDICES: 0x8A43, UNIFORM_BLOCK_REFERENCED_BY_VERTEX_SHADER: 0x8A44,
    UNIFORM_BLOCK_REFERENCED_BY_FRAGMENT_SHADER: 0x8A46, INVALID_INDEX: 0xFFFFFFFF
  };
  var blockMethods = WebGL2RenderingContext.prototype;
  for (var blockConstant in blockConstants) {
    var blockDescriptor = { value: blockConstants[blockConstant], enumerable: true };
    define(WebGL2RenderingContext, blockConstant, blockDescriptor);
    define(blockMethods, blockConstant, blockDescriptor);
  }
  var stringifyUniforms = JSON.stringify;
  function uniformSequence(value, convert) {
    if (value === null || (typeof value !== 'object' && typeof value !== 'function')) {
      throw new TypeError('WebGL requires an iterable sequence');
    }
    var items = [];
    for (var item of value) items[items.length] = convert(item);
    return stringifyUniforms(items);
  }
  blockMethods.getUniformIndices = function(program, names) {
    var ctx = feedbackContext(this, arguments.length, 2);
    var id = resourceId(ctx, program, 'program');
    var reply = send(ctx, 'getUniformIndices', id, uniformSequence(names, S));
    return reply === null ? null : parseJSON(reply.slice(1));
  };
  blockMethods.getActiveUniforms = function(program, indices, pname) {
    var ctx = feedbackContext(this, arguments.length, 3);
    var id = resourceId(ctx, program, 'program');
    var reply = send(ctx, 'getActiveUniforms', id, uniformSequence(indices, u32), u32(pname));
    return reply === null ? null : parseJSON(reply)[1];
  };
  blockMethods.getUniformBlockIndex = function(program, name) {
    var ctx = feedbackContext(this, arguments.length, 2);
    var reply = send(ctx, 'getUniformBlockIndex', resourceId(ctx, program, 'program'), S(name));
    return reply === null ? blockConstants.INVALID_INDEX : N(reply);
  };
  blockMethods.getActiveUniformBlockParameter = function(program, index, pname) {
    var ctx = feedbackContext(this, arguments.length, 3);
    return decodeQuery(ctx, send(ctx, 'getActiveUniformBlockParameter',
      resourceId(ctx, program, 'program'), u32(index), u32(pname)));
  };
  blockMethods.getActiveUniformBlockName = function(program, index) {
    var ctx = feedbackContext(this, arguments.length, 2);
    return send(ctx, 'getActiveUniformBlockName', resourceId(ctx, program, 'program'), u32(index));
  };
  blockMethods.uniformBlockBinding = function(program, index, binding) {
    var ctx = feedbackContext(this, arguments.length, 3);
    send(ctx, 'uniformBlockBinding', resourceId(ctx, program, 'program'), u32(index), u32(binding));
  };
