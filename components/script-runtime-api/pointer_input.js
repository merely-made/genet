(function() {
  'use strict';
  var events = globalThis.__eventCore, forms = globalThis.__formsDOM, idl = globalThis.__webIdl;
  var reflect = globalThis.__reflectNode, capture = globalThis.__pointerCapture, Fault = DOMException;
  delete globalThis.__pointerCapture;
  var split = idl.uncurry(String.prototype.split), define = Object.defineProperty, records = events.records;
  var kinds = ['mouse', 'pen', 'touch'], modifiers = ['ctrlKey', 'shiftKey', 'altKey', 'metaKey'];
  var places = ['clientX', 'clientY', 'screenX', 'screenY', 'movementX', 'movementY'];
  var presses = ['button', 'buttons', 'detail'];
  var contacts = ['width', 'height', 'pressure', 'tangentialPressure', 'tiltX', 'tiltY', 'twist',
    'altitudeAngle', 'azimuthAngle'];
  var LONE = { __proto__: null, pointerenter: true, pointerleave: true, mouseenter: true, mouseleave: true };
  var FINAL = { __proto__: null, pointercancel: true, pointerrawupdate: true, gotpointercapture: true,
    lostpointercapture: true };
  var PRESS = { __proto__: null, mousedown: true, mouseup: true, click: true, auxclick: true, dblclick: true };

  function nodeOf(raw) { return raw === '' ? null : forms.wrap(reflect(raw)); }
  function numbers(given, names, values, start) {
    for (var i = 0; i < names.length; i++) {
      var value = values[start + i];
      if (value !== undefined && value !== '') given[names[i]] = +value;
    }
    return start + names.length;
  }
  function single(record, type, place) {
    var given = { __proto__: null };
    for (var key in record) given[key] = record[key];
    if (place !== undefined) numbers(given, places, split(place, ','), 0);
    given.bubbles = given.cancelable = given.composed = false;
    given.coalescedEvents = idl.EMPTY;
    var event = events.make('PointerEvent', type, given), own = records.get(event);
    own.target = record.target;
    own.timeStamp = record.timeStamp;
    return event;
  }
  function steps(type, parts) {
    return function(record) {
      var list = [];
      for (var i = 1; i < parts.length; i++) {
        define(list, i - 1, { configurable: true, enumerable: true, writable: true,
          value: single(record, type, parts[i]) });
      }
      return list;
    };
  }
  function details(name, type, related, text) {
    var parts = split(text, ';'), values = split(parts[0], ','), isWide = LONE[type] !== true;
    var given = { __proto__: null, view: globalThis, relatedTarget: nodeOf(related),
      bubbles: isWide, composed: isWide, cancelable: isWide && FINAL[type] !== true };
    var next = numbers(given, presses, values, numbers(given, places, values, 0)), held = +values[next++];
    for (var i = 0; i < modifiers.length; i++) given[modifiers[i]] = (held >> i & 1) === 1;
    if (name !== 'PointerEvent') {
      given.which = given.button + 1;
      if (given.button < 0) given.button = 0;
      return given;
    }
    given.pointerId = +values[next++];
    given.pointerType = kinds[+values[next++]];
    given.isPrimary = values[next++] === '1';
    numbers(given, contacts, values, next);
    if (type === 'pointermove' || type === 'pointerrawupdate') given.coalescedEvents = steps(type, parts);
    return given;
  }

  define(globalThis, '__fireInput', { configurable: true,
    value: function(raw, name, type, related, text, source) {
      var event = events.make(name, type, details(name, type, related, text));
      if (raw === '') return events.dispatch(globalThis, undefined, event, '', false);
      if (PRESS[type]) records.get(event).endsAtDisabled = true;
      return forms.dispatch(nodeOf(raw), event, source === '' ? undefined : source);
    } });

  function ask(element, operation, id, given) {
    var ref = forms.nodeRef(element);
    idl.needArguments(given, 1, operation);
    var answer = capture(ref, operation, `${id | 0}`);
    if (answer === 'TypeError') idl.misused();
    if (answer === 'NotFoundError') throw new Fault('No pointer with this number is active', answer);
    if (answer === 'InvalidStateError') throw new Fault('The element is not in the document', answer);
    return answer === 'true';
  }
  var functions = {
    setPointerCapture(pointerId) { ask(this, 'setPointerCapture', pointerId, arguments); },
    releasePointerCapture(pointerId) { ask(this, 'releasePointerCapture', pointerId, arguments); },
    hasPointerCapture(pointerId) { return ask(this, 'hasPointerCapture', pointerId, arguments); }
  };
  for (var name in functions) {
    define(Element.prototype, name,
      { configurable: true, enumerable: true, writable: true, value: functions[name] });
  }
})();
