(function() {
  var uaEventTrust = globalThis.__agentTimers.domEventTrust;
  var trustGet = WeakMap.prototype.get, trustSet = WeakMap.prototype.set;
  var trustApply = Reflect.apply;
  var eventNow = globalThis.__realmClock.now;
  var eventTimestamps = globalThis.__agentTimers.eventTimestamps;
  var defineEventProperty = Object.defineProperty;
  function getEventTrust() {
    var trusted = trustApply(trustGet, uaEventTrust, [this]);
    if (trusted === undefined) throw new evTypeError('Illegal invocation');
    return trusted;
  }
  function initializeEventState(event, trusted) {
    if (trustApply(trustGet, eventTimestamps, [event]) !== undefined)
      throw new evTypeError('Event is already initialized');
    trustApply(trustSet, eventTimestamps, [event, eventNow()]);
    trustApply(trustSet, uaEventTrust, [event, trusted]);
    defineEventProperty(event, 'isTrusted', { __proto__: null, enumerable: true, get: getEventTrust });
  }
  var nodeDispatch = globalThis.__agentTimers.domNodeDispatch;
  var mouseEvents = globalThis.__agentTimers.domMouseEvents;
  function clearUAEventTrust(event) {
    if (trustApply(trustGet, uaEventTrust, [event]) !== undefined) {
      trustApply(trustSet, uaEventTrust, [event, false]);
    }
  }
  function eventOpts(arg) {
    if (arg && typeof arg === 'object') {
      return { capture: !!arg.capture, once: !!arg.once, passive: !!arg.passive };
    }
    return { capture: !!arg, once: false, passive: false };
  }
  var evAdd = globalThis.__evAdd, evRemove = globalThis.__evRemove, evDispatch = globalThis.__evDispatch;
  var evComposed = globalThis.__evComposedPath, evNonPassive = globalThis.__evHasNonPassive;
  var evHasListeners = globalThis.__evHasListeners, evNewId = globalThis.__evNewId, evDrop = globalThis.__evDropObject;
  var eventTask = globalThis.__agentTimers.eventTask = globalThis.__evTask;
  var evSlice = String.prototype.slice;
  delete globalThis.__evAdd; delete globalThis.__evRemove; delete globalThis.__evDispatch;
  delete globalThis.__evComposedPath; delete globalThis.__evHasNonPassive;
  delete globalThis.__evHasListeners; delete globalThis.__evNewId; delete globalThis.__evDropObject;
  delete globalThis.__evTask;
  var evApply = Reflect.apply, evString = String, evCreate = Object.create, evSplit = String.prototype.split;
  var evTypeError = TypeError;
  var evGet = WeakMap.prototype.get, evSet = WeakMap.prototype.set;
  var targetKeys = globalThis.__agentTimers.eventTargetKeys;
  if (!targetKeys) targetKeys = globalThis.__agentTimers.eventTargetKeys = new WeakMap();
  var windows = globalThis.__agentTimers.eventWindows;
  if (!windows) {
    windows = globalThis.__agentTimers.eventWindows = evCreate(null);
    windows.make = function(target) { return new WeakRef(target); };
    windows.deref = WeakRef.prototype.deref;
    windows.live = evCreate(null);
  }
  var callbackState = globalThis.__agentTimers.eventCallbacks;
  if (!callbackState) {
    callbackState = globalThis.__agentTimers.eventCallbacks =
      { stores: new WeakMap(), next: 1 };
  }
  var callbackStores = callbackState.stores, EventWeakMap = WeakMap;
  var eventSlot = { __proto__: null, value: undefined };
  var listenerRealm = globalThis.__evListenerRealm;
  delete globalThis.__evListenerRealm;
  var slots = callbackState.slots || (callbackState.slots = evCreate(null));
  for (var rid in slots) if (!evApply(windows.deref, slots[rid], [])) delete slots[rid];
  slots[globalThis.__realmId || 0] = windows.make(eventSlot);
  function listenerSlot(callback) {
    var ref = slots[listenerRealm(callback)];
    return (ref && evApply(windows.deref, ref, [])) || eventSlot;
  }
  var dropRegistry = typeof FinalizationRegistry === 'function'
    ? new FinalizationRegistry(function(id) { evDrop(id); }) : null;
  var ownWindowKey = null;
  function windowKey() {
    if (ownWindowKey === null) {
      var id = evNewId();
      for (var old in windows.live) {
        if (evApply(windows.deref, windows.live[old], []) === undefined) delete windows.live[old];
      }
      ownWindowKey = 'w' + id; windows.live[id] = windows.make(globalThis);
    }
    return ownWindowKey;
  }
  function keyOf(target) {
    if (target === globalThis) return windowKey();
    var key = evApply(evGet, targetKeys, [target]);
    if (key !== undefined) return key;
    var id = evNewId();
    key = 'o' + id;
    if (dropRegistry) dropRegistry.register(target, id);
    evApply(evSet, targetKeys, [target, key]);
    return key;
  }
  function listenerToken(store, type, capture, callback) {
    if (!store) return undefined;
    for (var token in store) {
      var listener = store[token];
      if (listener.type === type && listener.capture === capture &&
          (listener.callback === callback || evApply(evGet, listener.aliases, [callback]))) return token;
    }
    return undefined;
  }
  function addListener(target, ref, type, callback, options) {
    type = evString(type);
    if (callback === null || callback === undefined) return;
    if (typeof callback !== 'function' && typeof callback !== 'object') {
      throw new evTypeError("Failed to execute 'addEventListener': parameter 2 is not of type 'EventListener'.");
    }
    var o = eventOpts(options);
    var store = evApply(evGet, callbackStores, [target]);
    if (listenerToken(store, type, o.capture, callback) !== undefined) return;
    var id = callbackState.next++;
    var flags = (o.capture ? 'c' : '') + (o.once ? 'o' : '') + (o.passive ? 'p' : '');
    if (evAdd(ref !== undefined ? ref : keyOf(target), type, evString(id), flags) === '1') {
      if (!store) { store = evCreate(null); evApply(evSet, callbackStores, [target, store]); }
      store[id] = { type: type, capture: o.capture, once: o.once, callback: callback, slot: listenerSlot(callback), aliases: new EventWeakMap() };
    }
  }
  function removeListener(target, ref, type, callback, options) {
    type = evString(type);
    if (callback === null || callback === undefined) return;
    var o = eventOpts(options);
    var store = evApply(evGet, callbackStores, [target]);
    var id = listenerToken(store, type, o.capture, callback);
    if (id === undefined) return;
    var removed = evRemove(ref !== undefined ? ref : keyOf(target), type, evString(id), o.capture ? '1' : '0');
    if (removed === '2') {
      delete store[id];
    }
  }
  var nodeOps = null;
  var pathObjects = null;
  function resolveKey(key, objectTarget) {
    var kind = key.charAt(0), rest = key.slice(1);
    if (kind === 'n') return nodeOps ? nodeOps.resolve(rest) : null;
    if (kind === 'w') {
      var ref = windows.live[rest];
      return (ref && evApply(windows.deref, ref, [])) || null;
    }
    if (pathObjects && pathObjects[key]) return pathObjects[key];
    return objectTarget;
  }
  var pending = new EventWeakMap(), evDelete = WeakMap.prototype.delete;
  function eventBits(c) {
    return (c.__stop ? 1 : 0) + (c.__stopImmediate ? 2 : 0) + (c.__canceled ? 4 : 0);
  }
  function evHook(op, a, b, c, d, e, f, g, related) {
    if (op === 'invoke') {
      var current = resolveKey(a, g);
      var store = current && evApply(evGet, callbackStores, [current]);
      var listener = store && store[b];
      if (!listener) return '0';
      var callback = listener.callback;
      if (listener.once) delete store[b];
      var target = d ? resolveKey(d, g) : null;
      c.target = target; c.srcElement = target; c.currentTarget = current;
      if (related) c.relatedTarget = resolveKey(related, g);
      var keep = e.indexOf('k') > 0;
      c.eventPhase = +e.charAt(0); c.__inPassive = e.indexOf('p') > 0; c.__eid = +f;
      var slot = listener.slot, previous = slot.value, exception, threw = 0;
      if (e.indexOf('s') < 0) slot.value = c;
      try {
        if (typeof callback === 'function') {
          evApply(callback, current, [c]);
        } else {
          var handler = callback.handleEvent;
          if (typeof handler !== 'function') throw new evTypeError('EventListener.handleEvent is not callable');
          evApply(handler, callback, [c]);
        }
      } catch (ex) {
        c.__listenerThrew = true;
        if (keep) { exception = ex; threw = 8; }
        else reportException(ex, '', 'Uncaught (in listener): ');
      } finally {
        if (keep) evApply(evSet, pending, [c, { slot: slot, previous: previous, exception: exception }]);
        else { slot.value = previous; c.__inPassive = false; }
      }
      return evString(eventBits(c) + threw);
    }
    if (op === 'finish') {
      var frame = evApply(evGet, pending, [b]);
      if (!frame) return evString(eventBits(b));
      evApply(evDelete, pending, [b]);
      try {
        if (a) reportException(frame.exception, '', 'Uncaught (in listener): ');
      } finally {
        frame.slot.value = frame.previous;
        b.__inPassive = false;
      }
      return evString(eventBits(b));
    }
    if (op === 'foreignCancel') {
      if (a.cancelable) { a.__canceled = true; a.defaultPrevented = true; }
      return a.__canceled ? '1' : '0';
    }
    return '';
  }
  function dispatchTo(target, ref, event, windowKey, activation, parents, source, related) {
    event.__dispatch = true;
    var flags = (event.bubbles ? 'b' : '') + (event.composed ? 'c' : '') + (event.__stop ? 's' : '') +
      (event.__stopImmediate ? 'i' : '') + (event.__canceled ? 'x' : '') + (activation ? 'a' : '');
    if (source === 'script') flags += 'j';
    if (source === 'host') flags += 'h';
    if (related) flags += 'r';
    var out = '00', savedPath = pathObjects, parentKeys = '';
    if (parents && parents.length) {
      pathObjects = evCreate(null);
      for (var p = 0; p < parents.length; p++) {
        var parentKey = keyOf(parents[p]);
        pathObjects[parentKey] = parents[p];
        parentKeys += (p ? ',' : '') + parentKey;
      }
    }
    try {
      out = evDispatch(ref !== undefined ? ref : keyOf(target), event, target, windowKey || '', evString(event.type), flags, evHook, parentKeys, related);
    } finally {
      pathObjects = savedPath;
      event.__dispatch = false; event.currentTarget = null; event.eventPhase = 0;
      event.__stop = false; event.__stopImmediate = false; event.__eid = 0;
      event.target = out.charAt(1) === '1' ? null : target;
      if (related && !event.target) event.relatedTarget = null;
      event.srcElement = event.target;
    }
    if (source === 'host' && out[2] === '@') return evApply(evSlice, out, [2]);
    if (out.length > 2 && nodeOps) {
      var node = resolveKey(evApply(evSlice, out, [3]));
      if (node) nodeOps.complete(out[2], node, event);
    }
    return out[0] !== '1';
  }
  function composedPathOf(event) {
    var id = event.__eid;
    if (!id) return [];
    var list = evComposed(evString(id));
    if (!list) return [];
    var keys = evApply(evSplit, list, [',']), out = [];
    for (var i = 0; i < keys.length; i++) {
      var entry = resolveKey(keys[i], event.currentTarget);
      if (entry) out[out.length] = entry;
    }
    return out;
  }
  globalThis.__agentTimers.eventHasListeners = function(target) {
    return evHasListeners(keyOf(target)) === '1';
  };
  Object.defineProperty(globalThis, '__rebindEventListener', { configurable: true, value: function(rawNode, token, replacement) {
    if (replacement === null || (typeof replacement !== 'function' && typeof replacement !== 'object')) return false;
    var target = resolveKey('n' + rawNode);
    var store = target && evApply(evGet, callbackStores, [target]);
    var listener = store && store[token];
    if (!listener) return false;
    var duplicate = listenerToken(store, listener.type, listener.capture, replacement);
    if (duplicate !== undefined && duplicate !== token) return false;
    if (listener.callback !== replacement) {
      evApply(evSet, listener.aliases, [listener.callback, true]);
      listener.callback = replacement;
      listener.slot = listenerSlot(replacement);
    }
    return true;
  } });
  Object.defineProperty(globalThis, '__eventCore', { configurable: true, writable: true, value: {
    add: addListener, remove: removeListener, dispatch: dispatchTo, composedPath: composedPathOf,
    initializeEventState: initializeEventState,
    windowKey: function() { return windowKey().slice(1); },
    hasNonPassive: function(ref, type, windowKey) { return evNonPassive(ref, evString(type), windowKey || '') === '1'; },
    currentEvent: function() { return eventSlot.value; },
    setNodeOps: function(ops) { nodeOps = ops; }
  } });
  function EventTarget() {}
  EventTarget.prototype.addEventListener = function(type, cb, opts) {
    addListener(this, undefined, type, cb, opts);
  };
  EventTarget.prototype.removeEventListener = function(type, cb, opts) {
    removeListener(this, undefined, type, cb, opts);
  };
  EventTarget.prototype.dispatchEvent = function(event) {
    if (event.__initialized === false || event.__dispatch) {
      throw new DOMException("The event is not initialized or is being dispatched.", "InvalidStateError");
    }
    clearUAEventTrust(event);
    var dispatcher = trustApply(trustGet, nodeDispatch, [this]);
    if (dispatcher) return trustApply(dispatcher, this, [event, 'script']);
    return dispatchTo(this, undefined, event, '', false);
  };
  globalThis.EventTarget = EventTarget;

  function Event(type, init) {
    initializeEventState(this, false);
    this.type = type;
    init = init || {};
    this.bubbles = !!init.bubbles;
    this.cancelable = !!init.cancelable;
    this.composed = !!init.composed;
    this.defaultPrevented = false;
    this.__canceled = false;
    this.__eid = 0;
    this.eventPhase = 0;
    this.target = null;
    this.currentTarget = null;
    this.__initialized = true;
  }
  defineEventProperty(Event.prototype, 'timeStamp', { configurable: true, enumerable: true,
    get: function() {
      var stamp = trustApply(trustGet, eventTimestamps, [this]);
      if (stamp === undefined) throw new evTypeError('Illegal invocation');
      return stamp;
    }
  });
  Event.prototype.preventDefault = function() {
    if (this.cancelable && !this.__inPassive) {
      this.__canceled = true;
      this.defaultPrevented = true;
    }
  };
  Object.defineProperty(Event.prototype, 'returnValue', {
    configurable: true,
    get: function() { return !this.__canceled; },
    set: function(v) { if (!v) { this.preventDefault(); } },
  });
  globalThis.Event = Event;

  function UIEvent(type, init) {
    Event.call(this, type, init);
    init = init || {};
    this.view = init.view || null;
    this.detail = Number(init.detail || 0);
  }
  UIEvent.prototype = Object.create(Event.prototype);
  UIEvent.prototype.constructor = UIEvent;
  globalThis.UIEvent = UIEvent;

  function initializeMouseEvent(type, init) {
    UIEvent.call(this, type, init);
    init = init || {};
    this.screenX = Number(init.screenX || 0);
    this.screenY = Number(init.screenY || 0);
    this.clientX = Number(init.clientX || 0);
    this.clientY = Number(init.clientY || 0);
    this.ctrlKey = !!init.ctrlKey;
    this.shiftKey = !!init.shiftKey;
    this.altKey = !!init.altKey;
    this.metaKey = !!init.metaKey;
    this.button = Number(init.button || 0);
    this.buttons = Number(init.buttons || 0);
    this.relatedTarget = init.relatedTarget || null;
  }
  function MouseEvent(type, init) {
    if (!new.target) throw new TypeError('MouseEvent requires new');
    trustApply(initializeMouseEvent, this, [type, init]);
    trustApply(trustSet, mouseEvents, [this, true]);
  }
  MouseEvent.prototype = Object.create(UIEvent.prototype);
  MouseEvent.prototype.constructor = MouseEvent;
  globalThis.MouseEvent = MouseEvent;

  function PointerEvent(type, init) {
    if (!new.target) throw new TypeError("PointerEvent requires new");
    trustApply(initializeMouseEvent, this, [type, init]);
    trustApply(trustSet, mouseEvents, [this, true]);
    init = init || {};
    this.pointerId = Number(init.pointerId || 0);
    this.width = Number(init.width || 1);
    this.height = Number(init.height || 1);
    this.pressure = Number(init.pressure || 0);
    this.tangentialPressure = Number(init.tangentialPressure || 0);
    this.tiltX = Number(init.tiltX || 0);
    this.tiltY = Number(init.tiltY || 0);
    this.twist = Number(init.twist || 0);
    this.pointerType = init.pointerType !== undefined ? String(init.pointerType) : '';
    this.isPrimary = !!init.isPrimary;
  }
  PointerEvent.prototype = Object.create(MouseEvent.prototype);
  PointerEvent.prototype.constructor = PointerEvent;
  globalThis.PointerEvent = PointerEvent;

  var WHEEL_MODE = { PIXEL: 0, LINE: 1, PAGE: 2 };
  function WheelEvent(type, init) {
    if (!new.target) throw new TypeError("WheelEvent requires new");
    trustApply(initializeMouseEvent, this, [type, init]);
    trustApply(trustSet, mouseEvents, [this, true]);
    init = init || {};
    this.deltaX = Number(init.deltaX || 0);
    this.deltaY = Number(init.deltaY || 0);
    this.deltaZ = Number(init.deltaZ || 0);
    this.deltaMode = Number(init.deltaMode || 0);
  }
  WheelEvent.prototype = Object.create(MouseEvent.prototype);
  WheelEvent.prototype.constructor = WheelEvent;
  WheelEvent.DOM_DELTA_PIXEL = WHEEL_MODE.PIXEL;
  WheelEvent.DOM_DELTA_LINE = WHEEL_MODE.LINE;
  WheelEvent.DOM_DELTA_PAGE = WHEEL_MODE.PAGE;
  globalThis.WheelEvent = WheelEvent;

  function FocusEvent(type, init) {
    UIEvent.call(this, type, init);
    this.relatedTarget = init && init.relatedTarget || null;
  }
  FocusEvent.prototype = Object.create(UIEvent.prototype);
  FocusEvent.prototype.constructor = FocusEvent;
  globalThis.FocusEvent = FocusEvent;

  function KeyboardEvent(type, init) {
    UIEvent.call(this, type, init);
    init = init || {};
    this.key = init.key !== undefined ? String(init.key) : '';
    this.code = init.code !== undefined ? String(init.code) : '';
    this.location = Number(init.location || 0);
    this.ctrlKey = !!init.ctrlKey;
    this.shiftKey = !!init.shiftKey;
    this.altKey = !!init.altKey;
    this.metaKey = !!init.metaKey;
    this.repeat = !!init.repeat;
    this.isComposing = !!init.isComposing;
    this.keyCode = init.keyCode >>> 0;
    this.charCode = init.charCode >>> 0;
    this.which = this.charCode || this.keyCode;
  }
  KeyboardEvent.prototype = Object.create(UIEvent.prototype);
  KeyboardEvent.prototype.constructor = KeyboardEvent;
  KeyboardEvent.prototype.getModifierState = function(k) {
    switch (String(k)) {
      case 'Control': return this.ctrlKey;
      case 'Shift': return this.shiftKey;
      case 'Alt': return this.altKey;
      case 'Meta': return this.metaKey;
      default: return false;
    }
  };
  globalThis.KeyboardEvent = KeyboardEvent;

  function Touch(init) {
    init = init || {};
    this.identifier = Number(init.identifier || 0);
    this.target = init.target || null;
    this.screenX = Number(init.screenX || 0);
    this.screenY = Number(init.screenY || 0);
    this.clientX = Number(init.clientX || 0);
    this.clientY = Number(init.clientY || 0);
    this.pageX = Number(init.pageX || 0);
    this.pageY = Number(init.pageY || 0);
    this.radiusX = Number(init.radiusX || 0);
    this.radiusY = Number(init.radiusY || 0);
    this.rotationAngle = Number(init.rotationAngle || 0);
    this.force = Number(init.force || 0);
  }
  globalThis.Touch = Touch;
  function makeTouchList(touches) {
    var list = { length: touches.length };
    for (var i = 0; i < touches.length; i++) { list[i] = touches[i]; }
    list.item = function(i) { return this[i] || null; };
    return list;
  }
  globalThis.TouchList = function() { return makeTouchList([]); };
  function TouchEvent(type, init) {
    UIEvent.call(this, type, init);
    init = init || {};
    this.touches = makeTouchList(init.touches || []);
    this.targetTouches = makeTouchList(init.targetTouches || []);
    this.changedTouches = makeTouchList(init.changedTouches || []);
    this.ctrlKey = !!init.ctrlKey;
    this.shiftKey = !!init.shiftKey;
    this.altKey = !!init.altKey;
    this.metaKey = !!init.metaKey;
  }
  TouchEvent.prototype = Object.create(UIEvent.prototype);
  TouchEvent.prototype.constructor = TouchEvent;
  globalThis.TouchEvent = TouchEvent;

  globalThis.addEventListener = function(type, cb, opts) {
    EventTarget.prototype.addEventListener.call(globalThis, type, cb, opts);
  };
  globalThis.removeEventListener = function(type, cb, opts) {
    EventTarget.prototype.removeEventListener.call(globalThis, type, cb, opts);
  };
  globalThis.dispatchEvent = function(event) {
    return EventTarget.prototype.dispatchEvent.call(globalThis, event);
  };
  var reporting = false;
  var reportString = String, reportError = Error;
  var reportConsole = globalThis.console && globalThis.console.error;
  var workerErrorSink = null;
  Object.defineProperty(globalThis, '__setWorkerErrorSink', {
    configurable: true, writable: true, enumerable: false,
    value: function(sink) {
      workerErrorSink = sink;
      delete globalThis.__setWorkerErrorSink;
    }
  });
  function reportException(ex, filename, label) {
    var msg = (ex && ex.message !== undefined) ? reportString(ex.message) : reportString(ex);
    if (!reporting) {
      reporting = true;
      try {
        var ev = new Event('error', { cancelable: true });
        trustApply(trustSet, uaEventTrust, [ev, true]);
        ev.message = msg;
        ev.error = ex;
        ev.filename = filename || '';
        ev.lineno = 0;
        ev.colno = 0;
        var notCanceled = dispatchTo(globalThis, undefined, ev, '', false);
        if (notCanceled && workerErrorSink) {
          workerErrorSink(msg, ev.filename, ev.lineno, ev.colno);
        }
      } catch (ignored) {
      }
      reporting = false;
    }
    if (reportConsole) {
      trustApply(reportConsole, undefined, [label + msg]);
    }
  }
  globalThis.__reportListenerException = function(ex) {
    reportException(ex, '', 'Uncaught (in listener): ');
  };
  globalThis.__reportTaskException = function(ex) {
    eventTask(function() { reportException(ex, '', 'Uncaught (in listener): '); }, 'checkpoint');
  };
  globalThis.__reportScriptException = function(message, filename) {
    reportException(new reportError(reportString(message)), reportString(filename || ''), 'Uncaught: ');
  };
  globalThis.__agentTimers.reportException = globalThis.__reportListenerException;
})();
