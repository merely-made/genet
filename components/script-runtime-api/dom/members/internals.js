
  var internalsOf = kit.internals, internalsTargets = new WeakMap(), internalsGiven = new WeakMap();
  var stateHolders = new WeakMap(), heldStates = new WeakMap();
  var VALIDITY_FLAGS = ['badInput', 'customError', 'patternMismatch', 'rangeOverflow', 'rangeUnderflow',
    'stepMismatch', 'tooLong', 'tooShort', 'typeMismatch', 'valueMissing'];
  var idlDictionary = globalThis.__webIdl.dictionary, idlList = globalThis.__webIdl.list;
  var StateSet = Set, stateSetMembers = {};
  ['add', 'clear', 'delete', 'entries', 'forEach', 'has', 'values'].forEach(function(name) { stateSetMembers[name] = Set.prototype[name]; });
  var countStates = Object.getOwnPropertyDescriptor(Set.prototype, 'size').get;

  defineClass('ElementInternals');
  defineClass('CustomStateSet');

  function notSupported(what) { throw new DOMException(what, 'NotSupportedError'); }
  function internalsTarget(internals) {
    var target = get(internalsTargets, internals);
    if (!target) throw new TypeError('Illegal invocation');
    return target;
  }
  function ownControl(internals) {
    var target = internalsTarget(internals), definition = kit.definition(target);
    if (!definition || !definition.formAssociated) notSupported('The element is no form control');
    return target;
  }

  define('HTMLElement', {
    attachInternals() {
      var ref = htmlRef(this), definition = kit.definition(this);
      if (!definition || definition.customizedBuiltIn) notSupported('The element is no autonomous custom element');
      if (definition.disabledFeatures.indexOf('internals') >= 0) notSupported('The element has its internals disabled');
      var state = String(kit.customState(ref));
      if (get(internalsGiven, this) || state !== 'precustomized' && state !== 'custom') {
        notSupported('The internals are taken or the element is not constructed yet');
      }
      var internals = Object.create(ElementInternals.prototype);
      set(internalsTargets, internals, this);
      set(internalsGiven, this, true);
      return internals;
    }
  });

  var statesOf = once(function(internals) {
    var states = Object.create(CustomStateSet.prototype);
    set(stateHolders, states, refOf(get(internalsTargets, internals)));
    set(heldStates, states, new StateSet());
    return states;
  });
  define('ElementInternals', {
    get shadowRoot() { return wrap(internalsOf(refOf(internalsTarget(this)), 'shadow')) || null; },
    setFormValue(value, state) {
      need(1, arguments.length, 'setFormValue');
      var target = internalsTarget(this), own = kit.ownValue(value);
      kit.ownValue(state);
      ownControl(this);
      internalsOf(refOf(target), 'value', own.kind, own.data);
    },
    get form() { return kit.formOwner(ownControl(this)); },
    setValidity(flags, message, anchor) {
      internalsTarget(this);
      var given = idlDictionary(flags, 'setValidity') || {}, bits = 0;
      VALIDITY_FLAGS.forEach(function(name, place) { if (given[name]) bits |= 1 << place; });
      message = message === undefined ? '' : text(message);
      if (anchor !== undefined) htmlRef(anchor);
      var ref = refOf(ownControl(this));
      if (bits && message === '') throw new TypeError('A control that is not valid needs a message');
      internalsOf(ref, 'validity', String(bits), bits ? message.replace(/\r\n?/g, '\n') : '');
      if (internalsOf(ref, 'anchor', '', anchor === undefined ? ref : refOf(anchor)) === '0') {
        throw new DOMException('The anchor is not inside the element', 'NotFoundError');
      }
    },
    get willValidate() { return kit.validityOf(refOf(ownControl(this)), 'willValidate') === 'true'; },
    get validity() { return kit.validity(ownControl(this)); },
    get validationMessage() { return kit.validityOf(refOf(ownControl(this)), 'validationMessage'); },
    checkValidity() { return kit.validate(ownControl(this), false); },
    reportValidity() { return kit.validate(ownControl(this), true); },
    get labels() {
      var target = ownControl(this);
      return kit.labelsOf(target, refOf(target));
    },
    get states() {
      internalsTarget(this);
      return statesOf(this);
    }
  });

  function statesIn(states) {
    var held = get(heldStates, states);
    if (!held) throw new TypeError('Illegal invocation');
    return held;
  }
  function withStates(name) {
    return { [name]() { return kit.apply(stateSetMembers[name], statesIn(this), []); } }[name];
  }
  define('CustomStateSet', {
    get size() { return kit.apply(countStates, statesIn(this), []); },
    add(value) {
      var held = statesIn(this);
      need(1, arguments.length, 'add');
      value = text(value);
      kit.apply(stateSetMembers.add, held, [value]);
      internalsOf(get(stateHolders, this), 'enter', value);
      return this;
    },
    clear() {
      var held = statesIn(this), holder = get(stateHolders, this);
      kit.apply(stateSetMembers.forEach, held, [function(value) { internalsOf(holder, 'leave', value); }]);
      kit.apply(stateSetMembers.clear, held, []);
    },
    delete(value) {
      var held = statesIn(this);
      need(1, arguments.length, 'delete');
      value = text(value);
      internalsOf(get(stateHolders, this), 'leave', value);
      return kit.apply(stateSetMembers.delete, held, [value]);
    },
    has(value) {
      var held = statesIn(this);
      need(1, arguments.length, 'has');
      return kit.apply(stateSetMembers.has, held, [text(value)]);
    },
    entries: withStates('entries'),
    forEach(callback, self) {
      var held = statesIn(this), states = this;
      if (typeof callback !== 'function') throw new TypeError('The callback is not a function');
      kit.apply(stateSetMembers.forEach, held, [function(value) { kit.apply(callback, self, [value, value, states]); }]);
    },
    values: withStates('values')
  });
  define('CustomStateSet', { keys: CustomStateSet.prototype.values });
  Object.defineProperty(CustomStateSet.prototype, Symbol.iterator, {
    configurable: true, writable: true, value: CustomStateSet.prototype.values
  });
