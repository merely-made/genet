(function() {
  var eventCore = globalThis.__eventCore, records = eventCore.records, eventIdl = globalThis.__webIdl;
  var nodeDispatch = globalThis.__agentTimers.domNodeDispatch;
  var signals = null, SCROLLS = { __proto__: null, touchstart: 1, touchmove: 1, wheel: 1, mousewheel: 1 };
  function isDictionary(arg) { return arg !== null && typeof arg === 'object' || typeof arg === 'function'; }
  function captures(arg) { return !!(isDictionary(arg) ? arg.capture : arg); }
  function listenerOptions(arg) {
    var o = { capture: false, once: false, passive: undefined, signal: undefined };
    if (!isDictionary(arg)) {
      o.capture = !!arg;
      return o;
    }
    o.capture = !!arg.capture;
    o.once = !!arg.once;
    var passive = arg.passive, signal = arg.signal;
    if (passive !== undefined) o.passive = !!passive;
    if (signal !== undefined && signals !== null) {
      if (!signals.isSignal(signal)) throw new evTypeError('The signal of a listener is not an AbortSignal');
      o.signal = signal;
    }
    return o;
  }
  function isPassiveByDefault(target, type) {
    return SCROLLS[type] === 1 && nodeOps !== null && (target === globalThis || nodeOps.holdsPage(target));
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
  var evErase = globalThis.__evErase;
  delete globalThis.__evErase;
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
  var listenerNotices = globalThis.__agentTimers.eventListenerNotices;
  if (!listenerNotices) listenerNotices = globalThis.__agentTimers.eventListenerNotices = new WeakMap();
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
  var handlerSync = null;
  function syncHandlers() { if (handlerSync !== null) handlerSync(); }
  function addListener(target, ref, type, callback, options) {
    syncHandlers();
    type = evString(type);
    var isEmpty = callback === null || callback === undefined;
    if (!isEmpty && typeof callback !== 'function' && typeof callback !== 'object') {
      throw new evTypeError("Failed to execute 'addEventListener': parameter 2 is not of type 'EventListener'.");
    }
    var o = listenerOptions(options);
    if (isEmpty || o.signal && signals.isAborted(o.signal)) return;
    if (o.passive === undefined) o.passive = isPassiveByDefault(target, type);
    var store = evApply(evGet, callbackStores, [target]);
    if (listenerToken(store, type, o.capture, callback) !== undefined) return;
    var id = callbackState.next++;
    var flags = (o.capture ? 'c' : '') + (o.once ? 'o' : '') + (o.passive ? 'p' : '');
    if (evAdd(ref !== undefined ? ref : keyOf(target), type, evString(id), flags) === '1') {
      if (!store) { store = evCreate(null); evApply(evSet, callbackStores, [target, store]); }
      store[id] = { type: type, capture: o.capture, once: o.once, callback: callback, slot: listenerSlot(callback), aliases: new EventWeakMap() };
      var notice = evApply(evGet, listenerNotices, [target]);
      if (notice) notice();
      if (o.signal) signals.addAbortAlgorithm(o.signal, function() { dropListener(target, ref, store, id); });
    }
  }
  function dropListener(target, ref, store, id) {
    var listener = store[id];
    if (!listener) return;
    var removed = evRemove(ref !== undefined ? ref : keyOf(target), listener.type, evString(id), listener.capture ? '1' : '0');
    if (removed === '2') delete store[id];
  }
  function removeListener(target, ref, type, callback, options) {
    type = evString(type);
    var capture = captures(options);
    if (callback === null || callback === undefined) return;
    var store = evApply(evGet, callbackStores, [target]);
    var id = listenerToken(store, type, capture, callback);
    if (id !== undefined) dropListener(target, ref, store, id);
  }
  function eraseListeners(target, ref) {
    evErase(ref !== undefined ? ref : keyOf(target));
    evApply(evDelete, callbackStores, [target]);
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
  function eventBits(state) {
    return (state.isStopped ? 1 : 0) + (state.isStoppedNow ? 2 : 0) + (state.isCanceled ? 4 : 0);
  }
  function evHook(op, a, b, c, d, e, f, g, related) {
    if (op === 'invoke') {
      var state = records.get(c);
      var current = resolveKey(a, g);
      var store = current && evApply(evGet, callbackStores, [current]);
      var listener = store && store[b];
      if (!listener) return '0';
      var callback = listener.callback, originalType = state.type;
      state.type = listener.type;
      if (listener.once) delete store[b];
      state.target = d ? state.standIn || resolveKey(d, g) : null;
      state.currentTarget = current;
      if (related) state.relatedTarget = resolveKey(related, g);
      var keep = e.indexOf('k') > 0;
      state.eventPhase = +e.charAt(0); state.isPassive = e.indexOf('p') > 0; state.dispatchId = +f;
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
        state.listenerThrew = true;
        if (keep) { exception = ex; threw = 8; }
        else reportException(ex, '', 'Uncaught (in listener): ');
      } finally {
        if (keep) evApply(evSet, pending, [c, { slot: slot, previous: previous, exception: exception, type: originalType }]);
        else { slot.value = previous; state.isPassive = false; state.type = originalType; }
      }
      return evString(eventBits(state) + threw);
    }
    if (op === 'finish') {
      var frame = evApply(evGet, pending, [b]), finished = records.get(b);
      if (!frame) return evString(eventBits(finished));
      evApply(evDelete, pending, [b]);
      try {
        if (a) reportException(frame.exception, '', 'Uncaught (in listener): ');
      } finally {
        frame.slot.value = frame.previous;
        finished.isPassive = false;
        finished.type = frame.type;
      }
      return evString(eventBits(finished));
    }
    if (op === 'foreignCancel') {
      var canceled = records.get(a);
      if (canceled.cancelable) canceled.isCanceled = true;
      return canceled.isCanceled ? '1' : '0';
    }
    return '';
  }
  function dispatchTo(target, ref, event, windowKey, activation, parents, source, related) {
    syncHandlers();
    var state = records.get(event);
    state.isDispatched = true;
    var flags = (state.bubbles ? 'b' : '') + (state.composed ? 'c' : '') + (state.isStopped ? 's' : '') +
      (state.isStoppedNow ? 'i' : '') + (state.isCanceled ? 'x' : '') + (activation ? 'a' : '');
    if (source === 'script') flags += 'j';
    if (source === 'host') flags += 'h';
    if (state.isTrusted) flags += 't';
    if (state.endsAtDisabled) flags += 'd';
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
      out = evDispatch(ref !== undefined ? ref : keyOf(target), event, target, windowKey || '', state.type, flags, evHook, parentKeys, related);
    } finally {
      pathObjects = savedPath;
      state.currentTarget = null;
      state.eventPhase = state.dispatchId = 0;
      state.isDispatched = state.isStopped = state.isStoppedNow = false;
      var action = finishTargets(state, target, out);
    }
    if (source === 'host' && action[0] === '@') return action;
    if (action && nodeOps) {
      var keys = evApply(evSplit, evApply(evSlice, action, [1]), [',']), node = resolveKey(keys[0]);
      if (node) nodeOps.complete(action[0], node, event, resolveKey(keys[1]));
    }
    return out[0] !== '1';
  }
  function finishTargets(state, target, out) {
    var ending = out[1], action = evApply(evSlice, out, [2]);
    if (ending === '0') state.target = state.standIn || target;
    if (ending === '1') {
      state.target = null;
      if (state.relatedTarget) state.relatedTarget = null;
    }
    if (ending === '2') {
      var cut = 0;
      while (action[cut] !== ';') cut++;
      var last = evApply(evSplit, evApply(evSlice, action, [0, cut]), [',']);
      state.target = state.standIn || resolveKey(last[0], target);
      if (last[1]) state.relatedTarget = resolveKey(last[1]);
      action = evApply(evSlice, action, [cut + 1]);
    }
    return action;
  }
  function composedPathOf(state) {
    if (!state.dispatchId) return [];
    var list = evComposed(evString(state.dispatchId));
    if (!list) return [];
    var keys = evApply(evSplit, list, [',']), out = [];
    for (var i = 0; i < keys.length; i++) {
      var entry = resolveKey(keys[i], state.currentTarget);
      if (entry) out[out.length] = entry;
    }
    return out;
  }
  globalThis.__agentTimers.eventHasListeners = function(target) {
    syncHandlers();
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
  function given(event) {
    var state = records.get(event);
    if (state === undefined) throw new evTypeError('The value is not an Event');
    if (!state.isReady || state.isDispatched) {
      throw new DOMException("The event is not initialized or is being dispatched.", "InvalidStateError");
    }
    state.isTrusted = false;
    return state;
  }
  eventCore.add = addListener;
  eventCore.remove = removeListener;
  eventCore.erase = eraseListeners;
  eventCore.dispatch = dispatchTo;
  eventCore.fire = function(target, name, kind, given, standIn) {
    var event = eventCore.make(name, kind, given);
    if (standIn) records.get(event).standIn = standIn;
    return dispatchTo(target, undefined, event, '', false);
  };
  eventCore.given = given;
  eventCore.pathOf = composedPathOf;
  eventCore.windowKey = function() { return windowKey().slice(1); };
  eventCore.hasNonPassive = function(ref, type, windowKey) {
    syncHandlers();
    return evNonPassive(ref, evString(type), windowKey || '') === '1';
  };
  eventCore.currentEvent = function() { return eventSlot.value; };
  eventCore.setNodeOps = function(ops) { nodeOps = ops; };
  eventCore.setSignals = function(ops) { signals = ops; };
  eventCore.setHandlerSync = function(fn) { handlerSync = fn; };
  function EventTarget() {}
  EventTarget.prototype.addEventListener = function(type, cb, opts) {
    addListener(this, undefined, type, cb, opts);
  };
  EventTarget.prototype.removeEventListener = function(type, cb, opts) {
    removeListener(this, undefined, type, cb, opts);
  };
  EventTarget.prototype.dispatchEvent = function(event) {
    eventIdl.needArguments(arguments, 1, 'dispatchEvent');
    var state = given(event);
    var dispatcher = evApply(evGet, nodeDispatch, [this]);
    if (dispatcher) return evApply(dispatcher, this, [event, 'script']);
    var related = state.relatedTarget && nodeOps ? nodeOps.refOf(state.relatedTarget) : null;
    return dispatchTo(this, undefined, event, '', false, null, 'script', related);
  };
  globalThis.EventTarget = EventTarget;

  globalThis.addEventListener = function(type, cb, opts) {
    EventTarget.prototype.addEventListener.call(globalThis, type, cb, opts);
  };
  globalThis.removeEventListener = function(type, cb, opts) {
    EventTarget.prototype.removeEventListener.call(globalThis, type, cb, opts);
  };
  globalThis.dispatchEvent = function(event) {
    return EventTarget.prototype.dispatchEvent.call(globalThis, event);
  };
