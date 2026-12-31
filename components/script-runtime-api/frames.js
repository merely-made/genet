(function () {
  'use strict';
  var serializeRecord = __scSerializeRecord;
  var deserializeRecord = __scDeserializeRecord;
  var events = globalThis.__eventCore;
  var Port = MessagePort;
  var queueTask = globalThis.__queueTask;
  var eventTask = globalThis.__agentTimers.eventTask;
  var trace = __traceProtocol;
  var nextMessage = 0;
  var parseURL = URL.parse;
  var globals = globalThis;
  var define = Object.defineProperty;
  var steps = {
    __proto__: null,
    loadFrame: __loadFrameDocument, loadTop: __loadTopDocument,
    closeWindow: __finishWindowClose, teardown: __runFrameTeardown, navigate: __runNavigations
  };
  delete globals.__loadFrameDocument;
  delete globals.__loadTopDocument;
  delete globals.__finishWindowClose;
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
      var given = { __proto__: null, source: source, origin: origin };
      if (envelope === undefined) {
        events.fire(globals, 'MessageEvent', 'messageerror', given);
        return;
      }
      given.ports = Object.freeze(envelope.ports);
      var event = events.make('MessageEvent', 'message', given);
      events.find(event).data = envelope.data;
      events.dispatch(globals, undefined, event, '', false);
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
  var nativeOpen = globals.__openWindow, nativeClose = globals.__closeWindow;
  delete globals.__openWindow;
  delete globals.__closeWindow;
  var Fault = DOMException;
  events.windowBarsVisible = function() { return relation('popup') !== '1'; };
  define(unforgeable, 'name', {
    enumerable: true, configurable: true,
    get: function() { return relation('name'); },
    set: function(value) { relation('rename', `${value}`); }
  });
  define(globals, 'opener', {
    enumerable: true, configurable: true,
    get: function() { return relation('opener'); },
    set: function(value) {
      if (value === null) relation('disown');
      else define(this == null ? unforgeable : this, 'opener', { configurable: true, enumerable: true, writable: true, value: value });
    }
  });
  globals.open = function open(url = '', target = '_blank', features = '') {
    var result = nativeOpen(`${url}`, `${target}`, features === null ? '' : `${features}`);
    if (result === 'invalid') throw new Fault('Invalid URL', 'SyntaxError');
    return result;
  };
  globals.close = nativeClose;
  var discarded = false;
  define(globals, 'closed', {
    enumerable: true, configurable: true,
    get: function () { return discarded || relation('closed') !== false; }
  });
  define(globals, '__discardBrowsingContext', { value: function () {
    discarded = true;
    delete globals.__discardBrowsingContext;
  }});
  globalThis.postMessage = __realmPostMessage;
})();
