
  defineClass('XMLDocument', Document);
  defineClass('DOMImplementation');
  var implementationOwners = new WeakMap();
  var implementationOf = once(function(doc) {
    var implementation = Object.create(DOMImplementation.prototype);
    set(implementationOwners, implementation, doc);
    return implementation;
  });
  function implementationOwner(implementation) {
    var doc = get(implementationOwners, implementation);
    if (!doc) throw new TypeError('Illegal invocation');
    return doc;
  }

  var XML_TYPES = { __proto__: null, [XHTML_NS]: 'application/xhtml+xml', 'http://www.w3.org/2000/svg': 'image/svg+xml' };

  define('DOMImplementation', {
    createDocumentType(name, publicId, systemId) {
      var owner = implementationOwner(this);
      need(3, arguments.length, 'createDocumentType');
      name = text(name);
      publicId = text(publicId);
      systemId = text(systemId);
      if (/[\0\t\n\f\r >]/.test(name)) {
        throw new DOMException("'" + name + "' is no valid name for a document type", 'InvalidCharacterError');
      }
      return kit.newDoctype(owner, name, publicId, systemId);
    },
    createDocument(namespace, qualifiedName) {
      implementationOwner(this);
      need(2, arguments.length, 'createDocument');
      var doctype = arguments[2];
      namespace = orNull(namespace);
      qualifiedName = qualifiedName === null ? '' : text(qualifiedName);
      if (doctype === undefined) doctype = null;
      if (doctype !== null && !(refOf(doctype) && doctype.nodeType === 10)) {
        throw new TypeError('createDocument: the third argument is no DocumentType');
      }
      var doc = kit.newDocument('xml', XML_TYPES[namespace] || 'application/xml');
      Object.setPrototypeOf(doc, XMLDocument.prototype);
      var root = qualifiedName ? doc.createElementNS(namespace, qualifiedName) : null;
      if (doctype) doc.appendChild(doctype);
      if (root) doc.appendChild(root);
      return doc;
    },
    createHTMLDocument() {
      implementationOwner(this);
      var title = arguments[0] === undefined ? null : text(arguments[0]);
      var doc = kit.newDocument('html', 'text/html');
      doc.appendChild(kit.newDoctype(doc, 'html', '', ''));
      var root = doc.appendChild(doc.createElement('html')), head = root.appendChild(doc.createElement('head'));
      if (title !== null) head.appendChild(doc.createElement('title')).appendChild(doc.createTextNode(title));
      root.appendChild(doc.createElement('body'));
      return doc;
    },
    hasFeature() { implementationOwner(this); return true; }
  });
  define('Document', {
    get implementation() { nodeRef(this); return implementationOf(this); }
  });

  var AS_CHILD = ['after', 'before', 'remove', 'replaceWith'], AS_PARENT = ['append', 'prepend', 'replaceChildren'];
  [[Element, AS_CHILD.concat(AS_PARENT, 'slot')], [CharacterData, AS_CHILD], [DocumentType, AS_CHILD],
    [Document, AS_PARENT], [DocumentFragment, AS_PARENT]].forEach(function(entry) {
    var hidden = Object.create(null);
    entry[1].sort().forEach(function(name) { hidden[name] = true; });
    Object.defineProperty(entry[0].prototype, Symbol.unscopables, { value: hidden, configurable: true });
  });
