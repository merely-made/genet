// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  function WebGLQuery() { throw new TypeError('Illegal constructor'); }
  define(WebGLQuery.prototype, Symbol.toStringTag, { value: 'WebGLQuery', configurable: true });
  globalThis.WebGLQuery = WebGLQuery;
  queryConstructors.query = WebGLQuery;

  var queryMethods = WebGL2RenderingContext.prototype;
  var queryConstants = {
    ANY_SAMPLES_PASSED: 0x8C2F, ANY_SAMPLES_PASSED_CONSERVATIVE: 0x8D6A,
    TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN: 0x8C88,
    CURRENT_QUERY: 0x8865, QUERY_RESULT: 0x8866, QUERY_RESULT_AVAILABLE: 0x8867
  };
  for (var queryConstant in queryConstants) {
    define(WebGL2RenderingContext, queryConstant, { value: queryConstants[queryConstant], enumerable: true });
    define(queryMethods, queryConstant, { value: queryConstants[queryConstant], enumerable: true });
  }
  function queryContext(value, count, required) {
    var ctx = contextState(value);
    if (ctx.profile !== 2) throw new TypeError('WebGL2RenderingContext required');
    if (count < required) throw new TypeError('Missing WebGL query argument');
    return ctx;
  }
  queryMethods.createQuery = function() {
    var ctx = queryContext(this, arguments.length, 0);
    return ctx.lost ? null : ctx.wrapQueryResult(ctx, 'query', send(ctx, 'createQuery'));
  };
  queryMethods.deleteQuery = function(query) {
    var ctx = queryContext(this, arguments.length, 1);
    var id = resourceId(ctx, query, 'query', true);
    if (!ctx.lost) {
      send(ctx, 'delete', 'query', id);
      delete ctx.queryWrappers[id];
    }
  };
  queryMethods.isQuery = function(query) {
    var ctx = queryContext(this, arguments.length, 1);
    var id = resourceId(ctx, query, 'query', true);
    return !ctx.lost && send(ctx, 'isObject', 'query', id) === '1';
  };
  queryMethods.beginQuery = function(target, query) {
    var ctx = queryContext(this, arguments.length, 2);
    target = u32(target);
    var id = resourceId(ctx, query, 'query');
    if (!ctx.lost) send(ctx, 'beginQuery', target, id);
  };
  queryMethods.endQuery = function(target) {
    var ctx = queryContext(this, arguments.length, 1);
    target = u32(target);
    if (!ctx.lost) send(ctx, 'endQuery', target);
  };
  queryMethods.getQuery = function(target, pname) {
    var ctx = queryContext(this, arguments.length, 2);
    target = u32(target);
    pname = u32(pname);
    return ctx.lost ? null : ctx.wrapQueryResult(ctx, 'query', send(ctx, 'getQuery', target, pname));
  };
  queryMethods.getQueryParameter = function(query, pname) {
    var ctx = queryContext(this, arguments.length, 2);
    var id = resourceId(ctx, query, 'query');
    pname = u32(pname);
    return ctx.lost ? null : decodeQuery(ctx, send(ctx, 'getQueryParameter', id, pname), 'query');
  };
