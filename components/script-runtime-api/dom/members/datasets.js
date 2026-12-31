
  var DATA_OWNERS = [XHTML_NS, 'http://www.w3.org/2000/svg', 'http://www.w3.org/1998/Math/MathML'];
  var isData = /^data-[^A-Z]*$/, hasNoKey = /-[a-z]/;

  function dataAttribute(key) {
    return 'data-' + key.replace(/[A-Z]/g, function(letter) { return '-' + letter.toLowerCase(); });
  }
  function dataKey(attribute) {
    return attribute.slice(5).replace(/-([a-z])/g, function(_, letter) { return letter.toUpperCase(); });
  }
  function dataValue(ref, key) {
    if (typeof key !== 'string' || hasNoKey.test(key)) return undefined;
    var value = attributeOf(ref, '', dataAttribute(key));
    return value === null ? undefined : value;
  }

  var setData = kit.scoped(kit.setAttribute), removeData = kit.scoped(kit.removeAttribute);

  defineClass('DOMStringMap');
  var datasetOf = once(function(element) {
    var ref = refOf(element);
    return new Proxy(Object.create(DOMStringMap.prototype), {
      get: function(target, key, receiver) {
        var value = dataValue(ref, key);
        return value === undefined ? Reflect.get(target, key, receiver) : value;
      },
      has: function(target, key) { return dataValue(ref, key) !== undefined || Reflect.has(target, key); },
      set: function(target, key, value, receiver) {
        if (typeof key !== 'string') return Reflect.set(target, key, value, receiver);
        value = text(value);
        if (hasNoKey.test(key)) throw new DOMException('A hyphen before a small letter has no attribute', 'SyntaxError');
        setData(element, dataAttribute(key), value);
        return true;
      },
      defineProperty: function(target, key, descriptor) {
        if (typeof key !== 'string') return Reflect.defineProperty(target, key, descriptor);
        if (!('value' in descriptor)) return false;
        this.set(target, key, descriptor.value);
        return true;
      },
      deleteProperty: function(target, key) {
        if (dataValue(ref, key) === undefined) return Reflect.deleteProperty(target, key);
        removeData(ref, dataAttribute(key));
        return true;
      },
      ownKeys: function(target) {
        var names = kit.attributeNames(ref);
        return (names ? names.split(' ') : []).filter(function(name) { return isData.test(name); })
          .map(dataKey).concat(Reflect.ownKeys(target));
      },
      getOwnPropertyDescriptor: function(target, key) {
        var value = dataValue(ref, key);
        if (value === undefined) return Reflect.getOwnPropertyDescriptor(target, key);
        return { value: value, writable: true, enumerable: true, configurable: true };
      },
      preventExtensions: function() { return false; }
    });
  });

  define('Element', {
    get dataset() {
      return DATA_OWNERS.indexOf(namespaceOf(nodeRef(this))) < 0 ? undefined : datasetOf(this);
    }
  });
