
  var XML_NS = 'http://www.w3.org/XML/1998/namespace', XMLNS_NS = 'http://www.w3.org/2000/xmlns/';
  [['ENTITY_REFERENCE_NODE', 5], ['ENTITY_NODE', 6], ['NOTATION_NODE', 12]].forEach(function(pair) {
    var constant = { value: pair[1], enumerable: true };
    Object.defineProperty(Node, pair[0], constant);
    Object.defineProperty(Node.prototype, pair[0], constant);
  });

  function namespaceHolder(node) {
    switch (node.nodeType) {
      case 1: return node;
      case 9: return node.documentElement;
      case 10: case 11: return null;
      case 2: return node.ownerElement;
      default: return node.parentElement;
    }
  }

  function findNamespace(node, prefix) {
    if (!namespaceHolder(node)) return null;
    if (prefix === 'xml') return XML_NS;
    if (prefix === 'xmlns') return XMLNS_NS;
    for (var at = namespaceHolder(node); at; at = at.parentElement) {
      var own = at.namespaceURI;
      if (own !== null && own !== '' && (at.prefix || null) === prefix) return own;
      var declared = prefix === null ? at.getAttributeNS(XMLNS_NS, 'xmlns')
        : at.getAttributeNS(XMLNS_NS, prefix);
      if (declared !== null && (prefix !== null || !at.hasAttributeNS(XMLNS_NS, 'xmlns')
          || at.getAttributeNodeNS(XMLNS_NS, 'xmlns').prefix === null)) return declared || null;
    }
    return null;
  }

  function findPrefix(node, namespace) {
    for (var at = namespaceHolder(node); at; at = at.parentElement) {
      if (at.namespaceURI === namespace && at.prefix) return at.prefix;
      var attributes = at.attributes;
      for (var i = 0; i < attributes.length; i++) {
        if (attributes[i].prefix === 'xmlns' && attributes[i].value === namespace) return attributes[i].localName;
      }
    }
    return null;
  }

  function nodeRef(node) {
    var ref = refOf(node);
    if (!ref) throw new TypeError('Illegal invocation');
    return ref;
  }

  function orNull(value) {
    return value === null || value === undefined || value === '' ? null : text(value);
  }

  define('Node', {
    lookupPrefix(namespace) {
      nodeRef(this);
      need(1, arguments.length, 'lookupPrefix');
      namespace = orNull(namespace);
      return namespace === null ? null : findPrefix(this, namespace);
    },
    lookupNamespaceURI(prefix) {
      nodeRef(this);
      need(1, arguments.length, 'lookupNamespaceURI');
      return findNamespace(this, orNull(prefix));
    },
    isDefaultNamespace(namespace) {
      nodeRef(this);
      need(1, arguments.length, 'isDefaultNamespace');
      return findNamespace(this, null) === orNull(namespace);
    }
  });

  ['nextElementSibling', 'previousElementSibling'].forEach(function(name) {
    Object.defineProperty(CharacterData.prototype, name,
      Object.getOwnPropertyDescriptor(Element.prototype, name));
  });

  define('Element', {
    closest(selectors) {
      need(1, arguments.length, 'closest');
      return wrap(kit.selectorResult(kit.closest(nodeRef(this), text(selectors), String(kit.isHtmlDocument(kit.ownerDocument(this))))));
    },
    webkitMatchesSelector(selectors) {
      need(1, arguments.length, 'webkitMatchesSelector');
      return this.matches(selectors);
    },
    checkVisibility(options) {
      nodeRef(this);
      options = options === undefined || options === null ? {} : options;
      if (typeof options !== 'object' && typeof options !== 'function') throw new TypeError('Expected a dictionary');
      if (!this.getClientRects().length || getComputedStyle(this).display === 'contents') return false;
      if ((options.visibilityProperty || options.checkVisibilityCSS)
          && getComputedStyle(this).visibility !== 'visible') return false;
      if (options.opacityProperty || options.checkOpacity) {
        for (var at = this; at; at = at.parentElement || (at.getRootNode().host || null)) {
          if (Number(getComputedStyle(at).opacity) === 0) return false;
        }
      }
      return true;
    }
  });
  Object.defineProperty(Element.prototype, 'slot', {
    get: function() { return attributeOf(nodeRef(this), '', 'slot') || ''; },
    set: function(value) { nodeRef(this); kit.setAttribute(this, 'slot', text(value)); },
    configurable: true, enumerable: true
  });

  function attributeNamed(ref, name) { return attributeOf(ref, '', name); }

  define('Document', {
    getElementsByName(name) {
      need(1, arguments.length, 'getElementsByName');
      name = text(name);
      return kit.liveNodes(this, 'any', function(ref, append) {
        kit.byTagName(ref, XHTML_NS, '*', function(found) {
          if (attributeNamed(found, 'name') === name) append(found);
        });
      });
    },
    clear() { nodeRef(this); },
    captureEvents() { nodeRef(this); },
    releaseEvents() { nodeRef(this); },
    get hidden() { nodeRef(this); return this.visibilityState !== 'visible'; },
    get visibilityState() {
      nodeRef(this);
      return this.defaultView && pageHidden() !== '1' ? 'visible' : 'hidden';
    }
  });
  var pageHidden = kit.pageHidden, eventTask = kit.eventTask;
  globalThis.__visibilityChanged = function() {
    eventTask(function() { kit.fire(document, 'Event', 'visibilitychange', { __proto__: null, bubbles: true }); });
  };
  kit.documentCollection('embeds', function(doc) { return kit.liveByTagName(doc, 'embed'); });
  kit.documentCollection('plugins', function(doc) { return doc.embeds; });
  kit.documentCollection('applets', function() { return kit.collection(function() { return []; }); });
  kit.documentCollection('anchors', function(doc) {
    return kit.liveElements(doc, 'any', function(ref, append) {
      kit.byTagName(ref, XHTML_NS, 'a', function(found) {
        if (attributeNamed(found, 'name') !== null) append(found);
      });
    });
  });
  [['fgColor', 'text'], ['linkColor', 'link'], ['vlinkColor', 'vlink'], ['alinkColor', 'alink'], ['bgColor', 'bgcolor']]
    .forEach(function(pair) {
      Object.defineProperty(Document.prototype, pair[0], {
        get: function() {
          nodeRef(this);
          var body = this.body;
          return isHtml(body, ['body']) ? body.getAttribute(pair[1]) || '' : '';
        },
        set: function(value) {
          nodeRef(this);
          var body = this.body;
          value = value === null ? '' : text(value);
          if (isHtml(body, ['body'])) body.setAttribute(pair[1], value);
        },
        configurable: true, enumerable: true
      });
    });
