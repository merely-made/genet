(function () {
  'use strict';
  var serializeRecord = __scSerializeRecord;
  var deserializeRecord = __scDeserializeRecord;
  var Message = MessageEvent;
  var Port = MessagePort;
  var queueTask = globalThis.__queueTask;
  var eventTask = globalThis.__agentTimers.eventTask;
  var dispatch = dispatchEvent;
  var trace = __traceProtocol;
  var nextMessage = 0;
  var parseURL = URL.parse;
  var globals = globalThis;
  var define = Object.defineProperty;
  var steps = {
    __proto__: null,
    loadFrame: __loadFrameDocument, loadTop: __loadTopDocument,
    completeDetachedLoad: __completeDetachedFrameLoad,
    teardown: __runFrameTeardown, navigate: __runNavigations
  };
  delete globals.__loadFrameDocument;
  delete globals.__loadTopDocument;
  delete globals.__completeDetachedFrameLoad;
  delete globals.__runFrameTeardown;
  delete globals.__runNavigations;
  define(globals, '__queueFrameStep', { configurable: true, value: function(name) {
    var step = steps[name];
    queueTask(function() { step(); });
  }});
  define(globals, '__frameSameReceiver', { value: function(receiver, global) {
    return receiver === undefined || receiver === null ? undefined : receiver === global;
  }});
  define(globals, '__frameNormalize', { value: function(options) {
    var origin = '/';
    if (typeof options === 'string') origin = options;
    else if (options && options.targetOrigin !== undefined) origin = String(options.targetOrigin);
    if (origin !== '*' && origin !== '/') {
      var parsed = parseURL(origin);
      if (!parsed) throw new DOMException('Invalid target origin', 'SyntaxError');
      origin = parsed.origin;
    }
    return origin;
  }});
  define(globals, '__frameSerialize', { value: function(message, options, transfer) {
    if (transfer === undefined && options && typeof options === 'object') transfer = options.transfer;
    var ports = [];
    if (transfer) for (var i = 0; i < transfer.length; i++) if (transfer[i] instanceof Port) ports.push(transfer[i]);
    return serializeRecord({data:message, ports:ports}, transfer);
  }});
  define(globals, '__frameDeliver', { value: function(record, source, origin) {
    var envelope, id = ++nextMessage;
    try { envelope = deserializeRecord(record); } catch (error) {}
    trace('post_message', 'enqueue', id);
    queueTask(function() { eventTask(function() {
      trace('post_message', 'deliver', id);
      if (envelope === undefined) {
        dispatch(new Message('messageerror', {source:source, origin:origin}));
        return;
      }
      var event = new Message('message', {ports:envelope.ports, source:source, origin:origin});
      define(event, 'data', {value:envelope.data, writable:true, enumerable:true, configurable:true});
      dispatch(event);
    }); });
  }});
  define(globals, '__frameIsWindowView', { value: function (receiver, global, view) {
    return receiver === global || (view !== undefined && receiver === view);
  }});

  var relation = __windowRelation;
  var platform = globalThis.__agentTimers.domDocumentPlatforms.get(document);
  if (platform) platform.embeddingFrame = function() { return relation('frameElement'); };
  define(globals, 'parent', {
    enumerable: true, configurable: true,
    get: function () { return relation('parent'); },
    set: function (value) {
      define(this, 'parent', {
        value: value, writable: true, enumerable: true, configurable: true
      });
    }
  });
  var unforgeable = typeof __windowProxyGlobal === 'object' && __windowProxyGlobal
    ? __windowProxyGlobal : globals;
  define(unforgeable, 'top', {
    enumerable: true, configurable: false,
    get: function () { return relation('top'); }
  });
  define(globals, 'frameElement', {
    enumerable: true, configurable: true,
    get: function () { return relation('frameElement'); }
  });
  globalThis.opener = null;
  define(globals, 'closed', { value: false, writable: false, enumerable: true, configurable: true });
  define(globals, '__discardBrowsingContext', { value: function () {
    define(globals, 'closed', { value: true, writable: false, enumerable: true, configurable: true });
    delete globals.__discardBrowsingContext;
  }});
  globalThis.postMessage = __realmPostMessage;
})();
