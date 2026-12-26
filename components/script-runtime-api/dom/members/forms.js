
  var each = kit.eachControl, listVersion = kit.listVersion, isArrayIndex = kit.isArrayIndex;
  var FormControls = defineClass('HTMLFormControlsCollection', HTMLCollection);
  var RadioNodes = defineClass('RadioNodeList', NodeList);
  var Options = defineClass('HTMLOptionsCollection', HTMLCollection);
  var hasOwn = Object.prototype.hasOwnProperty;
  var kept = new WeakMap(), reserved = new Set(['__ref']);
  [EventTarget, Node, Element].forEach(function(Class) {
    Object.getOwnPropertyNames(Class.prototype).forEach(function(name) { if (name !== 'id') reserved.add(name); });
  });

  function controlList(ref, kind) {
    var found = [];
    each(ref, kind, function(control) { found.push(wrap(control)); });
    return found;
  }

  function namesOf(items) {
    var names = new Map();
    items.forEach(function(item) {
      var ref = refOf(item), id = attributeOf(ref, '', 'id'), name = attributeOf(ref, '', 'name');
      [id, name === id ? null : name].forEach(function(key) {
        if (!key) return;
        var list = names.get(key);
        if (list) list.push(item);
        else names.set(key, [item]);
      });
    });
    return names;
  }

  function formState(ref) {
    var state = get(kept, ref);
    if (!state) set(kept, ref, state = { version: null, controls: null, names: null, images: null, past: new Map() });
    var version = listVersion(ref, 'any');
    if (state.version !== version) {
      state.version = version;
      state.controls = controlList(ref, 'elements');
      state.names = state.images = null;
    }
    return state;
  }
  function controlNames(ref) {
    var state = formState(ref);
    return state.names || (state.names = namesOf(state.controls));
  }
  function imageNames(ref) {
    var state = formState(ref);
    return state.images || (state.images = namesOf(controlList(ref, 'images')));
  }

  function liveList(prototype, items) {
    return kit.liveNodeList({}, new WeakMap(), function(index) {
      var now = items();
      return index === undefined ? now.length : now[index] || null;
    }, prototype);
  }
  function namedList(names, ref, key) {
    var list = names(ref).get(key);
    if (!list) return null;
    if (list.length === 1) return list[0];
    return liveList(RadioNodes.prototype, function() { return names(ref).get(key) || []; });
  }

  function formNamed(ref, key) {
    if (key === '' || reserved.has(key)) return undefined;
    var state = formState(ref);
    var found = namedList(controlNames, ref, key) || namedList(imageNames, ref, key);
    if (found) {
      if (found.nodeType === 1) state.past.set(key, found);
      return found;
    }
    found = state.past.get(key);
    if (!found) return undefined;
    var owner = isHtml(found, ['img']) ? found.closest('form') : found.form;
    if (owner && refOf(owner) === ref) return found;
    state.past.delete(key);
    return undefined;
  }

  function ownControls(target, key) { return hasOwn.call(target, key); }
  kit.shapes.form = {
    __proto__: null,
    get: function(target, key, receiver) {
      if (typeof key !== 'string' || key === '__ref') return Reflect.get(target, key, receiver);
      if (isArrayIndex(key)) {
        var control = formState(target.__ref).controls[key];
        if (control) return control;
      } else if (!ownControls(target, key)) {
        var named = formNamed(target.__ref, key);
        if (named !== undefined) return named;
      }
      return Reflect.get(target, key, receiver);
    },
    has: function(target, key) {
      if (key in target) return true;
      if (typeof key !== 'string') return false;
      return isArrayIndex(key) ? +key < formState(target.__ref).controls.length
        : formNamed(target.__ref, key) !== undefined;
    },
    getOwnPropertyDescriptor: function(target, key) {
      if (typeof key === 'string' && key !== '__ref') {
        var index = isArrayIndex(key);
        var value = index ? formState(target.__ref).controls[key]
          : ownControls(target, key) ? undefined : formNamed(target.__ref, key);
        if (value !== undefined) return { value: value, writable: false, enumerable: index, configurable: true };
      }
      return Reflect.getOwnPropertyDescriptor(target, key);
    },
    ownKeys: function(target) {
      var keys = formState(target.__ref).controls.map(function(_, index) { return String(index); });
      controlNames(target.__ref).forEach(function(_, name) {
        if (!ownControls(target, name) && !isArrayIndex(name)) keys.push(name);
      });
      return keys.concat(Reflect.ownKeys(target));
    },
    set: function(target, key, value, receiver) {
      if (typeof key === 'string' && !ownControls(target, key) && !(key in target)) {
        if (isArrayIndex(key) || formNamed(target.__ref, key) !== undefined) return false;
      }
      return Reflect.set(target, key, value, receiver);
    },
    defineProperty: function(target, key, descriptor) {
      if (typeof key === 'string' && !ownControls(target, key)
          && (isArrayIndex(key) || formNamed(target.__ref, key) !== undefined)) return false;
      return Reflect.defineProperty(target, key, descriptor);
    },
    deleteProperty: function(target, key) {
      if (typeof key === 'string' && !ownControls(target, key)
          && (isArrayIndex(key) ? formState(target.__ref).controls[key] : formNamed(target.__ref, key)) !== undefined) return false;
      return Reflect.deleteProperty(target, key);
    }
  };

  var formControls = once(function(form) {
    var ref = refOf(form);
    return kit.namedCollection(FormControls.prototype, function() { return formState(ref).controls; },
      function(_, name) { return namedList(controlNames, ref, name); });
  });
  define('HTMLFormElement', {
    get elements() { htmlRef(this, ['form']); return formControls(this); },
    get length() { return formState(htmlRef(this, ['form'])).controls.length; }
  });
  Object.defineProperty(HTMLFormElement.prototype, Symbol.iterator, {
    configurable: true, writable: true, value: Array.prototype.values
  });
  define(FormControls.prototype, {
    namedItem(name) {
      need(1, arguments.length, 'namedItem');
      name = text(name);
      kit.items(this);
      return name === '' ? null : kit.named(this, name) || null;
    }
  });

  function radioValue(control) {
    return isHtml(control, ['input']) && control.type === 'radio' ? control.value : null;
  }
  define(RadioNodes.prototype, {
    get value() {
      for (var i = 0; i < this.length; i++) {
        var value = radioValue(this[i]);
        if (value !== null && this[i].checked) return value;
      }
      return '';
    },
    set value(wanted) {
      wanted = text(wanted);
      for (var i = 0; i < this.length; i++) {
        if (radioValue(this[i]) === wanted) { this[i].checked = true; return; }
      }
    }
  });

  var controlsInside = once(function(fieldset) {
    var ref = refOf(fieldset), items = kit.liveItems(fieldset, 'any', function(from, append) { each(from, 'fieldset', append); });
    function names() { return namesOf(items()); }
    return kit.namedCollection(FormControls.prototype, items, function(_, name) { return namedList(names, ref, name); });
  });
  define('HTMLFieldSetElement', {
    get type() { htmlRef(this, ['fieldset']); return 'fieldset'; },
    get elements() { htmlRef(this, ['fieldset']); return controlsInside(this); }
  });
  define('HTMLLegendElement', {
    get form() {
      htmlRef(this, ['legend']);
      return isHtml(this.parentNode, ['fieldset']) ? this.parentNode.form : null;
    }
  });
  define('HTMLTextAreaElement', { get type() { htmlRef(this, ['textarea']); return 'textarea'; } });

  var options = once(function(select) {
    var collection = kit.namedCollection(Options.prototype,
      kit.liveItems(select, 'any', function(ref, append) { each(ref, 'select', append); }), undefined,
      function(index, value) { putOption(select, index, value); });
    set(optionOwners, collection, select);
    return collection;
  });
  var optionOwners = new WeakMap();
  var selected = once(function(select) {
    return kit.liveElements(select, 'any', function(ref, append) { each(ref, 'selected', append); });
  });
  function selectOf(collection) {
    var select = get(optionOwners, collection);
    if (!select) throw new TypeError('Illegal invocation');
    return select;
  }
  function setOptionCount(select, wanted) {
    wanted = wanted >>> 0;
    var now = options(select), count = now.length;
    if (wanted > count) {
      if (wanted > 100000) return;
      var added = kit.ownerDocument(select).createDocumentFragment();
      for (var i = count; i < wanted; i++) added.appendChild(create(select, 'option'));
      select.appendChild(added);
      return;
    }
    controlList(refOf(select), 'select').slice(wanted).reverse().forEach(function(option) { option.remove(); });
  }
  function putOption(select, index, value) {
    var now = options(select);
    if (value === null || value === undefined) {
      if (index < now.length) now[index].remove();
      return;
    }
    if (!isHtml(value, ['option'])) throw new TypeError('Expected an option');
    if (index < now.length) {
      now[index].parentNode.replaceChild(value, now[index]);
      return;
    }
    if (index > now.length) setOptionCount(select, index);
    select.appendChild(value);
  }
  kit.shapes.select = {
    __proto__: null,
    get: function(target, key, receiver) {
      if (isArrayIndex(key)) {
        var option = options(wrap(target.__ref))[key];
        if (option) return option;
      }
      return Reflect.get(target, key, receiver);
    },
    has: function(target, key) {
      return isArrayIndex(key) && +key < options(wrap(target.__ref)).length || key in target;
    },
    getOwnPropertyDescriptor: function(target, key) {
      var option = isArrayIndex(key) ? options(wrap(target.__ref))[key] : undefined;
      if (option) return { value: option, writable: true, enumerable: true, configurable: true };
      return Reflect.getOwnPropertyDescriptor(target, key);
    },
    ownKeys: function(target) {
      return Object.keys(options(wrap(target.__ref))).filter(isArrayIndex).concat(Reflect.ownKeys(target));
    },
    set: function(target, key, value, receiver) {
      if (!isArrayIndex(key)) return Reflect.set(target, key, value, receiver);
      putOption(wrap(target.__ref), +key, value);
      return true;
    },
    defineProperty: function(target, key, descriptor) {
      if (!isArrayIndex(key)) return Reflect.defineProperty(target, key, descriptor);
      if (!('value' in descriptor)) return false;
      putOption(wrap(target.__ref), +key, descriptor.value);
      return true;
    },
    deleteProperty: function(target, key) {
      return !(isArrayIndex(key) && +key < options(wrap(target.__ref)).length) && Reflect.deleteProperty(target, key);
    }
  };
  define('HTMLSelectElement', {
    get type() { htmlRef(this, ['select']); return this.multiple ? 'select-multiple' : 'select-one'; },
    get options() { htmlRef(this, ['select']); return options(this); },
    get selectedOptions() { htmlRef(this, ['select']); return selected(this); },
    get length() { htmlRef(this, ['select']); return options(this).length; },
    set length(count) { htmlRef(this, ['select']); setOptionCount(this, count); }
  });
  Object.defineProperty(HTMLSelectElement.prototype, Symbol.iterator, {
    configurable: true, writable: true, value: Array.prototype.values
  });
  define(Options.prototype, {
    get length() { return kit.items(this).length; },
    set length(count) { setOptionCount(selectOf(this), count); },
    add(element, before = null) {
      var select = selectOf(this);
      need(1, arguments.length, 'add');
      select.add(element, before);
    },
    remove(index) {
      var select = selectOf(this);
      need(1, arguments.length, 'remove');
      select.remove(index | 0);
    },
    get selectedIndex() { return selectOf(this).selectedIndex; },
    set selectedIndex(index) { selectOf(this).selectedIndex = index; }
  });

  function selectAround(option) {
    var at = option.parentNode;
    if (isHtml(at, ['optgroup'])) at = at.parentNode;
    return isHtml(at, ['select']) ? at : null;
  }
  define('HTMLOptionElement', {
    get form() {
      htmlRef(this, ['option']);
      var select = selectAround(this);
      return select && select.form;
    },
    get index() {
      htmlRef(this, ['option']);
      var select = selectAround(this);
      return select ? Math.max(0, placeIn(options(select), this)) : 0;
    }
  });
  var suggested = once(function(list) {
    return kit.liveElements(list, '', function(ref, append) { kit.byTagName(ref, XHTML_NS, 'option', append); });
  });
  define('HTMLDataListElement', { get options() { htmlRef(this, ['datalist']); return suggested(this); } });
