use script_engine_api::ScriptEngine;

pub(crate) fn install_messaging_surface<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.eval(MESSAGING_BOOTSTRAP)?;
    Ok(())
}

const MESSAGING_BOOTSTRAP: &str = r#"
(function() {
  var eventTask = globalThis.__agentTimers.eventTask, queueTask = globalThis.__queueTask;
  function defineTag(ctor, name) {
    if (typeof Symbol !== 'undefined' && Symbol.toStringTag) {
      ctor.prototype[Symbol.toStringTag] = name;
    }
  }

  function MessageEvent(type, init) {
    Event.call(this, type, init);
    init = init || {};
    this.data = init.data === undefined ? null : init.data;
    this.origin = init.origin === undefined ? '' : String(init.origin);
    this.lastEventId = init.lastEventId === undefined ? '' : String(init.lastEventId);
    this.source = init.source === undefined ? null : init.source;
    this.ports = Object.freeze((init.ports || []).slice());
  }
  MessageEvent.prototype = Object.create(Event.prototype);
  MessageEvent.prototype.constructor = MessageEvent;
  MessageEvent.prototype.initMessageEvent = function(type, bubbles, cancelable, data, origin, lastEventId, source, ports) {
    this.type = String(type);
    this.bubbles = !!bubbles;
    this.cancelable = !!cancelable;
    this.data = data === undefined ? null : data;
    this.origin = origin === undefined ? '' : String(origin);
    this.lastEventId = lastEventId === undefined ? '' : String(lastEventId);
    this.source = source === undefined ? null : source;
    this.ports = Object.freeze((ports || []).slice());
    this.__initialized = true;
  };
  defineTag(MessageEvent, 'MessageEvent');
  globalThis.MessageEvent = MessageEvent;

  function defineHandler(proto, type, onSet) {
    var slot = '_on' + type;
    Object.defineProperty(proto, 'on' + type, {
      configurable: true,
      enumerable: true,
      get: function() { return this[slot] || null; },
      set: function(fn) {
        if (this[slot]) this.removeEventListener(type, this[slot]);
        this[slot] = (typeof fn === 'function') ? fn : null;
        if (this[slot]) this.addEventListener(type, this[slot]);
        if (onSet) onSet.call(this);
      }
    });
  }

  function MessagePort() {
    EventTarget.call(this);
    this._peer = null;
    this._queue = [];
    this._enabled = false;
    this._closed = false;
    this._transferred = false;
    this._remote = null;
  }
  MessagePort.prototype = Object.create(EventTarget.prototype);
  MessagePort.prototype.constructor = MessagePort;

  function deliver(port, event) {
    queueTask(function() {
      eventTask(function() {
        if (port._closed) return;
        port.dispatchEvent(event);
      });
    });
  }
  function enable(port) {
    if (port._enabled) return;
    port._enabled = true;
    var pending = port._queue;
    port._queue = [];
    for (var i = 0; i < pending.length; i++) deliver(port, pending[i]);
  }

  MessagePort.prototype.start = function() { enable(this); };
  MessagePort.prototype.close = function() {
    this._closed = true;
    this._queue = [];
    if (this._peer) { this._peer._peer = null; this._peer = null; }
  };
  MessagePort.prototype.postMessage = function(message, transferOrOptions) {
    if (this._transferred) {
      throw new DOMException("The port is detached.", "InvalidStateError");
    }
    var transfer = normalizeTransfer(transferOrOptions);
    var ports = portsIn(transfer);
    for (var i = 0; i < ports.length; i++) {
      if (ports[i] === this) throw dataClone("The source port");
    }
    var peer = this._peer;
    if (peer && peer._remote !== null) {
      var payload = globalThis.__scSerialize(message, transfer, true);
      var minted = globalThis.__portTakePending();
      if (globalThis.__portForward(peer._remote, payload, minted.join(',')) === '0') {
        throw new DOMException('Worker message queue is full or closed.', 'QuotaExceededError');
      }
      return;
    }
    var data = globalThis.__structuredClone(message, transfer);
    if (!peer || peer._closed) return;
    var event = internalMessageEvent(data, { ports: ports, origin: '' });
    if (peer._enabled) deliver(peer, event); else peer._queue.push(event);
  };
  defineHandler(MessagePort.prototype, 'message', function() { enable(this); });
  defineHandler(MessagePort.prototype, 'messageerror', null);
  defineTag(MessagePort, 'MessagePort');
  globalThis.MessagePort = MessagePort;

  function internalMessageEvent(data, init) {
    var event = new MessageEvent('message', init);
    event.data = data;
    return event;
  }

  function dataClone(what) {
    return new DOMException(what + " could not be cloned.", "DataCloneError");
  }
  function normalizeTransfer(arg) {
    if (arg === undefined || arg === null) return undefined;
    if (typeof arg === 'object' && typeof arg.length === 'number') return arg;
    if (typeof arg === 'object' && arg.transfer !== undefined) return arg.transfer;
    return undefined;
  }
  function portsIn(transfer) {
    var out = [];
    if (!transfer) return out;
    for (var i = 0; i < transfer.length; i++) {
      if (transfer[i] instanceof MessagePort) out.push(transfer[i]);
    }
    return out;
  }

  var remoteStubs = {};
  var pendingPortIds = [];

  function remoteStub(id) {
    var p = new MessagePort();
    p._remote = id;
    remoteStubs[id] = p;
    return p;
  }
  globalThis.__portTakePending = function() {
    var ids = pendingPortIds;
    pendingPortIds = [];
    return ids;
  };
  function received(payload, token) {
    try {
      return internalMessageEvent(globalThis.__scDeserialize(payload, token), { origin: '' });
    } catch (e) {
      return new MessageEvent('messageerror', { origin: '' });
    }
  }
  globalThis.__portDeliver = function(id, payload, token) {
    var stub = remoteStubs[id];
    if (!stub) return;
    var target = stub._peer;
    if (!target || target._closed) return;
    if (target._remote !== null) {
      globalThis.__portForward(target._remote, payload, '', token === undefined ? '' : String(token));
      return;
    }
    var event = received(payload, token);
    if (target._enabled) deliver(target, event); else target._queue.push(event);
  };

  globalThis.__sc_registerTransferable({
    ctor: MessagePort,
    name: 'MessagePort',
    tag: 'port',
    transfer: function(port) {
      if (port._transferred) throw dataClone("An already-transferred MessagePort");
      port._transferred = true;
      queueTask(function() { if (!port._crossAgent) port._transferred = false; });
      return port;
    },
    serialize: function(port) {
      var id = String(globalThis.__portAllocId());
      port._crossAgent = true;
      var queued = [];
      for (var i = 0; i < port._queue.length; i++) {
        queued.push(globalThis.__scSerialize(port._queue[i].data));
      }
      port._queue = [];
      var peer = port._peer;
      var stub = remoteStub(id);
      if (peer) { peer._peer = stub; stub._peer = peer; }
      port._peer = null;
      port._closed = true;
      pendingPortIds.push(id);
      return { id: id, q: queued };
    },
    deserialize: function(rec) {
      var p = new MessagePort();
      var stub = remoteStub(rec.id);
      p._peer = stub;
      stub._peer = p;
      for (var i = 0; i < rec.q.length; i++) {
        p._queue.push(received(rec.q[i]));
      }
      return p;
    }
  });

  function MessageChannel() {
    var a = new MessagePort(), b = new MessagePort();
    a._peer = b; b._peer = a;
    this.port1 = a;
    this.port2 = b;
  }
  defineTag(MessageChannel, 'MessageChannel');
  globalThis.MessageChannel = MessageChannel;

  var channels = {};
  function BroadcastChannel(name) {
    if (arguments.length === 0) throw new TypeError("BroadcastChannel requires a name");
    EventTarget.call(this);
    this._name = String(name);
    this._closed = false;
    (channels[this._name] || (channels[this._name] = [])).push(this);
  }
  BroadcastChannel.prototype = Object.create(EventTarget.prototype);
  BroadcastChannel.prototype.constructor = BroadcastChannel;
  Object.defineProperty(BroadcastChannel.prototype, 'name', {
    configurable: true, enumerable: true, get: function() { return this._name; }
  });
  BroadcastChannel.prototype.postMessage = function(message) {
    if (this._closed) throw new DOMException("The channel is closed.", "InvalidStateError");
    var peers = (channels[this._name] || []).slice();
    var self_ = this;
    for (var i = 0; i < peers.length; i++) {
      (function(peer) {
        if (peer === self_ || peer._closed) return;
        var data = globalThis.__structuredClone(message);
        queueTask(function() {
          eventTask(function() {
            if (peer._closed) return;
            peer.dispatchEvent(internalMessageEvent(data, { origin: originOfDocument() }));
          });
        });
      })(peers[i]);
    }
  };
  BroadcastChannel.prototype.close = function() {
    this._closed = true;
    var list = channels[this._name];
    if (!list) return;
    var i = list.indexOf(this);
    if (i !== -1) list.splice(i, 1);
  };
  defineHandler(BroadcastChannel.prototype, 'message', null);
  defineHandler(BroadcastChannel.prototype, 'messageerror', null);
  defineTag(BroadcastChannel, 'BroadcastChannel');
  globalThis.BroadcastChannel = BroadcastChannel;

  function originOfDocument() {
    var loc = globalThis.location;
    if (!loc || !loc.origin || loc.origin === 'null') return '';
    return loc.origin;
  }

  var nextMessageId = 1;
  globalThis.postMessage = function(message, targetOriginOrOptions, transfer) {
    var targetOrigin = '*';
    if (typeof targetOriginOrOptions === 'string') {
      targetOrigin = targetOriginOrOptions;
    } else if (targetOriginOrOptions && typeof targetOriginOrOptions === 'object') {
      if (targetOriginOrOptions.targetOrigin !== undefined) targetOrigin = String(targetOriginOrOptions.targetOrigin);
      if (transfer === undefined) transfer = targetOriginOrOptions.transfer;
    }
    if (targetOrigin !== '*' && targetOrigin !== '/') {
      var parsed = globalThis.URL && globalThis.URL.parse ? globalThis.URL.parse(targetOrigin) : null;
      if (!parsed) throw new DOMException("Invalid target origin '" + targetOrigin + "'.", "SyntaxError");
    }
    var ports = portsIn(transfer);
    var data = globalThis.__structuredClone(message, transfer);
    var id = String(nextMessageId++);
    __traceProtocol('post_message', 'enqueue', id);
    if (!targetOriginPermits(targetOrigin)) return;
    queueTask(function() {
      eventTask(function() {
        __traceProtocol('post_message', 'deliver', id);
        dispatchEvent(internalMessageEvent(data, {
          origin: originOfDocument(), source: globalThis, ports: ports
        }));
      });
    });
  };

  function targetOriginPermits(targetOrigin) {
    if (targetOrigin === '*' || targetOrigin === '/') return true;
    var here = originOfDocument();
    if (!here) return false;
    var parsed = globalThis.URL && globalThis.URL.parse
      ? globalThis.URL.parse(targetOrigin)
      : null;
    return !!parsed && parsed.origin === here;
  }
  defineHandler(globalThis, 'message', null);
  defineHandler(globalThis, 'messageerror', null);

  globalThis.__normalizeTransfer = normalizeTransfer;
  globalThis.__defineEventHandler = defineHandler;
  globalThis.__internalMessageEvent = internalMessageEvent;
})();
"#;
