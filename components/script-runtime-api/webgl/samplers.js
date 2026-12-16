// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  function WebGLSampler() { throw new TypeError('Illegal constructor'); }
  define(WebGLSampler.prototype, Symbol.toStringTag, { configurable: true, value: 'WebGLSampler' });
  globalThis.WebGLSampler = WebGLSampler;
  queryConstructors.sampler = WebGLSampler;

  var samplerMethods = WebGL2RenderingContext.prototype;
  samplerMethods.createSampler = function() {
    var ctx = feedbackContext(this, arguments.length, 0);
    return ctx.wrapQueryResult(ctx, 'sampler', ctx.lost ? '0' : send(ctx, 'createSampler'));
  };
  samplerMethods.bindSampler = function(unit, sampler) {
    var ctx = feedbackContext(this, arguments.length, 2);
    send(ctx, 'bindSampler', u32(unit), resourceId(ctx, sampler, 'sampler', true));
  };
  samplerMethods.isSampler = function(sampler) {
    var ctx = feedbackContext(this, arguments.length, 1);
    return send(ctx, 'isObject', 'sampler', resourceId(ctx, sampler, 'sampler', true)) === '1';
  };
  samplerMethods.deleteSampler = function(sampler) {
    var ctx = feedbackContext(this, arguments.length, 1);
    send(ctx, 'delete', 'sampler', resourceId(ctx, sampler, 'sampler', true));
  };
  samplerMethods.getSamplerParameter = function(sampler, pname) {
    var ctx = feedbackContext(this, arguments.length, 2);
    var reply = send(ctx, 'getSamplerParameter', resourceId(ctx, sampler, 'sampler'), u32(pname));
    return reply === null ? null : N(reply);
  };
  samplerMethods.samplerParameterf = function(sampler, pname, value) {
    var ctx = feedbackContext(this, arguments.length, 3);
    send(ctx, 'setSamplerParameter', resourceId(ctx, sampler, 'sampler'), u32(pname), number(value));
  };
  samplerMethods.samplerParameteri = function(sampler, pname, value) {
    var ctx = feedbackContext(this, arguments.length, 3);
    send(ctx, 'setSamplerParameter', resourceId(ctx, sampler, 'sampler'), u32(pname), i32(value));
  };
