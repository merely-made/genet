(function() {
  'use strict';
  var idl = globalThis.__webIdl, records = globalThis.__agentTimers.eventRecords;
  var now = globalThis.__realmClock.now;
  var create = Object.create, define = Object.defineProperty, keysOf = Object.keys;
  var descriptorOf = Object.getOwnPropertyDescriptor;
  var each = idl.uncurry(Array.prototype.forEach), sort = idl.uncurry(Array.prototype.sort);
  var copy = idl.uncurry(Array.prototype.slice), join = idl.uncurry(Array.prototype.concat);
  var text = idl.text, EMPTY = idl.EMPTY, NEEDED = {}, types = create(null), events = create(null);
  if (descriptorOf(records, 'get') === undefined) {
    define(records, 'get', { value: WeakMap.prototype.get });
    define(records, 'set', { value: WeakMap.prototype.set });
  }

  function recordOf(object, name) {
    var record = records.get(object);
    if (record === undefined || record[name] !== true) idl.misused();
    return record;
  }
  function readTrust() { return recordOf(this, 'Event').isTrusted; }
  function begin(event, kind, options, isTrusted) {
    if (records.get(event) !== undefined) throw new TypeError('The event exists already');
    var given = options !== undefined;
    records.set(event, {
      __proto__: null, Event: true, type: kind, bubbles: given && !!options.bubbles,
      cancelable: given && !!options.cancelable, composed: given && !!options.composed,
      isTrusted: isTrusted, timeStamp: now(), target: null, currentTarget: null, eventPhase: 0,
      isReady: true, isDispatched: false, isStopped: false, isStoppedNow: false,
      isCanceled: false, isPassive: false, listenerThrew: false, dispatchId: 0, standIn: null
    });
    define(event, 'isTrusted', { __proto__: null, enumerable: true, get: readTrust });
  }
  function initialize(record, kind, bubbles, cancelable) {
    record.type = kind;
    record.bubbles = bubbles;
    record.cancelable = cancelable;
    record.target = null;
    record.isReady = true;
    record.isTrusted = record.isStopped = record.isStoppedNow = record.isCanceled = false;
  }
  function cancel(record) {
    if (record.cancelable && !record.isPassive) record.isCanceled = true;
  }

  class Event {
    constructor(kind, options = undefined) {
      idl.needArguments(arguments, 1, 'Event');
      kind = text(kind);
      begin(this, kind, idl.dictionary(options, 'Event'), false);
    }
    get type() { return recordOf(this, 'Event').type; }
    get target() { return recordOf(this, 'Event').target; }
    get srcElement() { return recordOf(this, 'Event').target; }
    get currentTarget() { return recordOf(this, 'Event').currentTarget; }
    get eventPhase() { return recordOf(this, 'Event').eventPhase; }
    get bubbles() { return recordOf(this, 'Event').bubbles; }
    get cancelable() { return recordOf(this, 'Event').cancelable; }
    get composed() { return recordOf(this, 'Event').composed; }
    get timeStamp() { return recordOf(this, 'Event').timeStamp; }
    get defaultPrevented() { return recordOf(this, 'Event').isCanceled; }
    get returnValue() { return !recordOf(this, 'Event').isCanceled; }
    set returnValue(value) {
      var record = recordOf(this, 'Event');
      if (!value) cancel(record);
    }
    get cancelBubble() { return recordOf(this, 'Event').isStopped; }
    set cancelBubble(value) {
      var record = recordOf(this, 'Event');
      if (value) record.isStopped = true;
    }
    composedPath() { return events.pathOf(recordOf(this, 'Event')); }
    stopPropagation() { recordOf(this, 'Event').isStopped = true; }
    stopImmediatePropagation() {
      var record = recordOf(this, 'Event');
      record.isStopped = record.isStoppedNow = true;
    }
    preventDefault() { cancel(recordOf(this, 'Event')); }
    initEvent(kind, bubbles = false, cancelable = false) {
      idl.needArguments(arguments, 1, 'initEvent');
      var record = recordOf(this, 'Event');
      kind = text(kind);
      if (!record.isDispatched) initialize(record, kind, !!bubbles, !!cancelable);
    }
  }

  function attribute(name, key, read, write) {
    define(types[name].prototype, key, descriptorOf(read === undefined
      ? { get [key]() {
          var record = records.get(this);
          if (record === undefined || record[name] !== true) idl.misused();
          return record[key];
        } }
      : { get [key]() { return read(recordOf(this, name), this); } }, key));
    if (write === undefined) return;
    define(types[name].prototype, key, { set: descriptorOf(
      { set [key](value) { write(recordOf(this, name), value); } }, key).set });
  }
  function method(name, functions) {
    each(keysOf(functions), function(key) {
      define(types[name].prototype, key,
        { configurable: true, enumerable: true, writable: true, value: functions[key] });
    });
  }
  function constants(name, values) {
    each(keysOf(values), function(key) {
      define(types[name].Interface, key, { enumerable: true, value: values[key] });
      define(types[name].prototype, key, { enumerable: true, value: values[key] });
    });
  }

  function inOrder(rows) {
    return sort(copy(rows), function(a, b) { return a[0] < b[0] ? -1 : 1; });
  }
  function unstated(row, name) {
    if (row[2] === NEEDED) throw new TypeError(name + ' needs ' + row[0]);
    return row[2] === EMPTY ? row[1](EMPTY) : row[2];
  }
  function fill(record, type, options, isOurs) {
    var rows = type.rows, name = type.name;
    record[name] = true;
    for (var i = 0; i < rows.length; i++) {
      var row = rows[i], value = options === undefined ? undefined : options[row[0]];
      record[row[0]] = value === undefined ? unstated(row, name) : isOurs ? value : row[1](value);
    }
    if (type.settle !== undefined) type.settle(record);
  }
  function complete(record, type, given) {
    if (type.parent === undefined) return;
    complete(record, type.parent, given);
    fill(record, type, given, true);
  }

  function addType(name, parent, rows, more) {
    var type = types[name] = { __proto__: null, name: name, parent: types[parent] };
    var Base = type.parent.Interface;
    more = more || {};
    type.settle = more.settle;
    type.rows = join(inOrder(more.shared || []), inOrder(join(rows, more.members || [])));
    if (more.isAbstract) {
      type.Interface = { [name]: class extends Base { constructor() { idl.illegal(); } } }[name];
    } else {
      type.Interface = { [name]: class extends Base {
        constructor(kind, options = undefined) {
          idl.needArguments(arguments, more.needed || 1, name);
          kind = text(kind);
          options = idl.dictionary(options, name);
          super(kind, options);
          fill(records.get(this), type, options, false);
        }
      } }[name];
      if (more.needed) define(type.Interface, 'length', { value: more.needed });
    }
    type.prototype = type.Interface.prototype;
    each(rows, function(row) { attribute(name, row[0]); });
    idl.expose(type.Interface);
    return type.Interface;
  }
  function rowOf(type, key) {
    for (var i = 0; i < type.rows.length; i++) if (type.rows[i][0] === key) return type.rows[i];
    return rowOf(type.parent, key);
  }
  function addInitializer(name, keys) {
    var called = 'init' + name, rows = [];
    each(keys, function(key) {
      rows[rows.length] = typeof key === 'string' ? rowOf(types[name], key) : key;
    });
    method(name, { [called](kind) {
      idl.needArguments(arguments, 1, called);
      var record = recordOf(this, name), values = create(null);
      kind = text(kind);
      var bubbles = !!arguments[1], cancelable = !!arguments[2];
      for (var i = 0; i < rows.length; i++) {
        values[rows[i][0]] = arguments[i + 3] === undefined
          ? unstated(rows[i], called) : rows[i][1](arguments[i + 3]);
      }
      if (record.isDispatched) return;
      initialize(record, kind, bubbles, cancelable);
      for (var key in values) record[key] = values[key];
    } });
  }

  types.Event = { __proto__: null, name: 'Event', Interface: Event, prototype: Event.prototype };
  constants('Event', { NONE: 0, CAPTURING_PHASE: 1, AT_TARGET: 2, BUBBLING_PHASE: 3 });
  idl.expose(Event);

  events.recordOf = recordOf;
  events.find = function(event) { return records.get(event); };
  events.make = function(name, kind, given, isTrusted) {
    var type = types[name], event = create(type.prototype);
    begin(event, kind, given, isTrusted !== false);
    complete(records.get(event), type, given);
    return event;
  };
  events.has = function(name) { return name in types; };
  events.NEEDED = NEEDED;
  events.addType = addType;
  events.addInitializer = addInitializer;
  events.attribute = attribute;
  events.method = method;
  events.constants = constants;
  events.fill = fill;
  events.inOrder = inOrder;
  events.types = types;
  events.records = records;
  define(globalThis, '__eventCore', { configurable: true, writable: true, value: events });
})();
