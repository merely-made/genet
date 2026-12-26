(function() {
  'use strict';
  var idb = globalThis.__idbPrivate;
  var call = idb.call, isObject = idb.isObject, dom = idb.dom;
  var defineProperty = Object.defineProperty, create = Object.create;
  var getProto = Object.getPrototypeOf, setPrototypeOf = Object.setPrototypeOf;
  var jsonStringify = JSON.stringify, jsonParse = JSON.parse;
  var NativeTypeError = TypeError, NativeEventTarget = EventTarget;
  var NativeString = String, NativeNumber = Number, mathFloor = Math.floor, mathAbs = Math.abs;
  var targetProto = NativeEventTarget.prototype, preventDefault = Event.prototype.preventDefault;
  var WeakMapCtor = WeakMap, weakGet = WeakMap.prototype.get, weakSet = WeakMap.prototype.set;
  var hostTask = globalThis.__queueTask;
  var nativeCall = globalThis.__idbCall;
  var eventCore = globalThis.__eventCore;
  var dispatch = eventCore.dispatch, addListener = eventCore.add;
  var eventTask = globalThis.__agentTimers.eventTask;
  var SymbolToStringTag = typeof Symbol === 'function' ? Symbol.toStringTag : undefined;

  function sendRaw(command) {
    return jsonParse(nativeCall(jsonStringify(command)));
  }
  function events(reply) {
    var list = reply.ev;
    for (var i = 0; i < list.length; i++) idb.onServiceEvent(list[i]);
  }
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

  idb.checkpointSteps = [];
  idb.markCheckpoint = function() { nativeCall(''); };
  idb.atCheckpoint = function(step) {
    idb.checkpointSteps[idb.checkpointSteps.length] = step;
    idb.markCheckpoint();
  };

  function queueTask(steps) { hostTask(steps); }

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

  function makeEvent(type, bubbles, cancelable) {
    return eventCore.make('Event', type, { __proto__: null, bubbles: bubbles, cancelable: cancelable });
  }
  function fire(target, event, parents) {
    var notCanceled = eventTask(function() {
      return dispatch(target, undefined, event, '', false, parents || []);
    });
    return { threw: eventCore.find(event).listenerThrew, canceled: !notCanceled };
  }

  function toUnsignedLongLong(value) {
    var n = +value;
    if (n !== n || n === Infinity || n === -Infinity) return 0;
    n = n < 0 ? -mathFloor(mathAbs(n)) : mathFloor(n);
    var modulo = 18446744073709551616;
    n = n % modulo;
    return n < 0 ? n + modulo : n;
  }
  eventCore.addType('IDBVersionChangeEvent', 'Event', [
    ['oldVersion', toUnsignedLongLong, 0], ['newVersion', globalThis.__webIdl.orNull(toUnsignedLongLong), null]
  ]);
  function versionEvent(type, oldVersion, newVersion) {
    return eventCore.make('IDBVersionChangeEvent', type,
      { __proto__: null, oldVersion: oldVersion, newVersion: newVersion });
  }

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
  idb.serialize = globalThis.__scSerializeForStorage;
  idb.deserialize = globalThis.__scDeserializeRecord;
})();
