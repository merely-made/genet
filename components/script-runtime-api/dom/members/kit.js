(function() {
  var kit = globalThis.__domKit;
  delete globalThis.__domKit;
  if (globalThis.window !== globalThis) return kit.finish();
  var XHTML_NS = 'http://www.w3.org/1999/xhtml';
  var refs = kit.refs, get = kit.get, set = kit.set, wrap = kit.wrap;
  var attributeOf = kit.attribute, nameOf = kit.localName, namespaceOf = kit.namespace;
  var createIn = Document.prototype.createElementNS;

  function refOf(node) { return get(refs, node); }

  function htmlRef(node, names) {
    var ref = kit.elementRef(node);
    if (names && names.indexOf(nameOf(ref)) < 0) throw new TypeError('Illegal invocation');
    return ref;
  }

  function isHtml(node, names) {
    if (node === null || typeof node !== 'object') return false;
    var ref = refOf(node);
    return !!ref && node.nodeType === 1 && namespaceOf(ref) === XHTML_NS && names.indexOf(nameOf(ref)) >= 0;
  }

  function create(owner, name) {
    return kit.apply(createIn, kit.ownerDocument(owner), [XHTML_NS, name]);
  }

  function define(name, members) {
    var holder = typeof name === 'string' ? globalThis[name].prototype : name;
    Object.defineProperties(holder, Object.getOwnPropertyDescriptors(members));
  }

  function defineClass(name, parent) {
    var Class = {
      [name]: function() { throw new TypeError('Illegal constructor'); }
    }[name];
    Class.prototype = Object.create(parent ? parent.prototype : Object.prototype, {
      constructor: { configurable: true, writable: true, value: Class },
      [Symbol.toStringTag]: { configurable: true, value: name }
    });
    Object.defineProperty(Class, 'prototype', { writable: false });
    if (parent) Object.setPrototypeOf(Class, parent);
    Object.defineProperty(globalThis, name, { configurable: true, writable: true, value: Class });
    return Class;
  }

  function once(make) {
    var made = new WeakMap();
    return function(owner) {
      var value = get(made, owner);
      if (value === undefined) set(made, owner, value = make(owner));
      return value;
    };
  }

  function need(count, given, name) {
    if (given < count) throw new TypeError(name + ' needs ' + count + (count === 1 ? ' argument' : ' arguments'));
  }

  function text(value) {
    if (typeof value === 'symbol') throw new TypeError('Cannot convert a Symbol to a string');
    return String(value);
  }

  function badIndex() { throw new DOMException('The index is out of range', 'IndexSizeError'); }
  function badState(what) { throw new DOMException(what, 'InvalidStateError'); }

  function reflect(name, attribute) {
    return {
      get: function() { return attributeOf(kit.elementRef(this), '', attribute) || ''; },
      set: function(value) { kit.setAttribute(this, attribute, text(value)); },
      configurable: true, enumerable: true
    };
  }
