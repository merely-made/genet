// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  function WebGLTransformFeedback() { throw new TypeError('Illegal constructor'); }
  define(WebGLTransformFeedback.prototype, Symbol.toStringTag, {
    value: 'WebGLTransformFeedback', configurable: true
  });
  globalThis.WebGLTransformFeedback = WebGLTransformFeedback;
  queryConstructors.transformFeedback = WebGLTransformFeedback;
  var feedbackConstants = {
    TRANSFORM_FEEDBACK_BUFFER_MODE: 0x8C7F,
    MAX_TRANSFORM_FEEDBACK_SEPARATE_COMPONENTS: 0x8C80,
    TRANSFORM_FEEDBACK_VARYINGS: 0x8C83, TRANSFORM_FEEDBACK_BUFFER_START: 0x8C84,
    TRANSFORM_FEEDBACK_BUFFER_SIZE: 0x8C85, TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN: 0x8C88,
    RASTERIZER_DISCARD: 0x8C89, MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS: 0x8C8A,
    MAX_TRANSFORM_FEEDBACK_SEPARATE_ATTRIBS: 0x8C8B, INTERLEAVED_ATTRIBS: 0x8C8C,
    SEPARATE_ATTRIBS: 0x8C8D, TRANSFORM_FEEDBACK_BUFFER: 0x8C8E,
    TRANSFORM_FEEDBACK_BUFFER_BINDING: 0x8C8F, TRANSFORM_FEEDBACK: 0x8E22,
    TRANSFORM_FEEDBACK_PAUSED: 0x8E23, TRANSFORM_FEEDBACK_ACTIVE: 0x8E24,
    TRANSFORM_FEEDBACK_BINDING: 0x8E25,
    COPY_READ_BUFFER: 0x8F36, COPY_READ_BUFFER_BINDING: 0x8F36,
    COPY_WRITE_BUFFER: 0x8F37, COPY_WRITE_BUFFER_BINDING: 0x8F37,
    STREAM_READ: 0x88E1, STREAM_COPY: 0x88E2, STATIC_READ: 0x88E5, STATIC_COPY: 0x88E6,
    DYNAMIC_READ: 0x88E9, DYNAMIC_COPY: 0x88EA
  };
  var feedbackMethods = WebGL2RenderingContext.prototype;
  var stringifyFeedback = JSON.stringify;
  for (var feedbackConstant in feedbackConstants) {
    define(WebGL2RenderingContext, feedbackConstant,
      { value: feedbackConstants[feedbackConstant], enumerable: true });
    define(feedbackMethods, feedbackConstant,
      { value: feedbackConstants[feedbackConstant], enumerable: true });
  }
  feedbackMethods.createTransformFeedback = function() {
    var ctx = feedbackContext(this, arguments.length, 0);
    return ctx.wrapQueryResult(ctx, 'transformFeedback', ctx.lost ? '0' : send(ctx, 'createTransformFeedback'));
  };
  feedbackMethods.bindTransformFeedback = function(target, object) {
    var ctx = feedbackContext(this, arguments.length, 2);
    send(ctx, 'bindTransformFeedback', u32(target), resourceId(ctx, object, 'transformFeedback', true));
  };
  feedbackMethods.isTransformFeedback = function(object) {
    var ctx = feedbackContext(this, arguments.length, 1);
    return send(ctx, 'isObject', 'transformFeedback', resourceId(ctx, object, 'transformFeedback', true)) === '1';
  };
  feedbackMethods.deleteTransformFeedback = function(object) {
    var ctx = feedbackContext(this, arguments.length, 1);
    send(ctx, 'delete', 'transformFeedback', resourceId(ctx, object, 'transformFeedback', true));
  };
  feedbackMethods.transformFeedbackVaryings = function(program, varyings, mode) {
    var ctx = feedbackContext(this, arguments.length, 3);
    var id = resourceId(ctx, program, 'program');
    var names = [];
    for (var name of varyings) names[names.length] = S(name);
    send(ctx, 'transformFeedbackVaryings', id, stringifyFeedback(names), u32(mode));
  };
  feedbackMethods.getTransformFeedbackVarying = function(program, index) {
    var ctx = feedbackContext(this, arguments.length, 2);
    return activeInfo(ctx, 'getTransformFeedbackVarying', program, index);
  };
  feedbackMethods.bindBufferBase = function(target, index, buffer) {
    var ctx = feedbackContext(this, arguments.length, 3);
    send(ctx, 'bindBufferBase', u32(target), u32(index), resourceId(ctx, buffer, 'buffer', true));
  };
  feedbackMethods.bindBufferRange = function(target, index, buffer, offset, size) {
    var ctx = feedbackContext(this, arguments.length, 5);
    send(ctx, 'bindBufferRange', u32(target), u32(index), resourceId(ctx, buffer, 'buffer', true),
      number(offset), number(size));
  };
  feedbackMethods.getIndexedParameter = function(target, index) {
    var ctx = feedbackContext(this, arguments.length, 2);
    return decodeQuery(ctx, send(ctx, 'getIndexedParameter', u32(target), u32(index)), 'buffer');
  };
  feedbackMethods.beginTransformFeedback = function(mode) {
    send(feedbackContext(this, arguments.length, 1), 'beginTransformFeedback', u32(mode));
  };
  feedbackMethods.endTransformFeedback = function() {
    send(feedbackContext(this, arguments.length, 0), 'endTransformFeedback');
  };
  feedbackMethods.pauseTransformFeedback = function() {
    send(feedbackContext(this, arguments.length, 0), 'pauseTransformFeedback');
  };
  feedbackMethods.resumeTransformFeedback = function() {
    send(feedbackContext(this, arguments.length, 0), 'resumeTransformFeedback');
  };
  feedbackMethods.getBufferSubData = function(target, offset, destination, dstOffset, length) {
    var ctx = feedbackContext(this, arguments.length, 3);
    var output = bufferViewBytes(destination);
    if (!output) throw new TypeError('WebGL buffer destination must be a view');
    var elementSize = bufferElementBytes(destination);
    var start = Math.trunc(number(dstOffset || 0)) * elementSize;
    var count = u32(length) * elementSize || output.length - start;
    var valid = start >= 0 && count >= 0 && start + count <= output.length;
    var data = send(ctx, 'getBufferSubData', u32(target), valid ? number(offset) : -1, valid ? count : 0);
    if (data !== null)
      for (var i = 0; i < data.length; i++) output[start + i] = apply(charCode, data, [i]);
  };
  feedbackMethods.copyBufferSubData = function(readTarget, writeTarget, readOffset, writeOffset, size) {
    send(feedbackContext(this, arguments.length, 5), 'copyBufferSubData', u32(readTarget), u32(writeTarget),
      number(readOffset), number(writeOffset), number(size));
  };

  feedbackMethods.drawArraysInstanced = function(mode, first, count, instances) {
    send(feedbackContext(this, arguments.length, 4), 'drawArraysInstanced',
      u32(mode), i32(first), i32(count), i32(instances));
  };

  function feedbackContext(receiver, count, required) {
    var ctx = contextState(receiver);
    if (ctx.profile !== 2) throw new TypeError('WebGL2RenderingContext required');
    if (count < required) throw new TypeError('Missing WebGL 2 argument');
    return ctx;
  }
