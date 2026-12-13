// IndexedDB plumbing shared by the interfaces: the service wire, the task
// queue, event construction and firing, event handler attributes, and
// IDBRequest / IDBOpenDBRequest / IDBVersionChangeEvent
// (https://w3c.github.io/IndexedDB/#request-api).
(function() {
  'use strict';
  var idb = globalThis.__idbPrivate;
  var call = idb.call, isObject = idb.isObject, dom = idb.dom;
  var defineProperty = Object.defineProperty, create = Object.create;
  var getProto = Object.getPrototypeOf, setPrototypeOf = Object.setPrototypeOf;
  var jsonStringify = JSON.stringify, jsonParse = JSON.parse;
  var NativeTypeError = TypeError, NativeEvent = Event, NativeEventTarget = EventTarget;
  var NativeString = String, NativeNumber = Number, mathFloor = Math.floor, mathAbs = Math.abs;
  var eventProto = NativeEvent.prototype, targetProto = NativeEventTarget.prototype;
  var preventDefault = eventProto.preventDefault;
  var WeakMapCtor = WeakMap, weakGet = WeakMap.prototype.get, weakSet = WeakMap.prototype.set;
  var hostTask = globalThis.__hostTask;
  delete globalThis.__hostTask;
  var nativeCall = globalThis.__idbCall;
  var eventCore = globalThis.__eventCore;
  var dispatch = eventCore.dispatch, addListener = eventCore.add;
  var eventTrust = globalThis.__agentTimers.domEventTrust;
  var eventTask = globalThis.__agentTimers.eventTask;
  var SymbolToStringTag = typeof Symbol === 'function' ? Symbol.toStringTag : undefined;

  // ---- the wire ----
  // A command is an object; the reply is {ok} or {err, msg}, plus `ev`: the
  // service's events for this global. `sendRaw` leaves the events to the
  // caller, who must register what they refer to first.
  function sendRaw(command) {
    return jsonParse(nativeCall(jsonStringify(command)));
  }
  function events(reply) {
    var list = reply.ev;
    for (var i = 0; i < list.length; i++) idb.onServiceEvent(list[i]);
  }
  // A task for events another agent's command left here (the runtime calls
  // it when the service says they wait).
  globalThis.__idbPoll = function() { events(sendRaw({ op: 'poll' })); };
  function failure(reply) {
    return dom(reply.err, reply.err === 'UnknownError' ? reply.msg : reply.err);
  }
  function send(command) {
    var reply = sendRaw(command);
    events(reply);
    if (reply.err !== undefined) throw failure(reply);
    return reply.ok;
  }

  // Steps for the end of the current task's microtask checkpoint.
  idb.checkpointSteps = [];
  idb.markCheckpoint = function() { nativeCall(''); };
  idb.atCheckpoint = function(step) {
    idb.checkpointSteps[idb.checkpointSteps.length] = step;
    idb.markCheckpoint();
  };

  // Each IndexedDB task runs alone, with a microtask checkpoint after it.
  function queueTask(steps) { hostTask(steps); }

  // ---- interfaces ----
  function defineInterface(name, ctor, parent) {
    var proto = ctor.prototype = create(parent ? parent.prototype : targetProto);
    if (parent) setPrototypeOf(ctor, parent);
    else setPrototypeOf(ctor, NativeEventTarget);
    defineProperty(proto, 'constructor', { value: ctor, writable: true, enumerable: false, configurable: true });
    if (SymbolToStringTag) defineProperty(proto, SymbolToStringTag, { value: name, configurable: true });
    defineProperty(ctor, 'prototype', { writable: false, enumerable: false, configurable: false });
    defineProperty(globalThis, name, { value: ctor, writable: true, enumerable: false, configurable: true });
    return proto;
  }
  function illegal() { throw new NativeTypeError('Illegal constructor'); }
  function brandCheck(map, name) {
    return function(value, what) {
      var state = isObject(value) ? call(weakGet, map, value) : undefined;
      if (state === undefined) throw new NativeTypeError(name + '.' + what + ': Illegal invocation');
      return state;
    };
  }

  // ---- event handler attributes ----
  // The forwarding listener is added at the first assignment, so its place in
  // the listener list stays put when the handler changes.
  var handlerMaps = new WeakMapCtor();
  function handlerAttribute(proto, type, brand) {
    var get = function() {
      brand(this, 'on' + type);
      var map = call(weakGet, handlerMaps, this);
      return map && map[type] || null;
    };
    var set = function(value) {
      brand(this, 'on' + type);
      var map = call(weakGet, handlerMaps, this);
      if (!map) { map = create(null); call(weakSet, handlerMaps, this, map); }
      var fn = isObject(value) && typeof value === 'function' ? value : null;
      if (!(type in map)) {
        addListener(this, undefined, type, function(event) {
          var handler = map[type];
          if (handler && call(handler, this, event) === false) call(preventDefault, event);
        });
      }
      map[type] = fn;
    };
    defineProperty(get, 'name', { value: 'get on' + type });
    defineProperty(set, 'name', { value: 'set on' + type });
    defineProperty(proto, 'on' + type, { get: get, set: set, enumerable: true, configurable: true });
  }

  // ---- events ----
  function makeEvent(type, bubbles, cancelable, proto) {
    var event = create(null);
    call(NativeEvent, event, type, { bubbles: bubbles, cancelable: cancelable });
    call(weakSet, eventTrust, event, true);
    setPrototypeOf(event, proto || eventProto);
    defineProperty(event, '__listenerThrew', { value: false, writable: true, configurable: true });
    return event;
  }
  // Dispatch to `target` with `parents` on the path. Reports whether a
  // listener threw and whether the event was canceled.
  function fire(target, event, parents) {
    // IDB delivery is a host event, even though its queue shares the timer
    // driver. Let the dispatch walk checkpoint after each outer listener.
    // A listener's own dispatchEvent still runs on that listener's stack.
    var notCanceled = eventTask(function() {
      return dispatch(target, undefined, event, '', false, parents || []);
    });
    return { threw: event.__listenerThrew === true, canceled: !notCanceled };
  }

  var versionData = new WeakMapCtor();
  var versionState = brandCheck(versionData, 'IDBVersionChangeEvent');
  // [EnforceRange]-free unsigned long long, as the dictionary converts it.
  function toUnsignedLongLong(value) {
    var n = +value;
    if (n !== n || n === Infinity || n === -Infinity) return 0;
    n = n < 0 ? -mathFloor(mathAbs(n)) : mathFloor(n);
    var modulo = 18446744073709551616;
    n = n % modulo;
    return n < 0 ? n + modulo : n;
  }
  function IDBVersionChangeEvent(type, init) {
    if (!(this instanceof IDBVersionChangeEvent) || call(weakGet, versionData, this)) {
      throw new NativeTypeError("Failed to construct 'IDBVersionChangeEvent': Please use the 'new' operator.");
    }
    idb.requireArgs(arguments, 1, "Failed to construct 'IDBVersionChangeEvent'");
    type = NativeString(type);
    if (init !== undefined && init !== null && !isObject(init)) {
      throw new NativeTypeError("Failed to construct 'IDBVersionChangeEvent': The provided value is not of type 'IDBVersionChangeEventInit'.");
    }
    var dict = init || {};
    var bubbles = !!dict.bubbles, cancelable = !!dict.cancelable, composed = !!dict.composed;
    var newVersion = dict.newVersion, oldVersion = dict.oldVersion;
    newVersion = newVersion === undefined || newVersion === null ? null : toUnsignedLongLong(newVersion);
    oldVersion = oldVersion === undefined ? 0 : toUnsignedLongLong(oldVersion);
    call(NativeEvent, this, type, { bubbles: bubbles, cancelable: cancelable, composed: composed });
    call(weakSet, versionData, this, { oldVersion: oldVersion, newVersion: newVersion });
  }
  IDBVersionChangeEvent.prototype = create(eventProto);
  setPrototypeOf(IDBVersionChangeEvent, NativeEvent);
  var versionProto = IDBVersionChangeEvent.prototype;
  defineProperty(versionProto, 'constructor', { value: IDBVersionChangeEvent, writable: true, enumerable: false, configurable: true });
  if (SymbolToStringTag) defineProperty(versionProto, SymbolToStringTag, { value: 'IDBVersionChangeEvent', configurable: true });
  idb.getter(versionProto, 'oldVersion', function() { return versionState(this, 'oldVersion').oldVersion; });
  idb.getter(versionProto, 'newVersion', function() { return versionState(this, 'newVersion').newVersion; });
  defineProperty(IDBVersionChangeEvent, 'prototype', { writable: false, enumerable: false, configurable: false });
  defineProperty(globalThis, 'IDBVersionChangeEvent', { value: IDBVersionChangeEvent, writable: true, enumerable: false, configurable: true });
  function versionEvent(type, oldVersion, newVersion) {
    var event = makeEvent(type, false, false, versionProto);
    call(weakSet, versionData, event, { oldVersion: oldVersion, newVersion: newVersion });
    return event;
  }

  // ---- IDBRequest / IDBOpenDBRequest ----
  var requests = new WeakMapCtor();
  var requestState = brandCheck(requests, 'IDBRequest');
  function IDBRequest() { illegal(); }
  var requestProto = defineInterface('IDBRequest', IDBRequest, null);
  idb.getter(requestProto, 'result', function() {
    var s = requestState(this, 'result');
    if (!s.done) throw dom('InvalidStateError', 'The request has not finished.');
    return s.result;
  });
  idb.getter(requestProto, 'error', function() {
    var s = requestState(this, 'error');
    if (!s.done) throw dom('InvalidStateError', 'The request has not finished.');
    return s.error;
  });
  idb.getter(requestProto, 'source', function() { return requestState(this, 'source').source; });
  idb.getter(requestProto, 'transaction', function() { return requestState(this, 'transaction').transaction; });
  idb.getter(requestProto, 'readyState', function() { return requestState(this, 'readyState').done ? 'done' : 'pending'; });
  handlerAttribute(requestProto, 'success', requestState);
  handlerAttribute(requestProto, 'error', requestState);

  function IDBOpenDBRequest() { illegal(); }
  var openProto = defineInterface('IDBOpenDBRequest', IDBOpenDBRequest, IDBRequest);
  var openState = function(value, what) {
    var s = requestState(value, what);
    if (!s.open) throw new NativeTypeError('IDBOpenDBRequest.' + what + ': Illegal invocation');
    return s;
  };
  handlerAttribute(openProto, 'blocked', openState);
  handlerAttribute(openProto, 'upgradeneeded', openState);

  function makeRequest(source, transaction, open) {
    var request = create(open ? openProto : requestProto);
    call(NativeEventTarget, request);
    call(weakSet, requests, request, {
      source: source, transaction: transaction, done: false, result: undefined, error: null, open: !!open
    });
    return request;
  }
  function stateOf(request) { return call(weakGet, requests, request); }

  // [EnforceRange] unsigned long / unsigned long long.
  function enforceRange(value, max, what) {
    var n = +value;
    if (n !== n || n === Infinity || n === -Infinity) throw new NativeTypeError(what + ' is not a finite number.');
    n = n < 0 ? -mathFloor(mathAbs(n)) : mathFloor(n);
    if (n < 0 || n > max) throw new NativeTypeError(what + ' is outside the accepted range.');
    return NativeNumber(n);
  }

  idb.send = send;
  idb.sendRaw = sendRaw;
  idb.events = events;
  idb.failure = failure;
  idb.queueTask = queueTask;
  idb.defineInterface = defineInterface;
  idb.illegal = illegal;
  idb.brandCheck = brandCheck;
  idb.handlerAttribute = handlerAttribute;
  idb.makeEvent = makeEvent;
  idb.versionEvent = versionEvent;
  idb.fire = fire;
  idb.makeRequest = makeRequest;
  idb.requestOf = stateOf;
  idb.requestProto = requestProto;
  idb.enforceRange = enforceRange;
  idb.getProto = getProto;
  idb.makeStringList = globalThis.__agentTimers.makeStringList;
  idb.serialize = globalThis.__scSerializeRecord;
  idb.deserialize = globalThis.__scDeserializeRecord;
})();
