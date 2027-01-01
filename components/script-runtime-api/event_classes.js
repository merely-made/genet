(function() {
  'use strict';
  var idl = globalThis.__webIdl, events = globalThis.__eventCore;
  var addType = events.addType, addInitializer = events.addInitializer, attribute = events.attribute;
  var method = events.method, constants = events.constants, NEEDED = events.NEEDED, EMPTY = idl.EMPTY;
  var anything = idl.anything, text = idl.text, address = idl.wellFormed, truth = idl.truth;
  var long = idl.long, unsignedLong = idl.unsignedLong, double = idl.double, float = idl.float;
  var each = idl.uncurry(Array.prototype.forEach), copy = idl.uncurry(Array.prototype.slice);
  var define = Object.defineProperty, freeze = Object.freeze, create = Object.create;
  var floor = Math.floor, truncate = Math.trunc, round = Math.round, abs = Math.abs, PI = Math.PI;
  var tan = Math.tan, atan = Math.atan, atan2 = Math.atan2, sin = Math.sin, cos = Math.cos, sqrt = Math.sqrt;

  function check(isRight, name) {
    return function(value) {
      if (!isRight(value)) throw new TypeError('The value is not a ' + name);
      return value;
    };
  }
  function isWindow(value) { return typeof value === 'object' && value !== null && value.window === value; }
  function isTarget(value) {
    return isWindow(value) || idl.isObject(value) && typeof value.addEventListener === 'function';
  }
  function isPort(value) { return events.isPort(value); }
  function isEvent(name) {
    return function(value) {
      var record = events.find(value);
      return record !== undefined && record[name] === true;
    };
  }
  function later(test, name) {
    return idl.orNull(check(function(value) { return events[test] !== undefined && events[test](value); }, name));
  }
  var port = check(isPort, 'MessagePort'), target = check(isTarget, 'EventTarget');
  var animation = later('isAnimation', 'Animation'), dataTransfer = later('isDataTransfer', 'DataTransfer');
  function ports(value) { return freeze(idl.list(value, port)); }

  addType('CustomEvent', 'Event', [['detail', anything, null]]);
  addInitializer('CustomEvent', ['detail']);
  addType('MessageEvent', 'Event', [
    ['data', anything, null], ['origin', address, ''], ['lastEventId', text, ''],
    ['source', idl.orNull(check(function(value) {
      return isWindow(value) || isPort(value);
    }, 'window or a MessagePort')), null],
    ['ports', ports, EMPTY]
  ]);
  addInitializer('MessageEvent', ['data', 'origin', 'lastEventId', 'source', 'ports']);
  addType('ErrorEvent', 'Event', [
    ['message', text, ''], ['filename', address, ''], ['lineno', unsignedLong, 0],
    ['colno', unsignedLong, 0], ['error', anything, undefined]
  ]);
  addType('ProgressEvent', 'Event',
    [['lengthComputable', truth, false], ['loaded', double, 0], ['total', double, 0]]);
  addType('CloseEvent', 'Event',
    [['wasClean', truth, false], ['code', idl.unsignedShort, 0], ['reason', address, '']]);
  addType('WebGLContextEvent', 'Event', [['statusMessage', text, '']]);
  if (globalThis.window !== globalThis) return;

  addType('HashChangeEvent', 'Event', [['oldURL', address, ''], ['newURL', address, '']]);
  addType('PopStateEvent', 'Event', [['state', anything, null], ['hasUAVisualTransition', truth, false]]);
  addType('StorageEvent', 'Event', [
    ['key', idl.orNull(text), null], ['oldValue', idl.orNull(text), null], ['newValue', idl.orNull(text), null],
    ['url', address, ''], ['storageArea', later('isStorage', 'Storage'), null]
  ]);
  addInitializer('StorageEvent', ['key', 'oldValue', 'newValue', 'url', 'storageArea']);
  addType('PageTransitionEvent', 'Event', [['persisted', truth, false]]);
  addType('BeforeUnloadEvent', 'Event', [['returnValue', text, '']], { isAbstract: true });
  attribute('BeforeUnloadEvent', 'returnValue', undefined,
    function(record, value) { record.returnValue = text(value); });
  function sourceOf(record) {
    return record.source && events.retarget(record.source, record.currentTarget);
  }
  addType('ToggleEvent', 'Event', [
    ['oldState', text, ''], ['newState', text, ''], ['source', later('isElement', 'Element'), null]
  ]);
  attribute('ToggleEvent', 'source', sourceOf);
  addType('CommandEvent', 'Event', [['source', later('isElement', 'Element'), null], ['command', text, '']]);
  attribute('CommandEvent', 'source', sourceOf);
  addType('ClipboardEvent', 'Event', [['clipboardData', dataTransfer, null]]);
  addType('AnimationEvent', 'Event', [
    ['animationName', text, ''], ['elapsedTime', double, 0], ['pseudoElement', text, ''],
    ['animation', animation, null]
  ]);
  addType('TransitionEvent', 'Event', [
    ['propertyName', text, ''], ['elapsedTime', double, 0], ['pseudoElement', text, ''],
    ['animation', animation, null]
  ]);

  addType('UIEvent', 'Event', [['view', idl.orNull(check(isWindow, 'window')), null], ['detail', long, 0]],
    { members: [['which', unsignedLong, undefined]] });
  attribute('UIEvent', 'which', function(record) {
    if (record.which !== undefined) return record.which;
    return record.MouseEvent ? record.button + 1 : record.KeyboardEvent ? record.keyCode : 0;
  });
  addInitializer('UIEvent', ['view', 'detail']);
  addType('FocusEvent', 'UIEvent', [['relatedTarget', idl.orNull(target), null]]);
  addType('CompositionEvent', 'UIEvent', [['data', text, '']]);
  addInitializer('CompositionEvent', ['view', 'data']);
  addType('TextEvent', 'UIEvent', [['data', text, '']], { isAbstract: true });
  addInitializer('TextEvent', ['view', ['data', text, 'undefined']]);
  addType('InputEvent', 'UIEvent', [
    ['data', idl.orNull(text), null], ['isComposing', truth, false], ['inputType', text, ''],
    ['dataTransfer', dataTransfer, null]
  ], { members: [['targetRanges', function(value) {
    return idl.list(value, check(events.isStaticRange, 'StaticRange'));
  }, EMPTY]] });
  method('InputEvent', {
    getTargetRanges() { return copy(events.recordOf(this, 'InputEvent').targetRanges); }
  });

  var keys = [['altKey', truth, false], ['ctrlKey', truth, false], ['metaKey', truth, false], ['shiftKey', truth, false]];
  var states = { __proto__: null, Alt: 'altKey', Control: 'ctrlKey', Meta: 'metaKey', Shift: 'shiftKey' };
  var modifiers = copy(keys);
  each(['AltGraph', 'CapsLock', 'Fn', 'FnLock', 'Hyper', 'NumLock', 'ScrollLock', 'Super', 'Symbol', 'SymbolLock'],
    function(name) {
      states[name] = 'modifier' + name;
      modifiers[modifiers.length] = ['modifier' + name, truth, false];
    });
  function addModifiers(name) {
    each(keys, function(row) { attribute(name, row[0]); });
    method(name, { getModifierState(key) {
      idl.needArguments(arguments, 1, 'getModifierState');
      var record = events.recordOf(this, name);
      key = text(key);
      return key in states && record[states[key]];
    } });
  }

  addType('KeyboardEvent', 'UIEvent', [
    ['key', text, ''], ['code', text, ''], ['location', unsignedLong, 0], ['repeat', truth, false],
    ['isComposing', truth, false], ['charCode', unsignedLong, 0], ['keyCode', unsignedLong, 0]
  ], { shared: modifiers });
  addModifiers('KeyboardEvent');
  constants('KeyboardEvent', { DOM_KEY_LOCATION_STANDARD: 0, DOM_KEY_LOCATION_LEFT: 1,
    DOM_KEY_LOCATION_RIGHT: 2, DOM_KEY_LOCATION_NUMPAD: 3 });
  addInitializer('KeyboardEvent',
    ['view', 'key', 'location', 'ctrlKey', 'altKey', 'shiftKey', 'metaKey']);

  var scrolled = events.scrolled = { x: null, y: null };
  each(['x', 'y'], function(axis) {
    scrolled[axis] = Object.getOwnPropertyDescriptor(globalThis, axis === 'x' ? 'scrollX' : 'scrollY').get;
  });
  function onPage(record, axis) {
    return place(record, axis === 'x' ? 'clientX' : 'clientY') + scrolled[axis]();
  }
  function isFine(record) {
    return record.PointerEvent && record.type !== 'click' && record.type !== 'auxclick' &&
      record.type !== 'contextmenu';
  }
  function place(record, name) {
    return isFine(record) ? record[name] : floor(record[name]);
  }
  function nearest(number) { return number < 0 ? 0 - floor(0.5 - number) : floor(number + 0.5); }
  function placeInTarget(record, index) {
    var placed = record.placed;
    if (placed === undefined || placed.target !== record.target) {
      placed = record.placed = { target: record.target, places: record.target === null ? null
        : events.placesOf(record.target, place(record, 'clientX'), place(record, 'clientY')) };
    }
    return placed.places === null ? null : placed.places[index];
  }
  addType('MouseEvent', 'UIEvent', [
    ['button', idl.short, 0], ['buttons', idl.unsignedShort, 0], ['relatedTarget', idl.orNull(target), null],
    ['clientX', double, 0], ['clientY', double, 0], ['screenX', double, 0], ['screenY', double, 0],
    ['movementX', double, 0], ['movementY', double, 0]
  ], { shared: modifiers });
  addModifiers('MouseEvent');
  each(['clientX', 'clientY', 'screenX', 'screenY'], function(name) {
    attribute('MouseEvent', name, function(record) { return place(record, name); });
  });
  each(['x', 'y'], function(axis) {
    var letter = axis === 'x' ? 'X' : 'Y', client = 'client' + letter;
    attribute('MouseEvent', axis, function(record) { return place(record, client); });
    attribute('MouseEvent', 'page' + letter, function(record) { return onPage(record, axis); });
    attribute('MouseEvent', 'offset' + letter, function(record) {
      var offset = placeInTarget(record, axis === 'x' ? 0 : 1);
      return offset === null ? onPage(record, axis) : isFine(record) ? offset : nearest(offset);
    });
    attribute('MouseEvent', 'layer' + letter, function(record) {
      var offset = placeInTarget(record, axis === 'x' ? 2 : 3);
      return floor(offset === null ? onPage(record, axis) : offset);
    });
  });
  addInitializer('MouseEvent', ['view', 'detail', 'screenX', 'screenY', 'clientX', 'clientY',
    'ctrlKey', 'altKey', 'shiftKey', 'metaKey', 'button', 'relatedTarget']);
  addType('DragEvent', 'MouseEvent', [['dataTransfer', dataTransfer, null]]);

  addType('WheelEvent', 'MouseEvent', [
    ['deltaX', double, 0], ['deltaY', double, 0], ['deltaZ', double, 0], ['deltaMode', unsignedLong, 0]
  ], { members: [['wheelDeltaX', long, 0], ['wheelDeltaY', long, 0]] });
  function turned(record, axis) { return record['wheelDelta' + axis] || truncate(record['delta' + axis]) | 0; }
  attribute('WheelEvent', 'wheelDeltaX', function(record) { return turned(record, 'X'); });
  attribute('WheelEvent', 'wheelDeltaY', function(record) { return turned(record, 'Y'); });
  attribute('WheelEvent', 'wheelDelta', function(record) { return turned(record, 'Y') || turned(record, 'X'); });
  constants('WheelEvent', { DOM_DELTA_PIXEL: 0, DOM_DELTA_LINE: 1, DOM_DELTA_PAGE: 2 });

  function anglesOfTilt(record) {
    var x = record.tiltX, y = record.tiltY, tanX = tan(x * PI / 180), tanY = tan(y * PI / 180);
    var isFlat = abs(x) === 90 || abs(y) === 90, around = 0;
    if (x === 0) around = y > 0 ? PI / 2 : y < 0 ? 3 * PI / 2 : 0;
    else if (y === 0) around = x < 0 ? PI : 0;
    else if (!isFlat) around = atan2(tanY, tanX);
    record.azimuthAngle = around < 0 ? around + 2 * PI : around;
    record.altitudeAngle = isFlat ? 0 : x === 0 ? PI / 2 - abs(y) * PI / 180 :
      y === 0 ? PI / 2 - abs(x) * PI / 180 : atan(1 / sqrt(tanX * tanX + tanY * tanY));
  }
  function side(value) { return value > 0 ? 90 : value < 0 ? -90 : 0; }
  function tiltOfAngles(record) {
    var up = record.altitudeAngle, around = record.azimuthAngle;
    if (up === 0) {
      var isUpright = around === PI / 2 || around === 3 * PI / 2;
      record.tiltX = isUpright ? 0 : side(cos(around));
      record.tiltY = around === 0 || around === PI || around === 2 * PI ? 0 : side(sin(around));
    } else {
      record.tiltX = round(atan(cos(around) / tan(up)) * 180 / PI);
      record.tiltY = round(atan(sin(around) / tan(up)) * 180 / PI);
    }
  }
  function settlePen(record) {
    var hasTilt = record.tiltX !== undefined || record.tiltY !== undefined;
    var hasAngles = record.altitudeAngle !== undefined || record.azimuthAngle !== undefined;
    if (record.tiltX === undefined) record.tiltX = 0;
    if (record.tiltY === undefined) record.tiltY = 0;
    if (record.altitudeAngle === undefined) record.altitudeAngle = PI / 2;
    if (record.azimuthAngle === undefined) record.azimuthAngle = 0;
    if (hasTilt && !hasAngles) anglesOfTilt(record);
    else if (hasAngles && !hasTilt) tiltOfAngles(record);
  }
  function pointers(value) { return idl.list(value, check(isEvent('PointerEvent'), 'PointerEvent')); }
  addType('PointerEvent', 'MouseEvent', [
    ['pointerId', long, 0], ['width', double, 1], ['height', double, 1], ['pressure', float, 0],
    ['tangentialPressure', float, 0], ['tiltX', long, undefined], ['tiltY', long, undefined],
    ['twist', long, 0], ['altitudeAngle', double, undefined], ['azimuthAngle', double, undefined],
    ['pointerType', text, ''], ['isPrimary', truth, false], ['persistentDeviceId', long, 0]
  ], { settle: settlePen,
    members: [['coalescedEvents', pointers, EMPTY], ['predictedEvents', pointers, EMPTY]] });
  method('PointerEvent', {
    getCoalescedEvents() {
      var record = events.recordOf(this, 'PointerEvent'), list = record.coalescedEvents;
      if (typeof list === 'function') list = record.coalescedEvents = list(record);
      return copy(list);
    },
    getPredictedEvents() { return copy(events.recordOf(this, 'PointerEvent').predictedEvents); }
  });
  idl.secureOnly(events.types.PointerEvent.Interface.prototype, 'getCoalescedEvents');

  var records = events.records, lists = globalThis.__agentTimers.touchLists;
  if (lists === undefined) lists = globalThis.__agentTimers.touchLists = new WeakMap();
  var getList = idl.uncurry(WeakMap.prototype.get), setList = idl.uncurry(WeakMap.prototype.set);
  class Touch {
    constructor(options) {
      idl.needArguments(arguments, 1, 'Touch');
      options = idl.dictionary(options, 'Touch');
      records.set(this, create(null));
      events.fill(records.get(this), events.types.Touch, options, false);
    }
  }
  class TouchList {
    constructor() { idl.illegal(); }
    get length() { return listed(this).length; }
    item(index) {
      idl.needArguments(arguments, 1, 'item');
      var touch = listed(this)[index >>> 0];
      return touch === undefined ? null : touch;
    }
  }
  function listed(list) {
    var touches = getList(lists, list);
    if (touches === undefined) idl.misused();
    return touches;
  }
  function touchList(touches) {
    var list = create(TouchList.prototype);
    each(touches, function(touch, index) {
      define(list, index, { configurable: true, enumerable: true, value: touch });
    });
    setList(lists, list, touches);
    return list;
  }
  function touches(value) { return touchList(idl.list(value, check(isEvent('Touch'), 'Touch'))); }
  var touchRows = [
    ['identifier', long, NEEDED], ['target', target, NEEDED], ['screenX', double, 0], ['screenY', double, 0],
    ['clientX', double, 0], ['clientY', double, 0], ['pageX', double, 0], ['pageY', double, 0],
    ['radiusX', float, 0], ['radiusY', float, 0], ['rotationAngle', float, 0], ['force', float, 0],
    ['altitudeAngle', double, 0], ['azimuthAngle', double, 0],
    ['touchType', function(value) {
      value = text(value);
      if (value !== 'direct' && value !== 'stylus') throw new TypeError('A touch is direct or made by a stylus');
      return value;
    }, 'direct']
  ];
  events.types.Touch = { __proto__: null, name: 'Touch', Interface: Touch, prototype: Touch.prototype,
    rows: events.inOrder(touchRows) };
  each(touchRows, function(row) { attribute('Touch', row[0]); });
  idl.expose(Touch);
  idl.expose(TouchList);
  addType('TouchEvent', 'UIEvent',
    [['touches', touches, EMPTY], ['targetTouches', touches, EMPTY], ['changedTouches', touches, EMPTY]],
    { shared: modifiers });
  addModifiers('TouchEvent');
  events.makeTouch = function(given) {
    var touch = create(Touch.prototype);
    records.set(touch, create(null));
    events.fill(records.get(touch), events.types.Touch, given, true);
    return touch;
  };
  events.touchList = touchList;
})();
