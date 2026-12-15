// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

(function() {
  // Shared across the agent's realms, then hidden with __agentTimers. Public
  // redispatch must clear trust even when a UA event came from another realm.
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
  // Shared EventTarget over the Rust listener registry (genet-events). The
  // registry owns listener order, phases, once/passive and the dispatch walk; a
  // callback itself stays here, on its target (a WeakMap entry keyed by the
  // wrapper), so a detached node and its listeners are collected together. The
  // realm's `evHook`, handed to every native dispatch, is how Rust runs one.
  function eventOpts(arg) {
    if (arg && typeof arg === 'object') {
      return { capture: !!arg.capture, once: !!arg.once, passive: !!arg.passive };
    }
    return { capture: !!arg, once: false, passive: false };
  }
  var evAdd = globalThis.__evAdd, evRemove = globalThis.__evRemove, evDispatch = globalThis.__evDispatch;
  var evComposed = globalThis.__evComposedPath, evNonPassive = globalThis.__evHasNonPassive;
  var evHasListeners = globalThis.__evHasListeners, evNewId = globalThis.__evNewId, evDrop = globalThis.__evDropObject;
  // A task the bootstrap queues itself runs its body through this, so the
  // events it fires are dispatched from a task (see `BOOTSTRAP_HANDOFFS`).
  var eventTask = globalThis.__agentTimers.eventTask = globalThis.__evTask;
  var evSlice = String.prototype.slice;
  delete globalThis.__evAdd; delete globalThis.__evRemove; delete globalThis.__evDispatch;
  delete globalThis.__evComposedPath; delete globalThis.__evHasNonPassive;
  delete globalThis.__evHasListeners; delete globalThis.__evNewId; delete globalThis.__evDropObject;
  delete globalThis.__evTask;
  var evApply = Reflect.apply, evString = String, evCreate = Object.create, evSplit = String.prototype.split;
  var evTypeError = TypeError;
  var evGet = WeakMap.prototype.get, evSet = WeakMap.prototype.set;
  // Agent-wide, so every realm names one window or EventTarget object by one key.
  var targetKeys = globalThis.__agentTimers.eventTargetKeys;
  if (!targetKeys) targetKeys = globalThis.__agentTimers.eventTargetKeys = new WeakMap();
  var windows = globalThis.__agentTimers.eventWindows;
  if (!windows) {
    // Windows are held weakly: a strong entry would keep a discarded browsing
    // context's realm alive for the agent's life. The first realm's WeakRef
    // makes every entry, so an entry does not hold its own window's realm.
    windows = globalThis.__agentTimers.eventWindows = evCreate(null);
    windows.make = function(target) { return new WeakRef(target); };
    windows.deref = WeakRef.prototype.deref;
    windows.live = evCreate(null);
  }
  // Agent-wide too: a node keeps its listeners when it is adopted into another
  // realm or its creation realm is discarded, and any realm's hook can run them.
  var callbackState = globalThis.__agentTimers.eventCallbacks;
  if (!callbackState) {
    callbackState = globalThis.__agentTimers.eventCallbacks =
      { stores: new WeakMap(), next: 1 };   // target -> {token: listener record}
  }
  var callbackStores = callbackState.stores, EventWeakMap = WeakMap;
  // Capture the callback's own slot before adoption or realm retirement.
  // Never read callback properties (especially handleEvent) at registration.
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
  // A window is named per realm, not per object: the WindowProxy outlives a
  // navigation, but its listeners belong to the page, so they must not.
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
  // `ref` is a node wrapper's reflector (the registry keys nodes by it); other
  // targets are keyed through `keyOf`.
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
  // The DOM bootstrap supplies what only it can: wrapping a node key and the
  // form activation behaviours.
  var nodeOps = null;
  // Platform objects on the current dispatch's path past its target (an
  // IndexedDB request's transaction and database), by key.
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
  // Rust-initiated callbacks. `invoke` runs one listener and reports the event's
  // flags back as a bitmask (1 stop, 2 stop-immediate, 4 canceled, 8 threw).
  // A `k` flag means Rust checkpoints after the listener: what it threw waits
  // here and the passive flag stays set until `finish`, which reports, clears
  // and returns the flags again. Passed to every native dispatch: Rust calls
  // back through the realm's own code.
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
        // IndexedDB aborts a transaction whose request listener threw.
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
  // `parents`: for a non-node target, the objects its event propagates to,
  // nearest first ("get the parent" of an IDBRequest is its transaction).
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
      // DOM clears the transient state after dispatch; `clearTargets` also
      // nulls the target of an event that ended inside a shadow tree.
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
    // `composed` decides whether this event escapes a shadow boundary. Read at
    // dispatch time to build the propagation path; false by default, which is
    // why a `click` script constructs without it stops at the shadow root.
    this.composed = !!init.composed;
    this.defaultPrevented = false;
    this.__canceled = false;
    this.__eid = 0;
    this.eventPhase = 0; // NONE until dispatch sets the phase
    this.target = null;
    this.currentTarget = null;
    // Initialized flag (DOM §dom-event-initevent). A constructed Event is
    // initialized; an event from document.createEvent() is NOT until initEvent()
    // runs — dispatchEvent throws InvalidStateError before then.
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
    // A passive listener (addEventListener {passive:true}) cannot cancel the
    // default action — preventDefault is a no-op while one is firing (DOM;
    // __inPassive is set around the listener call in dom.rs's `fire`).
    if (this.cancelable && !this.__inPassive) {
      this.__canceled = true;
      this.defaultPrevented = true;
    }
  };
  // Legacy alias: `event.returnValue = false` is preventDefault(); reading it
  // reflects whether the default is still allowed (DOM, Window event handlers).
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

  // PointerEvent extends MouseEvent (Pointer Events): pointer identity + geometry.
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

  // WheelEvent extends MouseEvent (CSSOM View / UI Events): scroll deltas.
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

  // KeyboardEvent extends UIEvent (UI Events): key identity + modifiers.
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

  // Touch + TouchList + TouchEvent (Touch Events). A Touch is a plain data
  // object (not an Event); TouchList is array-like; TouchEvent extends UIEvent
  // and carries the three touch lists plus the modifier flags.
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

  // The Window's listeners are registered against `globalThis` **itself**, not a
  // private EventTarget instance, so the window the registry puts at the top of
  // a connected node's path is the object `window.addEventListener` registers.
  //
  // The options argument is forwarded, so `{capture, once, passive}` reaches the
  // window too (dropping it silently made every window listener non-passive).
  globalThis.addEventListener = function(type, cb, opts) {
    EventTarget.prototype.addEventListener.call(globalThis, type, cb, opts);
  };
  globalThis.removeEventListener = function(type, cb, opts) {
    EventTarget.prototype.removeEventListener.call(globalThis, type, cb, opts);
  };
  globalThis.dispatchEvent = function(event) {
    return EventTarget.prototype.dispatchEvent.call(globalThis, event);
  };
  // "Report the exception" (HTML): fire an ErrorEvent-shaped `error` event at
  // the global, then fall back to the console. This is what a listener's
  // exception does instead of propagating out of dispatchEvent — and it is how
  // testharness.js notices: it does `addEventListener("error", …)` and reads
  // `message` / `error` / `filename` / `lineno` / `colno` to fail the running
  // test. Guard against recursion: a throwing error-listener must not re-enter.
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
        // A dedicated worker's unhandled error is also reported to its owner:
        // the sink is installed only by the worker scope.
        if (notCanceled && workerErrorSink) {
          workerErrorSink(msg, ev.filename, ev.lineno, ev.colno);
        }
      } catch (ignored) {
        // An error handler that itself threw: fall through to the console.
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
  // The timer/frame callback has returned. Its microtasks precede reporting;
  // the ensuing error event is itself a UA dispatch, not a script redispatch.
  globalThis.__reportTaskException = function(ex) {
    eventTask(function() { reportException(ex, '', 'Uncaught (in listener): '); }, 'checkpoint');
  };
  globalThis.__reportScriptException = function(message, filename) {
    reportException(new reportError(reportString(message)), reportString(filename || ''), 'Uncaught: ');
  };
  // The agent queue can report callback exceptions without consulting a public
  // global that an authored page may replace.
  globalThis.__agentTimers.reportException = globalThis.__reportListenerException;
})();
