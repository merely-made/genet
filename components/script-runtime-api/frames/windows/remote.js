(function() {
  'use strict';
  var wire = __scSerialize, read = __scDeserialize, send = __remoteReply;
  var normalize = __frameNormalize, events = __eventCore, queue = __queueTask;
  var eventTask = __agentTimers.eventTask, source = __remoteSource;
  var globals = globalThis, Fault = DOMException, define = Object.defineProperty;
  var navigateOpener = __navigateOpener;
  delete globals.__navigateOpener;
  delete globals.__remoteReply;
  delete globals.__remoteSource;

  function pack(message, options, transfer) {
    if (transfer === undefined && options && typeof options === 'object') transfer = options.transfer;
    return wire(message, transfer, true);
  }

  function denied() {
    throw new Fault('Cross-origin window access is denied', 'SecurityError');
  }

  function makeOpener() {
    var target = Object.create(null);
    var address = Object.create(null);
    define(address, 'href', { configurable: true, set: function(value) { send('navigate', String(value)); } });
    define(address, 'replace', { configurable: true, value: function replace(value) {
      send('replace', String(value));
    } });
    var location = new Proxy(address, {
      get: function(obj, key) {
        if (key === 'then' || typeof key === 'symbol') return undefined;
        if (key === 'replace') return obj.replace;
        return denied();
      },
      set: function(obj, key, value) {
        if (key !== 'href') return denied();
        obj.href = value;
        return true;
      },
      defineProperty: denied, deleteProperty: denied, setPrototypeOf: denied,
      preventExtensions: denied
    });
    define(target, 'closed', { get: function() { return disconnected; } });
    define(target, 'length', { get: function() { return openerLength; } });
    target.opener = null;
    target.postMessage = function postMessage(message, options, transfer) {
      var origin = normalize(options);
      send('post', pack(message, options, transfer), origin);
    };
    target.close = function close() { send('close'); };
    target.focus = function focus() { send('focus'); };
    target.blur = function blur() { send('blur'); };
    target.location = location;
    var view = new Proxy(target, {
      get: function(obj, key) {
        if (key === 'then' || typeof key === 'symbol') return undefined;
        if (key in obj) return obj[key];
        return denied();
      },
      set: function(obj, key, value) {
        if (key !== 'location') return denied();
        send('navigate', String(value));
        return true;
      },
      defineProperty: denied, deleteProperty: denied, setPrototypeOf: denied,
      preventExtensions: denied
    });
    target.self = target.window = target.parent = target.frames = target.top = view;
    return view;
  }

  var openerView, openerLength = 0, disconnected = false;
  define(globals, '__remoteWire', { configurable: true, value: pack });
  define(globals, '__remoteEvent', { configurable: true, value: function(kind, key, origin, data) {
    if (kind === 'navigate') { navigateOpener(key, origin, data); return; }
    if (kind === 'disconnect') {
      disconnected = true;
      openerLength = 0;
      openerView = null;
      return;
    }
    if (kind === 'length') { openerLength = +key; return; }
    if (kind === 'connect') {
      openerLength = +key;
      openerView = makeOpener();
      define(globals, 'opener', {
        enumerable: true, configurable: true,
        get: function() { return openerView; },
        set: function(value) {
          if (value === null) { openerView = null; send('disown'); }
          else define(globals, 'opener', { value: value, configurable: true, writable: true, enumerable: true });
        }
      });
      return;
    }
    var sender = key === '' ? openerView : source(key);
    if (!sender) return;
    queue(function() { eventTask(function() {
      var payload, options = { __proto__: null, origin: origin, source: sender };
      try { payload = read(data); } catch (err) {
        events.fire(globals, 'MessageEvent', 'messageerror', options);
        return;
      }
      var event = events.make('MessageEvent', 'message', options);
      events.find(event).data = payload;
      events.dispatch(globals, undefined, event, '', false);
    }); });
  } });
})();
