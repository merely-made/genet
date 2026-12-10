// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

  function WebGLSync() { throw new TypeError('Illegal constructor'); }
  define(WebGLSync.prototype, Symbol.toStringTag, { value: 'WebGLSync', configurable: true });
  globalThis.WebGLSync = WebGLSync;

  var syncConstants = {
    MAX_SERVER_WAIT_TIMEOUT: 0x9111, OBJECT_TYPE: 0x9112,
    SYNC_CONDITION: 0x9113, SYNC_STATUS: 0x9114, SYNC_FLAGS: 0x9115,
    SYNC_FENCE: 0x9116, SYNC_GPU_COMMANDS_COMPLETE: 0x9117, UNSIGNALED: 0x9118,
    SIGNALED: 0x9119, ALREADY_SIGNALED: 0x911A, TIMEOUT_EXPIRED: 0x911B,
    CONDITION_SATISFIED: 0x911C, WAIT_FAILED: 0x911D, SYNC_FLUSH_COMMANDS_BIT: 1,
    TIMEOUT_IGNORED: -1, MAX_CLIENT_WAIT_TIMEOUT_WEBGL: 0x9247
  };
  var syncMethods = WebGL2RenderingContext.prototype;
  for (var syncConstant in syncConstants) {
    define(WebGL2RenderingContext, syncConstant, { value: syncConstants[syncConstant], enumerable: true });
    define(syncMethods, syncConstant, { value: syncConstants[syncConstant], enumerable: true });
  }

  var syncRegistry = typeof FinalizationRegistry === 'function'
    ? new FinalizationRegistry(function(stale) {
      var ctx = stale.owner;
      if (ctx.life.live && !ctx.lost && ctx.generation === stale.generation)
        send(ctx, 'delete', 'sync', stale.id);
    }) : null;
  var registerSync = syncRegistry && FinalizationRegistry.prototype.register;
  var unregisterSync = syncRegistry && FinalizationRegistry.prototype.unregister;
  function syncContext(value, count, required) {
    var ctx = contextState(value);
    if (ctx.profile !== 2) throw new TypeError('WebGL2RenderingContext required');
    if (count < required) throw new TypeError('Missing WebGL sync argument');
    return ctx;
  }
  syncMethods.fenceSync = function(condition, flags) {
    var ctx = syncContext(this, arguments.length, 2);
    condition = u32(condition);
    flags = u32(flags);
    if (ctx.lost) return null;
    var sync = makeResource(ctx, WebGLSync, 'sync', send(ctx, 'fenceSync', condition, flags));
    if (sync !== null && syncRegistry)
      apply(registerSync, syncRegistry, [sync, get(resources, sync), sync]);
    return sync;
  };
  syncMethods.isSync = function(sync) {
    var ctx = syncContext(this, arguments.length, 1);
    var id = resourceId(ctx, sync, 'sync', true);
    return !ctx.lost && send(ctx, 'isObject', 'sync', id) === '1';
  };
  syncMethods.deleteSync = function(sync) {
    var ctx = syncContext(this, arguments.length, 1);
    var id = resourceId(ctx, sync, 'sync', true);
    if (ctx.lost || id === '0') return;
    send(ctx, 'delete', 'sync', id);
    if (id !== FOREIGN_ID && syncRegistry)
      apply(unregisterSync, syncRegistry, [sync]);
  };
  syncMethods.clientWaitSync = function(sync, flags, timeout) {
    var ctx = syncContext(this, arguments.length, 3);
    var id = resourceId(ctx, sync, 'sync');
    flags = u32(flags);
    timeout = number(timeout);
    var reply = ctx.lost ? null : send(ctx, 'clientWaitSync', id, flags, timeout);
    return reply === null ? syncConstants.WAIT_FAILED : N(reply);
  };
  syncMethods.waitSync = function(sync, flags, timeout) {
    var ctx = syncContext(this, arguments.length, 3);
    var id = resourceId(ctx, sync, 'sync');
    flags = u32(flags);
    timeout = number(timeout);
    if (!ctx.lost) send(ctx, 'waitSync', id, flags, timeout);
  };
  syncMethods.getSyncParameter = function(sync, pname) {
    var ctx = syncContext(this, arguments.length, 2);
    var id = resourceId(ctx, sync, 'sync');
    pname = u32(pname);
    var reply = ctx.lost ? null : send(ctx, 'getSyncParameter', id, pname);
    return reply === null ? null : N(reply);
  };
