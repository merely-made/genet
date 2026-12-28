(function() {
  var eventCore = globalThis.__eventCore;
  var domAgentDispatch = globalThis.__domAgentDispatch;
  var domRegisterHooks = globalThis.__domRegisterHooks;
  var makeHtmlDdaProxy = globalThis.__domMakeHtmlDdaProxy;
  delete globalThis.__domMakeHtmlDdaProxy;
  var makeNodeListLengthGetter = globalThis.__domMakeNodeListLengthGetter;
  delete globalThis.__domMakeNodeListLengthGetter;
  var queueTask = globalThis.__queueTask, eventTask = globalThis.__agentTimers.eventTask;
  var domRealmHooks, formBindings, privateValidateForm;
  var hostFocusedRef = null, publishFocus = globalThis.__publishFocus;
  delete globalThis.__publishFocus;
  var focusFact = globalThis.__focusFact;
  delete globalThis.__focusFact;
  var focusSteps = globalThis.__agentTimers;
  if (focusSteps.focusGeneration === undefined) focusSteps.focusGeneration = 0;
  function setFocusRef(ref, shows, child, told, force) {
    focusedChild = child || null;
    toldFrame = !!told;
    forcedFocus = !!force;
    hostFocusedRef = ref;
    publishFocus(ref || docRef, shows, !!child);
  }
  var focusParent = globalThis.__parentNode, focusType = globalThis.__nodeType;
  var focusBody = globalThis.__documentBody, focusRoot = globalThis.__documentElement;
  var focusShadowHost = globalThis.__shadowHost;
  var nativeFormOwner = globalThis.__formControlOwner, nativeFormReflect = globalThis.__reflectNode;
  var formNamespace = globalThis.__namespaceURI, formNodeType = globalThis.__nodeType;
  var formSplit = String.prototype.split, formParse = JSON.parse, formTypeError = TypeError;
  var nativeHostFormEdit;
  var formRefs = globalThis.__agentTimers.domFormRefs;
  var documentCollectionGetters = globalThis.__agentTimers.domDocumentCollectionGetters;
  if (!documentCollectionGetters) {
    documentCollectionGetters = globalThis.__agentTimers.domDocumentCollectionGetters = new WeakMap();
  }
  var nodeDispatchers = globalThis.__agentTimers.domNodeDispatch;
  var reportListenerException = globalThis.__agentTimers.reportException;
  var formEventCreators = globalThis.__agentTimers.domFormEventCreators;
  var documentMetadata = globalThis.__agentTimers.domDocumentMetadata;
  var responseDocumentState = globalThis.__agentTimers.domResponseDocumentState;
  if (!responseDocumentState) {
    responseDocumentState = globalThis.__agentTimers.domResponseDocumentState = { hasParsed: false };
  }
  if (!formEventCreators) formEventCreators = globalThis.__agentTimers.domFormEventCreators = new WeakMap();
  var rangeShared = globalThis.__agentTimers.domRanges ||
      (globalThis.__agentTimers.domRanges = { live: false });
  var nativeNodeFacts = globalThis.__nodeFacts, nativeComposedRoot = globalThis.__composedRoot;
  var nativePlainInsert = globalThis.__plainInsert, nativePlainRemove = globalThis.__plainRemove;
  var nativePlainText = globalThis.__plainText, nativePlainMarkup = globalThis.__plainMarkup;
  var nativeMutationDue = globalThis.__mutationDue, nativeFrameInside = globalThis.__frameInside;
  delete globalThis.__nodeFacts;
  delete globalThis.__composedRoot;
  delete globalThis.__plainInsert;
  delete globalThis.__plainRemove;
  delete globalThis.__plainText;
  delete globalThis.__plainMarkup;
  delete globalThis.__mutationDue;
  delete globalThis.__frameInside;
  var layers = { __proto__: null, isLive: false, keepsFocus: false, sawPress: false, watched: null };
  var askLayers = globalThis.__layers;
  delete globalThis.__layers;
  function layerAttribute(ref, name) {
    return layers.watched && layers.watched[name] ? nativeReadContentAttribute(ref, '', name) : undefined;
  }
  function pressPointer(type, target) {
    if (!layers.press || type !== 'pointerdown' && type !== 'pointerup') return;
    layers.sawPress = true;
    layers.press(type === 'pointerdown', target);
  }
  function pressKey(target, text) {
    var details = applyDOMBrand(formParse, undefined, [text]), down = details.down !== false;
    var closes = down && details.key === 'Escape' && !details.alt && !details.ctrl && !details.meta;
    if (down && details.key !== 'Escape' && layers.activated) layers.activated();
    if (!formBindings.key(target, text)) return false;
    return !(closes && layers.closeRequested && layers.closeRequested());
  }

  function fireAt(node, name, kind, given, source) {
    return applyDOMBrand(dispatchNodeEvent, node, [eventCore.make(name, kind, given), source]);
  }
  var webglCanvasBridge = globalThis.__agentTimers.webglCanvasBridge = {
    bind: null,
    update: function(canvas, key) {
      if (key) setContentAttribute(canvas, 'data-genet-external-texture-key', key);
      else moRemoveAttribute(canvas.__ref, 'data-genet-external-texture-key');
    },
    event: function(canvas, type, offscreen) {
      var given = { __proto__: null, cancelable: true };
      if (!offscreen) return fireAt(canvas, 'WebGLContextEvent', type, given);
      return eventCore.dispatch(canvas, undefined, eventCore.make('WebGLContextEvent', type, given), '', false);
    }
  };
  var userAgentString = String, userAgentNumber = Number;
  var userAgentSetPrototypeOf = Object.setPrototypeOf;
  delete globalThis.__domAgentDispatch;
  delete globalThis.__domRegisterHooks;

  if (!Object.getOwnPropertyDescriptor(Object.prototype, '__proto__')) {
    var builtInObject = Object, getPrototype = Object.getPrototypeOf, setPrototype = Object.setPrototypeOf;
    var prototypeTypeError = TypeError;
    var prototypeAccessor = Object.getOwnPropertyDescriptor({
      get __proto__() {
        'use strict';
        return getPrototype(this);
      },
      set __proto__(prototype) {
        'use strict';
        if (this === null || this === undefined) throw new prototypeTypeError('Invalid __proto__ receiver');
        if (builtInObject(this) === this && (prototype === null || builtInObject(prototype) === prototype))
          setPrototype(this, prototype);
      }
    }, '__proto__');
    prototypeAccessor.enumerable = false;
    Object.defineProperty(Object.prototype, '__proto__', prototypeAccessor);
  }
  if (typeof String.prototype.substr !== 'function') {
    String.prototype.substr = function(start, length) {
      var value = String(this);
      var size = value.length;
      start = start === undefined ? 0 : Number(start);
      if (start !== start) start = 0;
      start = start < 0 ? Math.max(size + start, 0) : Math.min(start, size);
      start = start < 0 ? Math.ceil(start) : Math.floor(start);
      if (length === undefined) return value.slice(start);
      length = Number(length);
      if (length !== length || length <= 0) return '';
      length = length < 0 ? Math.ceil(length) : Math.floor(length);
      return value.slice(start, start + length);
    };
  }

  var wrappers = globalThis.__agentTimers.domWrappers;
  var gcWeakMapGet = WeakMap.prototype.get;
  var gcWeakMapSet = WeakMap.prototype.set;
  var gcWeakMapDelete = WeakMap.prototype.delete;
  var gcWeakMapHas = WeakMap.prototype.has;
  var gcWeakSetHas = WeakSet.prototype.has;
  function privateGet(map, key) { return applyDOMBrand(gcWeakMapGet, map, [key]); }
  function privateSet(map, key, value) { return applyDOMBrand(gcWeakMapSet, map, [key, value]); }
  function privateHas(map, key) { return applyDOMBrand(gcWeakMapHas, map, [key]); }
  function privateDelete(map, key) { return applyDOMBrand(gcWeakMapDelete, map, [key]); }
  function privateSetHas(set, key) { return applyDOMBrand(gcWeakSetHas, set, [key]); }
  var gcStringSplit = String.prototype.split;
  var gcStringIndexOf = String.prototype.indexOf;
  var gcStringSlice = String.prototype.slice;
  var gcDefineProperty = Object.defineProperty;
  var domObjectCreate = Object.create;
  var formValidityObjects = globalThis.__agentTimers.domValidityObjects;
  var formValidityOwners = globalThis.__agentTimers.domValidityOwners;
  var formValidityCreators = globalThis.__agentTimers.domValidityCreators;
  var formInvalidEventCreators = globalThis.__agentTimers.domInvalidEventCreators;
  var gcReflectNode = globalThis.__reflectNode;
  var domNodes = globalThis.__agentTimers.domNodes;
  var addDOMNode = WeakSet.prototype.add, applyDOMBrand = Reflect.apply;
  var gcCommaSeparator = { __proto__: null, toString: function() { return ','; } };
  var gcSemicolonSeparator = { __proto__: null, toString: function() { return ';'; } };

  var nodeBaseReaders = globalThis.__agentTimers.domBaseReaders;
  if (!nodeBaseReaders) nodeBaseReaders = globalThis.__agentTimers.domBaseReaders = new WeakMap();
  function nativeNodeBaseURI(ref, selector, fallback) { return __nodeBaseURI(ref, selector, fallback ?? ''); }
  var validatedElements = {
    __proto__: null, button: true, fieldset: true, input: true, object: true, output: true, select: true, textarea: true
  };
  function registerBaseReader(node, htmlName) {
    applyDOMBrand(gcWeakMapSet, formRefs, [node, node.__ref]);
    applyDOMBrand(gcWeakMapSet, nodeDispatchers, [node, dispatchNodeEvent]);
    nodeBaseReaders.set(node, nativeNodeBaseURI);
    if (htmlName === undefined) return;
    if (validatedElements[htmlName]) {
      applyDOMBrand(gcWeakMapSet, formValidityCreators, [node, validityObjectLocal]);
      applyDOMBrand(gcWeakMapSet, formInvalidEventCreators, [node, fireInvalidLocal]);
    } else if (htmlName === 'form' && !applyDOMBrand(gcWeakMapGet, formEventCreators, [node])) {
      applyDOMBrand(gcWeakMapSet, formEventCreators, [node, createFormEventLocal]);
    }
  }
  function createFormEventLocal(kind, value) {
    if (!formBindings) throw new formTypeError('Form operations unavailable');
    return formBindings.event(kind, value);
  }
  var wrapperGroups = globalThis.__agentTimers.domWrapperGroups;
  var templateContentHolds = globalThis.__agentTimers.domTemplateContents;

  var NAME_START = ":A-Z_a-z\\u00C0-\\u00D6\\u00D8-\\u00F6\\u00F8-\\u02FF\\u0370-\\u037D\\u037F-\\u1FFF\\u200C-\\u200D\\u2070-\\u218F\\u2C00-\\u2FEF\\u3001-\\uD7FF\\uF900-\\uFDCF\\uFDF0-\\uFFFD";
  var NAME_CHAR = NAME_START + "\\-.0-9\\u00B7\\u0300-\\u036F\\u203F-\\u2040";
  var NAME_RE = new RegExp("^[" + NAME_START + "][" + NAME_CHAR + "]*$");
  function validateName(name) {
    if (!NAME_RE.test(name)) {
      throw new DOMException("The string '" + name + "' is not a valid name.", "InvalidCharacterError");
    }
  }
  function validateElementName(name) {
    if (!/^(?:[A-Za-z][^\0\t\n\f\r \/>]*|[:_\u0080-\uFFFF][A-Za-z0-9.:_\-\u0080-\uFFFF]*)$/.test(name)) {
      throw new DOMException("The string '" + name + "' is not a valid element name.", "InvalidCharacterError");
    }
  }
  function validateAttributeName(name) {
    if (!name || /[\0\t\n\f\r \/=>]/.test(name)) {
      throw new DOMException("The string '" + name + "' is not a valid attribute name.", "InvalidCharacterError");
    }
  }
  function validateQName(qname) {
    validateName(qname);
    var parts = qname.split(':');
    if (parts.length > 2 || (parts.length === 2 && (parts[0] === '' || parts[1] === ''))) {
      throw new DOMException("The qualified name '" + qname + "' is not valid.", "InvalidCharacterError");
    }
  }
  function validateNS(ns, qname, attribute) {
    var colon = qname.indexOf(':');
    var prefix = colon === -1 ? null : qname.slice(0, colon);
    if (prefix !== null && (!prefix || /[\0\t\n\f\r \/>]/.test(prefix))) {
      throw new DOMException("The prefix '" + prefix + "' is not valid.", "InvalidCharacterError");
    }
    if (attribute) validateAttributeName(qname.slice(colon + 1));
    else validateElementName(qname.slice(colon + 1));
    if (prefix !== null && ns === null) {
      throw new DOMException("A prefix requires a namespace.", "NamespaceError");
    }
    if (prefix === 'xml' && ns !== 'http://www.w3.org/XML/1998/namespace') {
      throw new DOMException("The 'xml' prefix is bound to the XML namespace.", "NamespaceError");
    }
    if ((qname === 'xmlns' || prefix === 'xmlns') && ns !== 'http://www.w3.org/2000/xmlns/') {
      throw new DOMException("The 'xmlns' prefix is bound to the xmlns namespace.", "NamespaceError");
    }
    if (ns === 'http://www.w3.org/2000/xmlns/' && qname !== 'xmlns' && prefix !== 'xmlns') {
      throw new DOMException("The xmlns namespace requires the 'xmlns' prefix.", "NamespaceError");
    }
  }

  var XHTML_NS = "http://www.w3.org/1999/xhtml";
  var SVG_NS = "http://www.w3.org/2000/svg";
  var XLINK_NS = "http://www.w3.org/1999/xlink";

  function asciiLower(s) {
    return String(s).replace(/[A-Z]/g, function(c) { return String.fromCharCode(c.charCodeAt(0) + 32); });
  }
  function asciiUpper(s) {
    return String(s).replace(/[a-z]/g, function(c) { return String.fromCharCode(c.charCodeAt(0) - 32); });
  }
  var nativeDocumentSyntax = __documentSyntax, nativeDocumentContentType = __documentContentType;
  var nativeCreateDocument = __createDocument;
  delete globalThis.__documentSyntax;
  delete globalThis.__documentContentType;
  delete globalThis.__createDocument;
  function readDocumentFormat(doc, response) {
    privateSet(documentMetadata, doc, {
      isHtml: nativeDocumentSyntax(doc.__ref) === 'html',
      contentType: nativeDocumentContentType(doc.__ref),
      response: response
    });
    if (response) responseDocumentState.hasParsed = true;
  }
  function newDocument(syntax, contentType) {
    var doc = wrapNode(nativeCreateDocument(syntax, contentType));
    readDocumentFormat(doc);
    return doc;
  }
  function responseDocumentURL(doc) {
    var metadata = privateGet(documentMetadata, doc);
    return metadata && metadata.response && metadata.response.url;
  }
  function requireDocumentMetadata(doc) {
    var metadata = privateGet(documentMetadata, doc);
    if (!metadata) throw new formTypeError('Illegal invocation');
    return metadata;
  }
  var documentPlatforms = globalThis.__agentTimers.domDocumentPlatforms;
  if (!documentPlatforms) documentPlatforms = globalThis.__agentTimers.domDocumentPlatforms = new WeakMap();
  var documentHostname;
  var nativeReadCookie = __cookieGet, nativeWriteCookie = __cookieSet, nativeReadReadyState = __readyState;
  var nativeBodyLoadState = globalThis.__bodyLoadState;
  var bodyLoadWindow = globalThis;
  var nativeBodyLoadLocalName = globalThis.__localName;
  var nativeReadContentAttribute = globalThis.__getAttributeNS;
  var scriptPrepare = globalThis.__scriptPrepare;
  var scriptsToPrepare = globalThis.__scriptsToPrepare;
  var scriptForcesAsync = globalThis.__scriptForcesAsync;
  delete globalThis.__scriptsToPrepare;
  delete globalThis.__scriptForcesAsync;
  var listenerNodes = globalThis.__evListenerNodes;
  delete globalThis.__evListenerNodes;
  delete globalThis.__bodyLoadState;
  if (globalThis.window === globalThis) {
    globalThis.__domBindDocumentPlatform = function(platform, hostname) {
      documentHostname = hostname;
      platform.view = bodyLoadWindow;
      platform.registry = pageRegistry;
      platform.readFocus = function() { return projectedFocus(docRef); };
      platform.changeFocus = changeFocus;
      platform.focusDocument = function() { return docRef; };
      platform.focused = currentFocus;
      platform.toldFrame = function() { return toldFrame; };
      platform.setFocus = setFocusRef;
      platform.endEdit = finishEdit;
      platform.clearFocus = function() { if (formBindings) formBindings.blur(); setFocusRef(null); };
      platform.tellFocus = fireFocus;
      platform.tellWindow = function(type) { eventCore.fire(globalThis, 'Event', type, {__proto__:null}); };
      platform.layers = layers;
      platform.blurElement = blurElement;
      platform.readCookie = function() { return nativeReadCookie(); };
      platform.writeCookie = function(value) { nativeWriteCookie(value); };
      platform.readReadyState = function() { return nativeReadReadyState(); };
      platform.bodyLoadState = function(mode, ref) { return nativeBodyLoadState(docRef, mode, ref); };
      platform.drainHandlerChanges = drainHandlerChanges;
      platform.eraseWindowListeners = function() { eraseListeners(bodyLoadWindow); };
      privateSet(documentPlatforms, document, platform);
    };
  }
  function documentPlatformFor(doc) {
    requireDocumentMetadata(doc);
    return privateGet(documentPlatforms, doc);
  }
  var documentLocationAccessors = Object.getOwnPropertyDescriptor({
    get location() {
      var platform = documentPlatformFor(this);
      return platform ? platform.location : null;
    },
    set location(value) {
      var platform = documentPlatformFor(this);
      if (!platform) throw new formTypeError('Document has no location');
      platform.location.href = value;
    }
  }, 'location');
  var documentLocationDescriptor = Object.create(null);
  documentLocationDescriptor.get = documentLocationAccessors.get;
  documentLocationDescriptor.set = documentLocationAccessors.set;
  documentLocationDescriptor.enumerable = true;
  documentLocationDescriptor.configurable = false;
  function installDocumentLocation(doc) {
    gcDefineProperty(doc, 'location', documentLocationDescriptor);
  }
  var DocumentDate = Date, documentDateNow = Date.now;
  function documentLastModified(timestamp) {
    var date = new DocumentDate(timestamp);
    function pair(part) { return part < 10 ? '0' + part : '' + part; }
    var year = '' + date.getFullYear();
    while (year.length < 4) year = '0' + year;
    return pair(date.getMonth() + 1) + '/' + pair(date.getDate()) + '/' + year + ' ' +
           pair(date.getHours()) + ':' + pair(date.getMinutes()) + ':' + pair(date.getSeconds());
  }
  function isHtmlDocument(doc) {
    var metadata = privateGet(documentMetadata, doc);
    return !doc || !!(metadata && metadata.isHtml);
  }
  function elementQualifiedName(el) {
    var q = __qualifiedName(el.__ref);
    if (q === null || q === undefined) return q;
    if (__namespaceURI(el.__ref) !== XHTML_NS) return q;
    return isHtmlDocument(ownerDocumentOf(el)) ? asciiUpper(q) : q;
  }

  var svgElementProto, svgScriptProto;
  function wrapNode(ref) {
    if (ref === undefined || ref === null) return null;
    var known = wrappers.get(ref);
    if (known !== undefined) return known;
    if (domAgentDispatch) {
      var canonical = domAgentDispatch('wrap', ref);
      if (canonical !== undefined) return canonical;
    }
    return wrapNodeLocal(ref);
  }
  function wrapNodeLocal(ref) {
    if (ref === undefined || ref === null) return null;
    if (wrappers.has(ref)) return wrappers.get(ref);
    var facts = nativeNodeFacts(ref);
    var family = facts === undefined ? '' : facts.charAt(0);
    var nt = family === 'h' || family === 's' || family === 'o' ? 1 : +facts;
    var proto, local;
    var customDef = null;
    if (nt === 1) {
      var name = facts.slice(2);
      if (family === 'h') {
        local = name;
        var state = facts.charAt(1);
        if (state === 'c') {
          var registry = ceShared.registries.length && registryOfCode(nativeRegistry(ref), null) || pageRegistry;
          customDef = lookUpDefinition(registry, local, nativeIsValue(ref));
        }
        proto = (customDef && customDef.constructor.prototype) ||
                (local && elementSubclassProto[local]) ||
                unknownElementProto(state === 'f' ? null : local);
      } else if (family === 's') {
        proto = name === 'script' ? svgScriptProto : svgElementProto;
      } else {
        proto = Element.prototype;
      }
    } else {
      proto = nt === 9 ? Document.prototype
            : nt === 2 ? Attr.prototype
            : nt === 3 ? Text.prototype
            : nt === 4 ? CDATASection.prototype
            : nt === 8 ? Comment.prototype
            : nt === 7 ? ProcessingInstruction.prototype
            : nt === 10 ? DocumentType.prototype
            : nt === 11 ? (__shadowHost(ref) === null ? DocumentFragment.prototype
                                                      : ShadowRoot.prototype)
            : Node.prototype;
    }
    var node = Object.create(proto);
    node.__ref = ref;
    node.nodeType = nt;
    if (family === 'h' && nodeShapes[local]) node = new Proxy(node, nodeShapes[local]);
    applyDOMBrand(addDOMNode, domNodes, [node]);
    wrappers.set(ref, node);
    registerBaseReader(node, local);
    if (nt === 9) {
      registerDocumentCollections(node);
      installDocumentLocation(node);
    }
    if (customDef) privateSet(ceShared.definitions, node, customDef);
    return node;
  }

  var nodeShapes = Object.create(null), controlResets = Object.create(null);
  var elementSubclassProto = Object.create(null);
  var htmlUnknownElementPrototype;
  function unknownElementProto(local) {
    var HTMLEl = globalThis.HTMLElement;
    var base = HTMLEl ? HTMLEl.prototype : Element.prototype;
    var Unknown = globalThis.HTMLUnknownElement;
    if (!Unknown) return base;
    return local && isValidCustomElementName(local) ? base : Unknown.prototype;
  }
  var htmlInterfaceConstructors = {};
  var htmlInterfaceDefinitions = Object.create(null);
  var idlIsObject = globalThis.__webIdl.isObject;
  var reservedCustomElementNames = {
    __proto__: null,
    'annotation-xml': true,
    'color-profile': true,
    'font-face': true,
    'font-face-src': true,
    'font-face-uri': true,
    'font-face-format': true,
    'font-face-name': true,
    'missing-glyph': true
  };
  var ownerDocuments = globalThis.__agentTimers.domOwners;

  function Node() {}
  Node.ELEMENT_NODE = Node.prototype.ELEMENT_NODE = 1;
  Node.TEXT_NODE = Node.prototype.TEXT_NODE = 3;
  Node.CDATA_SECTION_NODE = Node.prototype.CDATA_SECTION_NODE = 4;
  Node.PROCESSING_INSTRUCTION_NODE = Node.prototype.PROCESSING_INSTRUCTION_NODE = 7;
  Node.COMMENT_NODE = Node.prototype.COMMENT_NODE = 8;
  Node.DOCUMENT_TYPE_NODE = Node.prototype.DOCUMENT_TYPE_NODE = 10;
  Node.DOCUMENT_FRAGMENT_NODE = Node.prototype.DOCUMENT_FRAGMENT_NODE = 11;
  Node.ATTRIBUTE_NODE = Node.prototype.ATTRIBUTE_NODE = 2;
  Node.DOCUMENT_NODE = Node.prototype.DOCUMENT_NODE = 9;
  var nodeRealmState = __nodeRealmState;
  function ensureLocalNode(node) {
    if (node && nodeRealmState(node.__ref) === 'foreign') {
      throw new DOMException("Cross-arena node adoption is unsupported.", "WrongDocumentError");
    }
  }
  function hostIncludingParent(node) {
    if (!node) return null;
    if (node.parentNode) return node.parentNode;
    if (node.nodeType !== 11) return null;
    return wrapNode(__shadowHost(node.__ref)) || wrapNode(__templateHost(node.__ref)) || null;
  }
  function ensureInsertionNodes(parent, nodes, ref, replaced, replaceAll) {
    for (var argumentIndex = 0; argumentIndex < nodes.length; argumentIndex++) {
      var argumentNode = nodes[argumentIndex];
      if (!argumentNode || argumentNode.__ref === undefined) {
        throw new TypeError("The insertion argument is not a Node.");
      }
    }
    ensureLocalNode(parent);
    var parentType = parent && parent.__ref !== undefined ? +__nodeType(parent.__ref) : 0;
    if (parentType !== 1 && parentType !== 9 && parentType !== 11) {
      throw new DOMException("This node cannot contain children.", "HierarchyRequestError");
    }
    for (var ancestorIndex = 0; ancestorIndex < nodes.length; ancestorIndex++) {
      var candidate = nodes[ancestorIndex];
      if (!candidate || candidate.__ref === undefined) throw new TypeError("The insertion argument is not a Node.");
      ensureLocalNode(candidate);
      var ancestor = parent;
      while (ancestor) {
        if (ancestor === candidate) throw new DOMException("The new child is an ancestor of the parent.", "HierarchyRequestError");
        ancestor = hostIncludingParent(ancestor);
      }
    }
    if (ref !== null && ref !== undefined && ref.parentNode !== parent) {
      throw new DOMException("The reference node is not a child of this node.", "NotFoundError");
    }
    var inserted = [];
    for (var i = 0; i < nodes.length; i++) {
      var node = nodes[i];
      if (!node || node.__ref === undefined) throw new TypeError("The insertion argument is not a Node.");
      ensureLocalNode(node);
      var type = +__nodeType(node.__ref);
      if (type !== 1 && type !== 3 && type !== 4 && type !== 7 && type !== 8 && type !== 10 && type !== 11) {
        throw new DOMException("This node cannot be inserted.", "HierarchyRequestError");
      }
      var ancestor = parent;
      while (ancestor) {
        if (ancestor === node) throw new DOMException("The new child is an ancestor of the parent.", "HierarchyRequestError");
        ancestor = hostIncludingParent(ancestor);
      }
      if ((type === 10 && parentType !== 9) || ((type === 3 || type === 4) && parentType === 9)) {
        throw new DOMException("This child type is invalid for the parent.", "HierarchyRequestError");
      }
      var additions = type === 11 ? rawChildNodes(node) : [node];
      for (var j = 0; j < additions.length; j++) {
        var existing = inserted.indexOf(additions[j]);
        if (existing >= 0) inserted.splice(existing, 1);
        inserted.push(additions[j]);
      }
    }
    if (parentType === 9) {
      var current = replaceAll ? [] : rawChildNodes(parent);
      var result = [], placed = false;
      for (var k = 0; k < current.length; k++) {
        if (current[k] === ref) {
          result = result.concat(inserted); placed = true;
        }
        if (current[k] !== replaced && inserted.indexOf(current[k]) < 0) result.push(current[k]);
      }
      if (!placed) result = result.concat(inserted);
      var elementSeen = false, doctypeSeen = false;
      for (var r = 0; r < result.length; r++) {
        var childType = +__nodeType(result[r].__ref);
        if (childType === 3 || childType === 4 ||
            (childType === 1 && elementSeen) ||
            (childType === 10 && (doctypeSeen || elementSeen))) {
          throw new DOMException("Invalid document child sequence.", "HierarchyRequestError");
        }
        if (childType === 1) elementSeen = true;
        if (childType === 10) doctypeSeen = true;
      }
    }
    if (domAgentDispatch) {
      for (var n = 0; n < nodes.length; n++) {
        (isShadowRoot(nodes[n]) ? rawChildNodes(nodes[n]) : [nodes[n]]).forEach(function(moved) {
          domAgentDispatch('prepareAdoption', parent.__ref, moved.__ref);
        });
      }
    }
  }
  function ensureInsertable(parent, node, ref, replaced, replaceAll) {
    ensureInsertionNodes(parent, [node], ref, replaced, replaceAll);
  }
  function nodeTreeRoot(node) {
    var n = node;
    while (n && n.parentNode) n = n.parentNode;
    return n;
  }
  function composedTreeRoot(node) {
    return node ? wrapNode(nativeComposedRoot(node.__ref)) || node : node;
  }
  function rootDocument(node) {
    var n = composedTreeRoot(node);
    return (n && n.nodeType === 9) ? n : null;
  }
  function ownerDocumentOf(node) {
    if (!node) return null;
    if (node.nodeType === 9) return null;
    if (node.nodeType === 2) {
      var owner = attrOwner(node);
      if (owner) return ownerDocumentOf(owner);
    }
    var root = rootDocument(node);
    if (root) return root;
    var own = ownerDocuments.get(node);
    if (own) return own;
    var top = composedTreeRoot(node);
    return (top && ownerDocuments.get(top)) || document;
  }
  function documentForInsertionTarget(parent) {
    return parent ? (parent.nodeType === 9 ? parent : ownerDocumentOf(parent)) : null;
  }
  function movedRoots(node) {
    if (!node) return [];
    if (node.nodeType === 11) {
      var kids = node.childNodes;
      var roots = [];
      for (var i = 0; i < kids.length; i++) roots.push(kids[i]);
      return roots;
    }
    return [node];
  }
  function shadowRootOfAny(node) {
    if (!node || node.nodeType !== 1) return null;
    return wrapNode(__shadowRoot(node.__ref)) || null;
  }
  function templateContentsOf(node) {
    if (!node || node.nodeType !== 1 || node.localName !== 'template') return null;
    var contents = wrapNode(__templateContent(node.__ref)) || null;
    if (contents) templateContentHolds.set(node, contents);
    return contents;
  }
  function snapshotTree(root, out) {
    out.push(root);
    if (root.nodeType === 1) {
      __materializedAttributes(root.__ref, function(ref) { out.push(wrapNode(ref)); });
    }
    var kids = root.childNodes;
    for (var i = 0; i < kids.length; i++) snapshotTree(kids[i], out);
    var shadow = shadowRootOfAny(root);
    if (shadow) snapshotTree(shadow, out);
    return out;
  }
  function rehomeTemplateOwners(root) {
    if (domAgentDispatch) return domAgentDispatch('templateOwners', root);
    return rehomeTemplateOwnersLocal(root);
  }
  function rehomeTemplateOwnersLocal(root, inheritedDocument) {
    if (!root) return;
    if (inheritedDocument) {
      ownerDocuments.set(root, inheritedDocument);
      if (root.nodeType === 1) {
        __materializedAttributes(root.__ref, function(ref) {
          ownerDocuments.set(wrapNode(ref), inheritedDocument);
        });
      }
    }
    var contents = templateContentsOf(root);
    if (contents) {
      var inertDocument = wrapNode(__templateOwnerDocument(contents.__ref));
      readDocumentFormat(inertDocument);
      rehomeTemplateOwnersLocal(contents, inertDocument);
    }
    var kids = root.childNodes;
    for (var i = 0; i < kids.length; i++) rehomeTemplateOwnersLocal(kids[i], inheritedDocument);
    var shadow = shadowRootOfAny(root);
    if (shadow) rehomeTemplateOwnersLocal(shadow, inheritedDocument);
  }
  function snapshotMovedNodes(node) {
    return snapshotTree(node, []);
  }
  function setOwnerDocumentSnapshot(nodes, doc) {
    if (domAgentDispatch) return domAgentDispatch('owners', nodes, doc);
    return setOwnerDocumentSnapshotLocal(nodes, doc);
  }
  function setOwnerDocumentSnapshotLocal(nodes, doc) {
    if (!doc) return;
    for (var i = 0; i < nodes.length; i++) {
      if (nodes[i] && nodes[i].nodeType !== 9) ownerDocuments.set(nodes[i], doc);
    }
  }
  function recordAdoptedRoots(move) {
    if (!move || move.oldDoc === move.newDoc || !move.oldDoc || !move.newDoc) return;
    var wasInert = inertMark(move.oldDoc);
    for (var i = 0; i < move.roots.length; i++) {
      nativeSettleAdopted(move.roots[i].__ref, wasInert);
      if (ceShared.active) __ceAdopted(move.roots[i].__ref, move.oldDoc.__ref, move.newDoc.__ref);
    }
  }
  function takeOutOfShadow(node) {
    if (node.nodeType !== 11 || !isShadowRoot(node)) return node;
    var fragment = ownerDocumentOf(node).createDocumentFragment();
    insertNodeInto(fragment, node);
    return fragment;
  }
  function prepareNodeMove(parent, node) {
    ensureLocalNode(parent);
    ensureLocalNode(node);
    var oldDoc = ownerDocumentOf(node);
    var newDoc = documentForInsertionTarget(parent);
    return {
      crossArena: domAgentDispatch ? domAgentDispatch('prepareAdoption', parent.__ref, node.__ref) : false,
      roots: movedRoots(node),
      snapshot: oldDoc !== newDoc ? snapshotMovedNodes(node) : null,
      oldDoc: oldDoc,
      newDoc: newDoc,
      oldParent: node.parentNode
    };
  }
  function adoptMovedRoots(move, node) {
    if (!move || move.oldDoc === move.newDoc) return;
    if (move.oldParent && node.nodeType !== 11 && node.parentNode === move.oldParent) {
      moRemoveChild(move.oldParent.__ref, node.__ref);
    }
    recordAdoptedRoots(move);
  }
  function finalizeNodeMove(move) {
    if (!move) return;
    if (move.oldDoc && move.newDoc && move.oldDoc !== move.newDoc) {
      setOwnerDocumentSnapshot(move.snapshot, move.newDoc);
      for (var i = 0; i < move.roots.length; i++) rehomeTemplateOwners(move.roots[i]);
    }
  }
  function adoptIntoInsertionArena(parent, node) {
    if (domAgentDispatch && domAgentDispatch('prepareAdoption', parent.__ref, node.__ref)) {
      if (node.parentNode) moRemoveChild(node.parentNode.__ref, node.__ref);
      moFlush();
      domAgentDispatch('adopt', parent.__ref, node.__ref);
    }
  }
  function insertNodeInto(parent, node, ref) {
    adoptIntoInsertionArena(parent, node);
    if (node.nodeType !== 11) {
      if (ref === undefined) moAppendChild(parent.__ref, node.__ref);
      else moInsertBefore(parent.__ref, node.__ref, ref);
      return;
    }
    var kids = rawChildNodes(node);
    if (!kids.length) return;
    moBeginGroup(parent);
    try {
      for (var i = 0; i < kids.length; i++) moRemoveChild(node.__ref, kids[i].__ref);
      for (var j = 0; j < kids.length; j++) {
        if (ref === undefined) moAppendChild(parent.__ref, kids[j].__ref);
        else moInsertBefore(parent.__ref, kids[j].__ref, ref);
      }
    } finally {
      moEndGroup();
    }
  }
  function plainInsert(parent, node, reference) {
    if (moGroupDepth || layers.isLive || !node) return false;
    var parentRef = parent.__ref, ref = node.__ref, mode = '', before;
    if (parentRef === undefined || ref === undefined || node.__ref !== ref) return false;
    if (reference !== null && reference !== undefined) {
      before = reference.__ref;
      if (before === undefined) return false;
      mode = 'b';
    }
    var owner = ownerDocuments.get(parent);
    if (owner !== document) {
      if (owner !== undefined) return false;
      mode += 'p';
    }
    owner = ownerDocuments.get(node);
    if (owner !== document) {
      if (owner !== undefined) return false;
      mode += 'n';
    }
    if (rangeShared.live && node.parentNode) return false;
    var steps = nativePlainInsert(parentRef, ref, before, mode);
    if (steps === null) return false;
    if (rangeShared.live) rangeDidInsert(node);
    if (steps !== undefined && steps !== 's') moAfterMutation(parentRef);
    else if (hostFocusedRef) currentFocus();
    if (steps !== undefined && steps !== 'm') prepareScriptsAfterInsertion(parent, [node]);
    return true;
  }
  function plainRemove(parent, child) {
    if (moGroupDepth || layers.isLive || !child || rangeShared.live || responseDocumentState.hasParsed) return false;
    var parentRef = parent.__ref, ref = child.__ref;
    if (parentRef === undefined || ref === undefined) return false;
    var steps = nativePlainRemove(parentRef, ref);
    if (steps === null) return false;
    if (steps !== undefined) moAfterMutation(parentRef);
    else if (hostFocusedRef) currentFocus();
    return true;
  }
  function plainContent(element, put, source) {
    if (moGroupDepth || layers.isLive || rangeShared.live || responseDocumentState.hasParsed) return false;
    var ref = element.__ref;
    if (ref === undefined) return false;
    var owner = ownerDocuments.get(element);
    if (owner !== document && owner !== undefined) return false;
    var steps = put(ref, source, (owner ? '' : 'p') + (documentPlatformFor(document) ? 's' : ''));
    if (steps === null) return false;
    if (steps === undefined) {
      if (hostFocusedRef) currentFocus();
      return true;
    }
    if (steps[0] === 'm') moAfterMutation(ref);
    if (steps[1] === 'f') syncFrameSubtree(element);
    if (steps[2] === 'h') drainHandlerChanges();
    return true;
  }
  Node.prototype.appendChild = function(child) {
    ensureInsertable(this, child);
    var moved = takeOutOfShadow(child), move = prepareNodeMove(this, moved);
    adoptMovedRoots(move, moved);
    insertNodeInto(this, moved, undefined);
    finalizeNodeMove(move);
    prepareScriptsAfterInsertion(this, move.roots);
    return child;
  };
  Object.defineProperty(Node.prototype, 'textContent', {
    configurable: true,
    get: function() { return __getTextContent(this.__ref); },
    set: function(v) {
      v = v === null || v === undefined ? '' : `${v}`;
      if (plainContent(this, nativePlainText, v)) return;
      moSetTextContent(this.__ref, v);
      if (this.localName === 'script') prepareScriptsAfterInsertion(this, null);
    }
  });
  Object.defineProperty(Node.prototype, 'parentNode', {
    configurable: true,
    get: function() { return wrapNode(__parentNode(this.__ref)); }
  });
  Object.defineProperty(Node.prototype, 'parentElement', {
    configurable: true,
    get: function() { var p = this.parentNode; return (p && p.nodeType === 1) ? p : null; }
  });
  Object.defineProperty(Node.prototype, 'firstChild', {
    configurable: true, get: function() { return wrapNode(__firstChild(this.__ref)); }
  });
  Object.defineProperty(Node.prototype, 'lastChild', {
    configurable: true, get: function() { return wrapNode(__lastChild(this.__ref)); }
  });
  Object.defineProperty(Node.prototype, 'nextSibling', {
    configurable: true, get: function() { return wrapNode(__nextSibling(this.__ref)); }
  });
  Object.defineProperty(Node.prototype, 'previousSibling', {
    configurable: true, get: function() { return wrapNode(__prevSibling(this.__ref)); }
  });
  Object.defineProperty(Node.prototype, 'childNodes', {
    configurable: true,
    get: function() { return liveChildNodeList(this); }
  });
  Object.defineProperty(Node.prototype, 'nodeName', {
    configurable: true,
    get: function() {
      return this.nodeType === 1 ? elementQualifiedName(this) : __nodeName(this.__ref);
    }
  });
  Object.defineProperty(Node.prototype, 'nodeValue', {
    configurable: true, get: function() { return __nodeValue(this.__ref); }
  });
  Node.prototype.hasChildNodes = function() { return +__childNodesCount(this.__ref) > 0; };
  Node.prototype.contains = function(other) {
    var n = other;
    while (n) { if (n === this) return true; n = n.parentNode; }
    return false;
  };

  Object.defineProperty(Node.prototype, 'ownerDocument', {
    configurable: true, get: function() { return ownerDocumentOf(this); }
  });
  Object.defineProperty(Node.prototype, 'isConnected', {
    configurable: true,
    get: function() { return composedTreeRoot(this).nodeType === 9; }
  });
  function nodeDocumentForBase(node, reader) {
    if (privateHas(documentMetadata, node)) return node;
    return reader(node.__ref, 'nonPrimaryTree') === 'true' ? ownerDocumentOf(node) : null;
  }
  function readNodeBase(node, selector) {
    var reader = privateGet(nodeBaseReaders, node);
    if (!reader) throw new TypeError('Illegal Node receiver');
    if (node.nodeType === 2) return readNodeBase(ownerDocumentOf(node), selector);
    if (!responseDocumentState.hasParsed && selector !== 'urlResolution') return reader(node.__ref, selector);
    var doc = nodeDocumentForBase(node, reader);
    if (!doc) return reader(node.__ref, selector);
    var fallback = responseDocumentURL(doc) ?? (selector === 'urlResolution' ? 'about:blank' : '');
    return privateGet(nodeBaseReaders, doc)(doc.__ref, selector, fallback);
  }
  Object.defineProperty(Node.prototype, 'baseURI', {
    configurable: true, get: function() { return readNodeBase(this); }
  });
  Node.prototype.isSameNode = function(other) { return other === this; };
  Node.prototype.getRootNode = function(options) {
    return (options && options.composed) ? composedTreeRoot(this) : nodeTreeRoot(this);
  };
  var DP = {
    DOCUMENT_POSITION_DISCONNECTED: 1, DOCUMENT_POSITION_PRECEDING: 2,
    DOCUMENT_POSITION_FOLLOWING: 4, DOCUMENT_POSITION_CONTAINS: 8,
    DOCUMENT_POSITION_CONTAINED_BY: 16, DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC: 32
  };
  for (var dk in DP) { Node[dk] = Node.prototype[dk] = DP[dk]; }
  Node.prototype.compareDocumentPosition = function(other) {
    if (other === this) return 0;
    var leftAttr = this.nodeType === 2 ? this : null;
    var rightAttr = other.nodeType === 2 ? other : null;
    var left = leftAttr ? attrOwner(leftAttr) : this;
    var right = rightAttr ? attrOwner(rightAttr) : other;
    if (left && left === right && leftAttr && rightAttr) {
      var attributes = attributeRecords(left);
      var leftRef = attrReference(leftAttr), rightRef = attrReference(rightAttr);
      var leftNs = formNamespace(leftRef), leftLocal = __localName(leftRef);
      var rightNs = formNamespace(rightRef), rightLocal = __localName(rightRef);
      for (var i = 0; i < attributes.length; i++) {
        var entry = attributes[i];
        if (entry.ns === rightNs && entry.local === rightLocal) {
          return DP.DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC | DP.DOCUMENT_POSITION_PRECEDING;
        }
        if (entry.ns === leftNs && entry.local === leftLocal) {
          return DP.DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC | DP.DOCUMENT_POSITION_FOLLOWING;
        }
      }
    }
    function chain(n) { var c = []; while (n) { c.unshift(n); n = n.parentNode; } return c; }
    var a = chain(left), b = chain(right);
    if (!left || !right || a[0] !== b[0]) {
      var leftId = __nodeRawId(this.__ref), rightId = __nodeRawId(other.__ref);
      var before = leftId.length < rightId.length ||
                   (leftId.length === rightId.length && leftId < rightId);
      return DP.DOCUMENT_POSITION_DISCONNECTED | DP.DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC |
             (before ? DP.DOCUMENT_POSITION_FOLLOWING : DP.DOCUMENT_POSITION_PRECEDING);
    }
    if (left === right && leftAttr) return DP.DOCUMENT_POSITION_CONTAINS | DP.DOCUMENT_POSITION_PRECEDING;
    if (left === right && rightAttr) return DP.DOCUMENT_POSITION_CONTAINED_BY | DP.DOCUMENT_POSITION_FOLLOWING;
    if (left.contains(right)) return DP.DOCUMENT_POSITION_FOLLOWING | (leftAttr ? 0 : DP.DOCUMENT_POSITION_CONTAINED_BY);
    if (right.contains(left)) return DP.DOCUMENT_POSITION_PRECEDING | (rightAttr ? 0 : DP.DOCUMENT_POSITION_CONTAINS);
    var i = 0; while (i < a.length && i < b.length && a[i] === b[i]) i++;
    var parent = a[i - 1];
    var kids = parent.childNodes;
    var ai = -1, bi = -1;
    for (var k = 0; k < kids.length; k++) { if (kids[k] === a[i]) ai = k; if (kids[k] === b[i]) bi = k; }
    return ai < bi ? DP.DOCUMENT_POSITION_FOLLOWING : DP.DOCUMENT_POSITION_PRECEDING;
  };
  Node.prototype.isEqualNode = function(other) {
    if (!other) return false;
    if (this.nodeType !== other.nodeType) return false;
    switch (this.nodeType) {
      case 1:
        if (this.localName !== other.localName || this.namespaceURI !== other.namespaceURI ||
            this.prefix !== other.prefix) return false;
        var aAttrs = attributeRecords(this), bAttrs = attributeRecords(other);
        if (aAttrs.length !== bAttrs.length) return false;
        for (var j = 0; j < aAttrs.length; j++) {
          var record = aAttrs[j];
          if (__getAttributeNS(this.__ref, record.ns || '', record.local) !==
              __getAttributeNS(other.__ref, record.ns || '', record.local)) return false;
        }
        break;
      case 2:
        var aRef = attrReference(this), bRef = attrReference(other);
        return formNamespace(aRef) === formNamespace(bRef) &&
               __localName(aRef) === __localName(bRef) && __nodeValue(aRef) === __nodeValue(bRef);
      case 3: case 8:
        if (this.data !== other.data) return false;
        break;
    }
    var ac = this.childNodes, bc = other.childNodes;
    if (ac.length !== bc.length) return false;
    for (var c = 0; c < ac.length; c++) { if (!ac[c].isEqualNode(bc[c])) return false; }
    return true;
  };
  Node.prototype.normalize = function() {
    var node = this.firstChild;
    while (node) {
      var after = node.nextSibling;
      if (node.nodeType !== 3) { node.normalize(); node = after; continue; }
      if (node.data.length === 0) { this.removeChild(node); node = after; continue; }
      var siblings = [], data = [], length = node.data.length;
      while (after && after.nodeType === 3) {
        siblings.push(after);
        data.push(after.data);
        after = after.nextSibling;
      }
      cdReplaceData(node, length, 0, data.join(''));
      var index = siblings.length ? nodeIndex(node) + 1 : 0;
      for (var i = 0; i < siblings.length; i++) {
        if (!rangeShared.live) continue;
        if (domAgentDispatch) domAgentDispatch('rangeMerge', siblings[i], node, length, index + i);
        else rangeMergeLocal(siblings[i], node, length, index + i);
        length += data[i].length;
      }
      for (var j = 0; j < siblings.length; j++) this.removeChild(siblings[j]);
      node = after;
    }
  };
  function cloneNodeInto(node, copyDocument, deep, how) {
    var copy;
    if (how === undefined) how = copyRule(node, copyDocument);
    switch (node.nodeType) {
      case 1:
        copy = copyElement(node, copyDocument, how);
        if (how.length > 2 && nativeRegistry(node.__ref) === 'k') how = how.slice(0, 2);
        var recs = node.__ref !== undefined ? attributeRecords(node) : [];
        for (var i = 0; i < recs.length; i++) {
          var record = recs[i];
          var value = __getAttributeNS(node.__ref, record.ns || '', record.local);
          if (record.ns === null) moSetAttribute(copy.__ref, record.local, value, true);
          else moSetAttributeNS(copy.__ref, record.ns, record.qname, value);
        }
        if (node.localName === 'script' && node.__ref !== undefined &&
            copy.__ref !== undefined && typeof __copyScriptStarted === 'function') {
          __copyScriptStarted(node.__ref, copy.__ref);
        }
        break;
      case 2:
        var attrRef = attrReference(node);
        copy = createAttr(copyDocument, formNamespace(attrRef), __prefix(attrRef), __localName(attrRef), __nodeValue(attrRef));
        break;
      case 3: copy = copyDocument.createTextNode(node.data); break;
      case 4: copy = wrapNode(__createCDATASection(node.data)); break;
      case 7:
        copy = copyDocument.createProcessingInstruction(node.target, node.data);
        break;
      case 8: copy = copyDocument.createComment(node.data); break;
      case 10:
        copy = wrapNode(__createDoctype(node.name, node.publicId, node.systemId));
        break;
      case 11: copy = copyDocument.createDocumentFragment(); break;
      case 9:
        var format = requireDocumentMetadata(node);
        copy = newDocument(format.isHtml ? 'html' : 'xml', format.contentType);
        privateSet(documentMetadata, copy, format);
        __copyDocumentEncoding(node.__ref, copy.__ref);
        copyDocument = copy;
        setRegistry(copy, copy, registryOfCode(nativeRegistry(node.__ref), copy));
        how = how.charAt(0) + '1';
        break;
      default: copy = copyDocument.createTextNode('');
    }
    if (copy && copy.nodeType !== 9) ownerDocuments.set(copy, copyDocument);
    if (node.nodeType === 1 && globalThis.__cloneShadowRootInto) {
      globalThis.__cloneShadowRootInto(node, copy, copyDocument, how);
    }
    if (node.nodeType === 1 && node.localName === 'template' && node.content && copy.content) {
      var tk = node.content.childNodes, inside = ownerDocumentOf(copy.content);
      for (var t = 0; t < tk.length; t++) {
        appendQuietly(copy.content, cloneNodeInto(tk[t], inside, true, '11'));
      }
    }
    if (deep) {
      var kids = node.childNodes;
      for (var k = 0; k < kids.length; k++) appendQuietly(copy, cloneNodeInto(kids[k], copyDocument, true, how));
    }
    if (node.nodeType === 1 && node.namespaceURI === XHTML_NS &&
        (node.localName === 'input' || node.localName === 'textarea')) {
      __copyFormControlState(node.__ref, copy.__ref);
    }
    return copy;
  }
  globalThis.__cloneNodeInto = cloneNodeInto;
  Node.prototype.cloneNode = function(deep) {
    if (isShadowRoot(this)) throw new DOMException('A shadow root cannot be cloned.', 'NotSupportedError');
    return cloneNodeInto(this, this.nodeType === 9 ? document : ownerDocumentOf(this), !!deep);
  };
  Node.prototype.removeChild = function(child) {
    if (!child || child.parentNode !== this) {
      throw new DOMException("The node to be removed is not a child of this node.", "NotFoundError");
    }
    moRemoveChild(this.__ref, child.__ref);
    return child;
  };
  Node.prototype.insertBefore = function(node, ref) {
    ensureInsertable(this, node, ref);
    if (ref !== null && ref !== undefined && ref.parentNode !== this) {
      throw new DOMException("The reference node is not a child of this node.", "NotFoundError");
    }
    var moved = takeOutOfShadow(node), move = prepareNodeMove(this, moved);
    adoptMovedRoots(move, moved);
    insertNodeInto(this, moved, ref ? ref.__ref : undefined);
    finalizeNodeMove(move);
    prepareScriptsAfterInsertion(this, move.roots);
    return node;
  };
  var insertBefore = Node.prototype.insertBefore;
  function insertAt(position, node) { return applyDOMBrand(insertBefore, position.parent, [node, position.before]); }
  function treeTopOf(node) {
    var t = node;
    while (t.parentNode) t = t.parentNode;
    return t;
  }
  Node.prototype.moveBefore = function(node, ref) {
    if (node && nodeRealmState(node.__ref) === 'foreign') {
      throw new DOMException("moveBefore does not adopt across documents.", "HierarchyRequestError");
    }
    if (this.nodeType !== 1 && this.nodeType !== 9 && this.nodeType !== 11) {
      throw new DOMException("This node cannot contain children.", "HierarchyRequestError");
    }
    ensureInsertable(this, node);
    if (node.nodeType !== 1 && node.nodeType !== 3 && node.nodeType !== 8) {
      throw new DOMException("Only element and character data nodes can be moved.", "HierarchyRequestError");
    }
    if (node.nodeType === 3 && this.nodeType === 9) {
      throw new DOMException("Documents cannot contain text nodes.", "HierarchyRequestError");
    }
    if (ref !== null && ref !== undefined && ref.parentNode !== this) {
      throw new DOMException("The reference node is not a child of this node.", "NotFoundError");
    }
    var thisTop = treeTopOf(this);
    if (thisTop !== treeTopOf(node)) {
      throw new DOMException("moveBefore does not adopt: both nodes must share a root.", "HierarchyRequestError");
    }
    moMoveBefore(this.__ref, node.__ref, ref ? ref.__ref : undefined);
    return node;
  };
  Node.prototype.replaceChild = function(newChild, oldChild) {
    if (!newChild || !newChild.__ref) {
      throw new TypeError("replaceChild: the replacement is not a Node.");
    }
    if (!oldChild || oldChild.parentNode !== this) {
      throw new DOMException("The node to be replaced is not a child of this node.", "NotFoundError");
    }
    ensureInsertable(this, newChild, oldChild, oldChild);
    var reference = oldChild.nextSibling;
    if (reference === newChild) reference = newChild.nextSibling;
    newChild = takeOutOfShadow(newChild);
    var move = prepareNodeMove(this, newChild);
    if (newChild.parentNode) newChild.parentNode.removeChild(newChild);
    recordAdoptedRoots(move);
    adoptIntoInsertionArena(this, newChild);
    moBeginGroup(this);
    try {
      if (oldChild.parentNode === this) moRemoveChild(this.__ref, oldChild.__ref);
      insertNodeInto(this, newChild, reference ? reference.__ref : undefined);
    } finally {
      moEndGroup();
    }
    finalizeNodeMove(move);
    prepareScriptsAfterInsertion(this, move.roots);
    return oldChild;
  };

  Node.prototype.addEventListener = function(type, cb, opts) {
    eventCore.add(this, this.__ref, type, cb, opts);
  };
  Node.prototype.removeEventListener = function(type, cb, opts) {
    eventCore.remove(this, this.__ref, type, cb, opts);
  };
  var documentWindows = globalThis.__agentTimers.eventDocumentWindows;
  if (!documentWindows) documentWindows = globalThis.__agentTimers.eventDocumentWindows = new WeakMap();
  function windowKeyOf(node) {
    var doc = node.nodeType === 9 ? node : node.ownerDocument;
    var key = doc ? applyDOMBrand(gcWeakMapGet, documentWindows, [doc]) : undefined;
    return key === undefined ? '' : key;
  }
  function dispatchNodeEvent(event, source) {
    var record = eventCore.find(event), related = null;
    if (!record.isReady || record.isDispatched) {
      throw new DOMException("The event is not initialized or is being dispatched.", "InvalidStateError");
    }
    if (record.relatedTarget) related = privateGet(formRefs, record.relatedTarget) || null;
    var activation = record.type === 'click' && record.MouseEvent === true;
    return eventCore.dispatch(this, this.__ref, event, windowKeyOf(this), activation, null, source, related);
  }
  gcDefineProperty(globalThis, 'event', {
    __proto__: null, configurable: true, enumerable: true, get: eventCore.currentEvent,
    set: function(value) {
      gcDefineProperty(this, 'event', {
        __proto__: null, configurable: true, enumerable: true, writable: true, value: value
      });
    }
  });
  eventCore.setNodeOps({
    resolve: function(raw) { return nodeByRawId(userAgentString(raw)); },
    refOf: function(object) { return privateGet(formRefs, object) || null; },
    complete: function(op, node, event, origin) {
      var state = eventCore.find(event);
      formBindings.complete(op, node, event, state.isTrusted, origin || state.target);
    },
    holdsPage: function(node) {
      var ref = privateGet(formRefs, node);
      if (!ref) return false;
      if (+formNodeType(ref) === 9) return true;
      var doc = ownerDocumentOf(node);
      return !!doc && (node === wrapNode(focusRoot(doc.__ref)) || node === wrapNode(focusBody(doc.__ref)));
    }
  });
  Node.prototype.dispatchEvent = function(event) {
    if (arguments.length < 1) throw new TypeError('dispatchEvent needs 1 argument');
    eventCore.given(event);
    return applyDOMBrand(dispatchNodeEvent, this, [event, 'script']);
  };

  function CharacterData() {}
  CharacterData.prototype = Object.create(Node.prototype);
  Object.defineProperty(CharacterData.prototype, 'data', {
    configurable: true,
    get: function() { var v = __getTextContent(this.__ref); return v === null ? '' : v; },
    set: function(v) { cdReplaceData(this, 0, this.data.length, v === null ? '' : String(v)); }
  });
  Object.defineProperty(CharacterData.prototype, 'length', {
    configurable: true, get: function() { return this.data.length; }
  });
  CharacterData.prototype.substringData = function(offset, count) {
    var d = this.data; offset = offset >>> 0;
    if (offset > d.length) throw new DOMException("offset out of range", "IndexSizeError");
    return d.slice(offset, offset + (count >>> 0));
  };
  CharacterData.prototype.appendData = function(s) {
    cdReplaceData(this, this.data.length, 0, String(s));
  };
  CharacterData.prototype.insertData = function(offset, s) {
    cdReplaceData(this, offset, 0, String(s));
  };
  CharacterData.prototype.deleteData = function(offset, count) {
    cdReplaceData(this, offset, count, '');
  };
  CharacterData.prototype.replaceData = function(offset, count, s) {
    cdReplaceData(this, offset, count, String(s));
  };
  globalThis.CharacterData = CharacterData;

  function Text(data) {
    if (!(this instanceof Text)) return new Text(data);
    return wrapNode(__createTextNode(data === undefined ? '' : String(data)));
  }
  Text.prototype = Object.create(CharacterData.prototype);
  Text.prototype.splitText = function(offset) {
    var d = this.data; offset = offset >>> 0;
    if (offset > d.length) throw new DOMException("offset out of range", "IndexSizeError");
    var newNode = this.ownerDocument.createTextNode(d.slice(offset));
    var parent = this.parentNode;
    if (parent) parent.insertBefore(newNode, this.nextSibling);
    rangeDidSplit(this, newNode, offset);
    cdReplaceData(this, offset, d.length - offset, '');
    return newNode;
  };
  Object.defineProperty(Text.prototype, 'wholeText', {
    configurable: true,
    get: function() {
      var start = this;
      while (start.previousSibling && start.previousSibling.nodeType === 3) start = start.previousSibling;
      var out = ''; var n = start;
      while (n && n.nodeType === 3) { out += n.data; n = n.nextSibling; }
      return out;
    }
  });
  globalThis.Text = Text;

  function Comment(data) {
    if (!(this instanceof Comment)) return new Comment(data);
    return wrapNode(__createComment(data === undefined ? '' : String(data)));
  }
  Comment.prototype = Object.create(CharacterData.prototype);
  globalThis.Comment = Comment;

  function CDATASection() { throw new TypeError('Illegal constructor'); }
  CDATASection.prototype = Object.create(Text.prototype);
  Object.defineProperty(CDATASection.prototype, 'constructor', {
    configurable: true, writable: true, value: CDATASection
  });
  globalThis.CDATASection = CDATASection;

  function DocumentType() { throw new TypeError('Illegal constructor'); }
  DocumentType.prototype = Object.create(Node.prototype);
  Object.defineProperty(DocumentType.prototype, 'constructor', {
    configurable: true, writable: true, value: DocumentType
  });
  Object.defineProperty(DocumentType.prototype, 'name', {
    configurable: true, get: function() { return __doctypeField(this.__ref, 'name') || ''; }
  });
  Object.defineProperty(DocumentType.prototype, 'publicId', {
    configurable: true, get: function() { return __doctypeField(this.__ref, 'publicId') || ''; }
  });
  Object.defineProperty(DocumentType.prototype, 'systemId', {
    configurable: true, get: function() { return __doctypeField(this.__ref, 'systemId') || ''; }
  });
  Object.defineProperty(DocumentType.prototype, 'textContent', {
    configurable: true, get: function() { return null; }, set: function() {}
  });
  globalThis.DocumentType = DocumentType;

  function ProcessingInstruction() { throw new TypeError('Illegal constructor'); }
  ProcessingInstruction.prototype = Object.create(CharacterData.prototype);
  Object.defineProperty(ProcessingInstruction.prototype, 'constructor', {
    configurable: true, writable: true, value: ProcessingInstruction
  });
  Object.defineProperty(ProcessingInstruction.prototype, 'target', {
    configurable: true, get: function() { return __nodeName(this.__ref); }
  });
  globalThis.ProcessingInstruction = ProcessingInstruction;

  function DocumentFragment() {
    if (!(this instanceof DocumentFragment)) return new DocumentFragment();
    return wrapNode(__createFragment());
  }
  DocumentFragment.prototype = Object.create(Node.prototype);
  globalThis.DocumentFragment = DocumentFragment;

  function Element() {}
  Element.prototype = Object.create(Node.prototype);
  var canvas2dBridge = globalThis.__agentTimers.canvas2dBridge = { getContext: null, has: null, resized: null,
    imageAttributeChanged: null, fire: function(node, type, cancelable) {
      return fireAt(node, 'Event', type, { __proto__: null, cancelable: cancelable });
    } };
  function resizeCanvas(element, name) {
    if (name !== 'width' && name !== 'height') return;
    if (canvas2dBridge.resized) canvas2dBridge.resized(element);
    if (!element.__webglContext) return;
    var width = parseInt(element.getAttribute('width'), 10);
    var height = parseInt(element.getAttribute('height'), 10);
    if (!(width >= 0)) width = 300;
    if (!(height >= 0)) height = 150;
    element.__webglContext._resizeDrawingBuffer(width, height);
  }

  function attributeName(el, name) {
    if (/[A-Z]/.test(name) && el.namespaceURI === XHTML_NS && isHtmlDocument(ownerDocumentOf(el))) return asciiLower(name);
    return name;
  }
  Element.prototype.setAttribute = function(name, value) {
    name = String(name); validateAttributeName(name);
    name = attributeName(this, name);
    var oldValue = __getAttribute(this.__ref, name);
    var newValue = String(value);
    if (moSetAttribute(this.__ref, name, newValue) !== null) return;
    afterSetContentAttribute(this, name, oldValue, newValue);
  };
  function setContentAttribute(element, name, value) {
    validateAttributeName(name);
    name = attributeName(element, name);
    var oldValue = __getAttributeNS(element.__ref, '', name);
    moSetAttribute(element.__ref, name, value, true);
    afterSetContentAttribute(element, name, oldValue, value);
  }
  function afterSetContentAttribute(element, name, oldValue, newValue) {
    if (name === 'style') inlineStyleStates.delete(element);
    resizeCanvas(element, name);
    if (canvas2dBridge.imageAttributeChanged) canvas2dBridge.imageAttributeChanged(element, name);
    frameSourceChanged(element, name, oldValue, newValue);
    scriptSourceChanged(element, '', name);
  }
  function scriptSourceChanged(element, ns, name) {
    var isSource = name === 'src' && !ns ||
      name === 'href' && (!ns || ns === XLINK_NS) && element.namespaceURI === SVG_NS;
    if (isSource && element.localName === 'script') prepareScriptsAfterInsertion(element, null);
  }
  Element.prototype.getAttribute = function(name) { return __getAttribute(this.__ref, attributeName(this, String(name))); };
  Object.defineProperty(Element.prototype, 'innerHTML', {
    configurable: true,
    get: function() { return innerMarkup(this); },
    set: function(value) {
      value = value === null ? '' : `${value}`;
      if (isHtmlDocument(document) && plainContent(this, nativePlainMarkup, value)) {
        if (ceShared.active && !nativeIsConnected(this.__ref)) upgradeWithin(this);
        return;
      }
      moSetInnerHtml(this.__ref, value);
      if (ceShared.active && !nativeIsConnected(this.__ref)) upgradeWithin(this);
      __refreshFrameWindows();
      if (this.localName === 'script') prepareScriptsAfterInsertion(this, null);
    }
  });
  Object.defineProperty(Element.prototype, 'outerHTML', {
    configurable: true,
    get: function() {
      return isHtmlDocument(ownerDocumentOf(this))
        ? String(__getOuterHtml(this.__ref, markupView(this))) : serializeWellFormed([this]);
    },
    set: function(value) {
      if (!privateSetHas(domNodes, this) || +__nodeType(privateGet(formRefs, this)) !== 1) {
        throw new TypeError('Illegal Element receiver');
      }
      if (typeof value === 'symbol') throw new TypeError('Cannot convert a Symbol to a DOMString');
      var source = value === null ? '' : String(value);
      var parent = this.parentNode;
      if (!parent) return;
      if (parent.nodeType === 9) {
        throw new DOMException("outerHTML cannot replace the document element's parent.", "NoModificationAllowedError");
      }
      var fragment = parseMarkupFragment(parent, ownerDocumentOf(this), source, parent);
      upgradeWithin(fragment);
      parent.replaceChild(fragment, this);
    }
  });
  function parseMarkupFragment(context, doc, source, target, runnable) {
    var mode = 'xml';
    if (isHtmlDocument(doc)) mode = documentPlatformFor(doc) ? 'html-scripting' : 'html';
    var fragment = wrapNode(__parseOuterHtmlFragment(
      context.__ref, doc.__ref, source, mode, runnable ? 'runnable' : '', target.__ref));
    if (!fragment) throw new DOMException('The markup is not well-formed XML.', 'SyntaxError');
    setOwnerDocumentSnapshot(snapshotMovedNodes(fragment), doc);
    return fragment;
  }
  function markupContext(node, doc) {
    var usable = node && node.nodeType === 1 && !(isHtmlDocument(doc) &&
      node.localName === 'html' && node.namespaceURI === XHTML_NS);
    return usable ? node : doc.createElementNS(XHTML_NS, 'body');
  }
  function adjacentPosition(element, where) {
    switch (asciiLower(where)) {
      case 'beforebegin': return { parent: element.parentNode, before: element };
      case 'afterbegin': return { parent: element, before: element.firstChild };
      case 'beforeend': return { parent: element, before: null };
      case 'afterend': return { parent: element.parentNode, before: element.nextSibling };
    }
    throw new DOMException("The position '" + where + "' is not valid.", 'SyntaxError');
  }
  function domString(value) { return `${value}`; }
  Element.prototype.insertAdjacentElement = function(where, element) {
    where = domString(where);
    if (!privateSetHas(domNodes, element) || element.nodeType !== 1) {
      throw new TypeError('insertAdjacentElement requires an Element');
    }
    var position = adjacentPosition(this, where);
    return position.parent ? insertAt(position, element) : null;
  };
  Element.prototype.insertAdjacentText = function(where, data) {
    if (arguments.length < 2) throw new TypeError('insertAdjacentText requires two arguments');
    where = domString(where);
    var text = ownerDocumentOf(this).createTextNode(domString(data));
    var position = adjacentPosition(this, where);
    if (position.parent) insertAt(position, text);
  };
  Element.prototype.insertAdjacentHTML = function(where, markup) {
    if (arguments.length < 2) throw new TypeError('insertAdjacentHTML requires two arguments');
    where = domString(where);
    markup = domString(markup);
    var position = adjacentPosition(this, where);
    if (!position.parent || position.parent.nodeType === 9) {
      throw new DOMException('The element has no parent to insert into.', 'NoModificationAllowedError');
    }
    var doc = ownerDocumentOf(this);
    var fragment = parseMarkupFragment(markupContext(position.parent, doc), doc, markup, position.parent);
    upgradeWithin(fragment);
    insertAt(position, fragment);
  };
  var scrollPlaces = ['start', 'center', 'end', 'nearest'], scrollNodeIntoView = globalThis.__scrollIntoView;
  function scrollPlace(options, axis, usual) {
    var value = options[axis];
    if (value === undefined) return usual;
    value = domString(value);
    if (scrollPlaces.indexOf(value) < 0) throw new TypeError(value + ' is no place to scroll to');
    return value;
  }
  Element.prototype.scrollIntoView = function(options = undefined) {
    var given = options !== null && (typeof options === 'object' || typeof options === 'function') ? options : {};
    var block = options === undefined || options === null || given === options || options ? 'start' : 'end';
    var behavior = given.behavior;
    if (behavior !== undefined && ['auto', 'instant', 'smooth'].indexOf(domString(behavior)) < 0) {
      throw new TypeError(domString(behavior) + ' is no way to scroll');
    }
    scrollNodeIntoView(this.__ref, scrollPlace(given, 'block', block), scrollPlace(given, 'inline', 'nearest'));
  };
  function nsArg(ns) { return (ns === null || ns === undefined || ns === '') ? '' : String(ns); }
  Element.prototype.setAttributeNS = function(ns, qname, value) {
    ns = nsArg(ns) || null;
    qname = String(qname); validateNS(ns, qname, true);
    var local = qname.indexOf(':') !== -1 ? qname.split(':')[1] : qname;
    var oldValue = __getAttributeNS(this.__ref, nsArg(ns), local);
    var newValue = String(value);
    moSetAttributeNS(this.__ref, nsArg(ns), qname, newValue);
    if (qname === 'style') inlineStyleStates.delete(this);
    scriptSourceChanged(this, ns, local);
  };
  Element.prototype.getAttributeNS = function(ns, local) {
    return __getAttributeNS(this.__ref, nsArg(ns), String(local));
  };
  Element.prototype.hasAttributeNS = function(ns, local) {
    return __getAttributeNS(this.__ref, nsArg(ns), String(local)) !== null;
  };
  Element.prototype.removeAttributeNS = function(ns, local) {
    local = String(local);
    ns = nsArg(ns);
    if (__getAttributeNS(this.__ref, ns, local) === null) return;
    moRemoveAttributeNS(this.__ref, ns, local);
    if (!ns) {
      if (local === 'style') inlineStyleStates.delete(this);
      resizeCanvas(this, local);
      if (canvas2dBridge.imageAttributeChanged) canvas2dBridge.imageAttributeChanged(this, local);
    }
  };
  Element.prototype.hasAttribute = function(name) { return __getAttribute(this.__ref, attributeName(this, String(name))) !== null; };
  Element.prototype.hasAttributes = function() { return __hasAttributes(this.__ref) !== ''; };
  Element.prototype.getAttributeNames = function() {
    return attributeRecords(this).map(function(r) { return r.qname; });
  };
  Element.prototype.removeAttribute = function(name) {
    name = String(name);
    name = attributeName(this, name);
    var hadCanvasDimension = (name === 'width' || name === 'height') && __getAttribute(this.__ref, name) !== null;
    moRemoveAttribute(this.__ref, name);
    if (name === 'style') inlineStyleStates.delete(this);
    if (hadCanvasDimension) resizeCanvas(this, name);
    if (canvas2dBridge.imageAttributeChanged) canvas2dBridge.imageAttributeChanged(this, name);
  };
  Element.prototype.toggleAttribute = function(name, force) {
    name = String(name);
    validateAttributeName(name);
    var has = this.hasAttribute(name);
    if (force === undefined) force = !has;
    if (force) { if (!has) this.setAttribute(name, ''); return true; }
    if (has) this.removeAttribute(name);
    return false;
  };
  function selectorResult(value) {
    if (typeof value === 'string' && value.slice(0, 7) === 'syntax:') {
      throw new DOMException(value.slice(7), 'SyntaxError');
    }
    return value;
  }
  function matchesSelector(node, selector) {
    return selectorResult(__matches(node.__ref, selector, String(isHtmlDocument(ownerDocumentOf(node))))) === 'true';
  }
  Element.prototype.matches = function(sel) { return matchesSelector(this, String(sel)); };
  Object.defineProperty(Element.prototype, 'tagName', {
    configurable: true, get: function() { return elementQualifiedName(this); }
  });
  Object.defineProperty(Element.prototype, 'id', {
    configurable: true,
    get: function() { return this.getAttribute('id') || ''; },
    set: function(v) { setContentAttribute(this, 'id', String(v)); }
  });
  Object.defineProperty(Element.prototype, 'className', {
    configurable: true,
    get: function() { return this.getAttribute('class') || ''; },
    set: function(v) { setContentAttribute(this, 'class', String(v)); }
  });
  Object.defineProperty(Element.prototype, 'localName', {
    configurable: true, get: function() { return __localName(this.__ref); }
  });
  Object.defineProperty(Element.prototype, 'namespaceURI', {
    configurable: true, get: function() { return __namespaceURI(this.__ref); }
  });
  svgElementProto = Object.create(Element.prototype);
  svgScriptProto = Object.create(svgElementProto);
  Object.defineProperty(svgScriptProto, 'type', {
    configurable: true,
    get: function() { var v = this.getAttribute('type'); return v === null ? '' : v; },
    set: function(v) { setContentAttribute(this, 'type', String(v)); }
  });
  Object.defineProperty(Element.prototype, 'prefix', {
    configurable: true, get: function() { return __prefix(this.__ref); }
  });
  Object.defineProperty(Element.prototype, 'classList', {
    configurable: true, get: function() { return makeDOMTokenList(this, 'class'); }
  });

  function cssKebab(s) { return s.slice(0, 2) === '--' ? s : s.replace(/[A-Z]/g, function(m) { return '-' + m.toLowerCase(); }); }
  function cssName(s) { return s.slice(0, 2) === '--' ? s : cssCanonicalName(s.toLowerCase()); }
  function cssCanonicalName(name) {
    return cssTable().aliases[name] || name;
  }
  var cssKnown = null;
  function cssTable() {
    if (cssKnown !== null) return cssKnown;
    var table = { kinds: Object.create(null), aliases: Object.create(null), longhands: [],
      attributes: Object.create(null) };
    cssRows(__styleProperties(), 3, 'property').forEach(function(row) {
      table.kinds[row[0]] = row[1];
      if (row[1] === 'alias') table.aliases[row[0]] = row[2];
      if (row[1] === 'longhand') table.longhands.push(row[0]);
    });
    table.longhands.sort();
    return cssKnown = table;
  }
  function cssAttribute(key) {
    if (typeof key !== 'string') return null;
    var table = cssTable();
    if (key in table.attributes) return table.attributes[key];
    var name = key === 'cssFloat' ? 'float' : cssKebab(key);
    if (name.slice(0, 7) === 'webkit-') name = '-' + name;
    if (!(name in table.kinds)) return null;
    return table.attributes[key] = cssCanonicalName(name);
  }
  function cssParse(text) {
    return cssRows(__inlineStyleDeclarations(text || ''), 3, 'declaration').map(function(row) {
      if (row[2] !== '' && row[2] !== 'important') throw new TypeError('Malformed native CSS declaration record');
      return [cssCanonicalName(row[0]), row[1], row[2]];
    });
  }
  function cssDecodeField(field) {
    if (!/[\\\n\r\t]/.test(field)) return field;
    var out = '';
    for (var i = 0; i < field.length; i++) {
      var ch = field.charAt(i);
      if (ch === '\n' || ch === '\r' || ch === '\t') return null;
      if (ch !== '\\') { out += ch; continue; }
      if (++i >= field.length) return null;
      ch = field.charAt(i);
      if (ch === '\\') out += '\\';
      else if (ch === 'n') out += '\n';
      else if (ch === 'r') out += '\r';
      else if (ch === 't') out += '\t';
      else return null;
    }
    return out;
  }
  function cssRows(record, width, kind) {
    function malformed() { throw new TypeError('Malformed native CSS ' + kind + ' record'); }
    record = String(record);
    return record === '' ? [] : record.split('\n').map(function(line) {
      var row = line.split('\t').map(cssDecodeField);
      if (row.length !== width || !row[0] || row.indexOf(null) >= 0) malformed();
      return row;
    });
  }
  function styleBlock(rule, read, write) {
    var listed = null, names = [];
    function value(name) { return String(__styleBlockValue(read(), name)); }
    function change(name, text, priority) {
      var changed = String(__styleBlockChange(read(), name, text, priority));
      if (changed === '') return;
      var split = changed.indexOf('\n');
      write(changed.slice(split + 1), cssDecodeField(changed.slice(0, split)));
    }
    return {
      rule: rule,
      text: function() { return String(__styleBlockText(read())); },
      setText: function(text) {
        var record = String(__styleBlockParse(text));
        write(record, String(__styleBlockText(record)));
      },
      names: function() {
        var record = read();
        if (record !== listed) {
          names = cssRows(record, 4, 'style').map(function(row) { return row[0]; });
          listed = record;
        }
        return names;
      },
      value: value,
      priority: function(name) { return String(__styleBlockPriority(read(), name)); },
      set: function(name, text, priority) {
        if (text === '') change(name, '', '');
        else if (priority === '' || priority === 'important') change(name, text, priority);
      },
      remove: function(name) {
        var old = value(name);
        change(name, '', '');
        return old;
      }
    };
  }
  var inlineStyleStates = new WeakMap(), inlineStyles = new WeakMap();
  function inlineStyleRecord(el) {
    var text = __getAttributeNS(el.__ref, '', 'style'), state = inlineStyleStates.get(el);
    if (!state || state.text !== text) {
      state = { text: text, record: String(__styleBlockParse(text || '')) };
      inlineStyleStates.set(el, state);
    }
    return state.record;
  }
  function writeInlineStyle(el, record, text) {
    function write() { setContentAttribute(el, 'style', text); }
    if (ceShared.active) ceRunScoped(write, null, []); else write();
    inlineStyleStates.set(el, { text: text, record: record });
  }
  function inlineStyle(el) {
    var style = inlineStyles.get(el);
    if (!style) {
      style = makeStyle(styleBlock(null, function() { return inlineStyleRecord(el); },
        function(record, text) { writeInlineStyle(el, record, text); }));
      inlineStyles.set(el, style);
    }
    return style;
  }
  var styleTraps = {
    get: function(target, key, receiver) {
      if (isArrayIndex(key)) return declarationBlock(target).names()[key];
      var name = key in target ? null : cssAttribute(key);
      return name === null ? Reflect.get(target, key, receiver) : declarationBlock(target).value(name);
    },
    set: function(target, key, value, receiver) {
      if (isArrayIndex(key)) return false;
      var name = key in target ? null : cssAttribute(key);
      if (name === null) return Reflect.set(target, key, value, receiver);
      declarationBlock(target).set(name, cssomString(value), '');
      return true;
    },
    has: function(target, key) {
      if (isArrayIndex(key)) return +key < declarationBlock(target).names().length;
      var name = key in target ? null : cssAttribute(key);
      return name === null ? key in target : cssTable().kinds[name] !== 'missing';
    },
    ownKeys: function(target) {
      return Object.keys(declarationBlock(target).names()).concat(Reflect.ownKeys(target));
    },
    getOwnPropertyDescriptor: function(target, key) {
      if (!isArrayIndex(key)) return Reflect.getOwnPropertyDescriptor(target, key);
      var name = declarationBlock(target).names()[key];
      return name && { value: name, writable: false, enumerable: true, configurable: true };
    },
    defineProperty: function(target, key, descriptor) {
      return !isArrayIndex(key) && Reflect.defineProperty(target, key, descriptor);
    },
    deleteProperty: function(target, key) {
      if (isArrayIndex(key)) return +key >= declarationBlock(target).names().length;
      return Reflect.deleteProperty(target, key);
    },
    preventExtensions: function() { return false; }
  };
  function makeStyle(block) {
    var target = Object.create(CSSStyleProperties.prototype), style = new Proxy(target, styleTraps);
    declarationBlocks.set(target, block);
    declarationBlocks.set(style, block);
    return style;
  }
  Object.defineProperty(Element.prototype, 'style', {
    configurable: true,
    get: function() { return inlineStyle(this); },
    set: function(value) { inlineStyle(this).cssText = value; },
  });

  function makeComputedStyle(el, context) {
    var ref = el ? el.__ref : 0;
    function value(name) {
      var v = context
        ? __computedStyleValueInContext(context.__ref, ref, name)
        : __computedStyleValue(ref, name);
      return v === null ? '' : v;
    }
    function refuse() {
      throw new DOMException('A computed style cannot be changed.', 'NoModificationAllowedError');
    }
    return makeStyle({
      rule: null,
      text: function() { return ''; },
      setText: refuse,
      names: function() { return el && value('display') !== '' ? cssTable().longhands : []; },
      value: value,
      priority: function() { return ''; },
      set: refuse,
      remove: refuse
    });
  }
  function namesPseudoElement(el, text) {
    if (!/^(::|:(before|after|first-line|first-letter)$)/i.test(text) || /^::(-webkit-|slotted\(|part\()/i.test(text)) return false;
    try { el.matches(text); return true; } catch (error) { return false; }
  }
  globalThis.getComputedStyle = function(el, pseudo) {
    var asked = pseudo === undefined ? '' : cssomString(pseudo);
    return makeComputedStyle(asked.charAt(0) === ':' && !namesPseudoElement(el, asked) ? null : el);
  };
  if (globalThis.window) { globalThis.window.getComputedStyle = globalThis.getComputedStyle; }

  var cssApi = globalThis.CSS || {};
  cssApi.supports = function(property, value) {
    needArguments(arguments.length, 1, 'supports');
    return arguments.length < 2
      ? supportsCondition(domString(property))
      : String(__supportsDeclaration(domString(property), domString(value))) === 'true';
  };
  cssApi.escape = function(value) {
    needArguments(arguments.length, 1, 'escape');
    value = domString(value);
    return Array.from({ length: value.length }, function(_, at) {
      var unit = value.charCodeAt(at), letter = value[at];
      if (unit === 0) return '\uFFFD';
      if (unit < 32 || unit === 127 || /[0-9]/.test(letter) && (at === 0 || at === 1 && value[0] === '-')) {
        return '\\' + unit.toString(16) + ' ';
      }
      if (unit > 127 || /[A-Za-z0-9_]/.test(letter) || letter === '-' && value.length > 1) return letter;
      return '\\' + letter;
    }).join('');
  };
  function supportsCondition(text) { return String(__supportsCondition(text)) === 'true'; }
  globalThis.CSS = cssApi;
  if (globalThis.window) { globalThis.window.CSS = cssApi; }

  function mediaQueries(text) {
    return cssRows(__mediaQueries(text), 1, 'media query').map(function(row) { return row[0]; });
  }

  var declarationBlocks = new WeakMap();
  function declarationBlock(declarations) {
    var block = declarationBlocks.get(declarations);
    if (!block) throw new TypeError('Illegal invocation');
    return block;
  }
  function needArguments(given, needed, name) {
    if (given < needed) throw new TypeError(name + ' requires ' + needed + ' argument' + (needed > 1 ? 's' : ''));
  }
  function cssomString(value) { return value === null ? '' : domString(value); }
  function CSSStyleDeclaration() { throw new TypeError('Illegal constructor'); }
  Object.defineProperties(CSSStyleDeclaration.prototype, Object.getOwnPropertyDescriptors({
    get cssText() { return declarationBlock(this).text(); },
    set cssText(value) { declarationBlock(this).setText(domString(value)); },
    get length() { return declarationBlock(this).names().length; },
    get parentRule() { return declarationBlock(this).rule; },
    item(index) {
      var names = declarationBlock(this).names();
      needArguments(arguments.length, 1, 'item');
      index = index >>> 0;
      return index < names.length ? names[index] : '';
    },
    getPropertyValue(property) {
      var block = declarationBlock(this);
      needArguments(arguments.length, 1, 'getPropertyValue');
      return block.value(cssName(domString(property)));
    },
    getPropertyPriority(property) {
      var block = declarationBlock(this);
      needArguments(arguments.length, 1, 'getPropertyPriority');
      return block.priority(cssName(domString(property)));
    },
    setProperty(property, value, priority = '') {
      var block = declarationBlock(this);
      needArguments(arguments.length, 2, 'setProperty');
      block.set(cssName(domString(property)), cssomString(value), cssomString(priority).toLowerCase());
    },
    removeProperty(property) {
      var block = declarationBlock(this);
      needArguments(arguments.length, 1, 'removeProperty');
      return block.remove(cssName(domString(property)));
    },
  }));
  Object.defineProperty(CSSStyleDeclaration.prototype, Symbol.iterator, {
    configurable: true, writable: true, value: Array.prototype.values
  });
  function CSSStyleProperties() { throw new TypeError('Illegal constructor'); }
  CSSStyleProperties.prototype = Object.create(CSSStyleDeclaration.prototype, {
    constructor: { configurable: true, writable: true, value: CSSStyleProperties }
  });
  function makeDeclarationObject(prototype, block) {
    var declarations = makeIndexedNamedCollection(prototype, block.names,
      function(name) { return name; }, function() { return null; }, function() {});
    declarationBlocks.set(declarations, block);
    return declarations;
  }

  function CSSFontFaceDescriptors() { throw new TypeError('Illegal constructor'); }
  CSSFontFaceDescriptors.prototype = Object.create(CSSStyleDeclaration.prototype, {
    constructor: { configurable: true, writable: true, value: CSSFontFaceDescriptors }
  });
  ['src', 'font-family', 'font-style', 'font-weight', 'font-stretch', 'font-width', 'font-size', 'size-adjust',
   'unicode-range', 'font-feature-settings', 'font-variation-settings', 'font-named-instance', 'font-display',
   'font-language-override', 'ascent-override', 'descent-override', 'line-gap-override',
   'superscript-position-override', 'subscript-position-override', 'superscript-size-override',
   'subscript-size-override'].forEach(function(name) {
    [cssCamel(name), name].forEach(function(attribute) {
      Object.defineProperties(CSSFontFaceDescriptors.prototype, Object.getOwnPropertyDescriptors({
        get [attribute]() { return declarationBlock(this).value(name); },
        set [attribute](value) { declarationBlock(this).set(name, cssomString(value), ''); },
      }));
    });
  });
  function cssCamel(name) {
    return name.replace(/-([a-z])/g, function(match, letter) { return letter.toUpperCase(); });
  }
  function fontFaceBlock(rule, read, writeText) {
    function stored(name) { return name === 'font-width' ? 'font-stretch' : name; }
    function parsed(text) {
      return cssParse(text).map(function(row) { return [stored(row[0]), row[1], row[2]]; });
    }
    function rows() { return parsed(read()); }
    function write(rows) {
      writeText(rows.map(function(row) { return row[0] + ': ' + row[1]; }).join('; '));
    }
    function value(name) {
      var row = rows().find(function(row) { return row[0] === stored(name); });
      return row ? row[1] : '';
    }
    function remove(name) {
      var old = value(name);
      if (old !== '') write(rows().filter(function(row) { return row[0] !== stored(name); }));
      return old;
    }
    return {
      rule: rule,
      text: read,
      setText: writeText,
      names: function() { return rows().map(function(row) { return row[0]; }); },
      value: value,
      priority: function() { return ''; },
      set: function(name, text, priority) {
        if (priority !== '') return;
        if (text.trim() === '') { remove(name); return; }
        var added = parsed(name + ': ' + text);
        if (added.length === 1 && added[0][0] === stored(name) && added[0][2] === '') write(rows().concat(added));
      },
      remove: remove
    };
  }
  [CSSStyleDeclaration, CSSStyleProperties, CSSFontFaceDescriptors].forEach(function(shape) {
    setClassString(shape.prototype, shape.name);
    globalThis[shape.name] = shape;
  });
  globalThis.__styleHandoff = {
    ownerDocument: ownerDocumentOf,
    defineDocumentCollection: defineDocumentCollection,
    mediaQueries: mediaQueries,
    matchMedia: function(text) { return String(__matchMedia(text)).charAt(0) === '1'; },
    supportsCondition: supportsCondition,
    ruleStyle: function(rule, read, write) {
      var source = null, record = '';
      return makeStyle(styleBlock(rule, function() {
        var text = read();
        if (text !== source) {
          record = String(__styleBlockParse(text));
          source = text;
        }
        return record;
      }, function(changed, text) { write(text); }));
    },
    fontFaceStyle: function(rule, read, write) {
      return makeDeclarationObject(CSSFontFaceDescriptors.prototype, fontFaceBlock(rule, read, write));
    }
  };

  function querySelector(sel) {
    var html = isHtmlDocument(this.nodeType === 9 ? this : ownerDocumentOf(this));
    return wrapNode(selectorResult(__querySelector(this.__ref, String(sel), String(html))));
  }
  function querySelectorAll(sel) {
    var html = isHtmlDocument(this.nodeType === 9 ? this : ownerDocumentOf(this));
    var out = [];
    selectorResult(__querySelectorAll(this.__ref, String(sel), String(html), function(ref) {
      out.push(wrapNode(ref));
    }));
    return makeStaticNodeList(out);
  }
  Element.prototype.querySelector = querySelector;
  Element.prototype.querySelectorAll = querySelectorAll;

  var queryTagName = globalThis.__elementsByTagName;
  delete globalThis.__elementsByTagName;
  var queryTagNameNS = globalThis.__elementsByTagNameNS;
  delete globalThis.__elementsByTagNameNS;
  var queryClassName = globalThis.__elementsByClassName;
  delete globalThis.__elementsByClassName;
  var queryChildElements = globalThis.__childElements;
  delete globalThis.__childElements;
  var elementListVersion = globalThis.__elementListVersion;
  delete globalThis.__elementListVersion;
  var ElementListRef = typeof WeakRef === 'function' ? WeakRef : undefined;
  var elementListDeref = ElementListRef && ElementListRef.prototype.deref;
  function liveElements(scope, attribute, query) {
    return makeHtmlCollection(liveItems(scope, attribute, query));
  }
  function liveNodes(scope, attribute, query) {
    var items = liveItems(scope, attribute, query);
    return liveNodeList({}, new WeakMap(), function(index) {
      var now = items();
      return index === undefined ? now.length : now[index] || null;
    });
  }
  function liveItems(scope, attribute, query) {
    var version, kept;
    return function() {
      var ref = privateGet(formRefs, scope);
      var current = elementListVersion(ref, attribute);
      var items = kept && current === version ? applyDOMBrand(elementListDeref, kept, []) : undefined;
      if (items === undefined) {
        items = [];
        query(ref, function(nodeRef) { items.push(wrapNode(nodeRef)); });
        kept = ElementListRef && new ElementListRef(items);
        version = current;
      }
      return items;
    };
  }
  function getElementsByTagName(tag) {
    tag = String(tag);
    var html = String(isHtmlDocument(this.nodeType === 9 ? this : ownerDocumentOf(this)));
    return liveElements(this, '', function(ref, append) { queryTagName(ref, tag, html, append); });
  }
  function liveElementsByTagNameNS(scope, namespace, localName) {
    return liveElements(scope, '', function(ref, append) { queryTagNameNS(ref, namespace, localName, append); });
  }
  function makeGetElementsByTagNameNS(nodeType) {
    return {
      getElementsByTagNameNS(namespace, localName) {
        var ref = privateGet(formRefs, this);
        if (!ref || +formNodeType(ref) !== nodeType) throw new TypeError('Illegal invocation');
        if (arguments.length < 2) throw new TypeError('getElementsByTagNameNS requires two arguments');
        if (typeof namespace === 'symbol') throw new TypeError('Cannot convert a Symbol to a DOMString');
        namespace = namespace === null || namespace === undefined ? '' : userAgentString(namespace);
        if (typeof localName === 'symbol') throw new TypeError('Cannot convert a Symbol to a DOMString');
        localName = userAgentString(localName);
        return liveElementsByTagNameNS(this, namespace, localName);
      }
    }.getElementsByTagNameNS;
  }
  function getElementsByClassName(names) {
    var scope = this;
    names = String(names);
    return liveElements(scope, 'class', function(ref, append) {
      var owner = scope.nodeType === 9 ? scope : ownerDocumentOf(scope);
      queryClassName(ref, names, String(owner.compatMode === 'BackCompat'), append);
    });
  }
  Element.prototype.getElementsByTagName = getElementsByTagName;
  Element.prototype.getElementsByTagNameNS = makeGetElementsByTagNameNS(1);
  Element.prototype.getElementsByClassName = getElementsByClassName;

  var childElementLists = globalThis.__agentTimers.domChildElementLists;
  if (!childElementLists) childElementLists = globalThis.__agentTimers.domChildElementLists = new WeakMap();
  function childElement(node, which) {
    var found = null;
    queryChildElements(privateGet(formRefs, node), which, function(ref) { found = wrapNode(ref); });
    return found;
  }
  Object.defineProperty(Element.prototype, 'children', {
    configurable: true,
    get: function() {
      var list = privateGet(childElementLists, this);
      if (!list) {
        list = liveElements(this, '', function(ref, append) { queryChildElements(ref, 'all', append); });
        privateSet(childElementLists, this, list);
      }
      return list;
    }
  });
  Object.defineProperty(Element.prototype, 'firstElementChild', {
    configurable: true, get: function() { return childElement(this, 'first'); }
  });
  Object.defineProperty(Element.prototype, 'lastElementChild', {
    configurable: true, get: function() { return childElement(this, 'last'); }
  });
  Object.defineProperty(Element.prototype, 'childElementCount', {
    configurable: true, get: function() { return this.children.length; }
  });
  Object.defineProperty(Element.prototype, 'nextElementSibling', {
    configurable: true,
    get: function() { var n = this.nextSibling; while (n) { if (n.nodeType === 1) return n; n = n.nextSibling; } return null; }
  });
  Object.defineProperty(Element.prototype, 'previousElementSibling', {
    configurable: true,
    get: function() { var n = this.previousSibling; while (n) { if (n.nodeType === 1) return n; n = n.previousSibling; } return null; }
  });

  function toNode(arg, doc) {
    return (typeof arg === 'string') ? (doc || document).createTextNode(arg) : arg;
  }
  function convertNodes(args, doc) {
    doc = doc || document;
    if (args.length === 1) return toNode(args[0], doc);
    var fragment = doc.createDocumentFragment();
    for (var i = 0; i < args.length; i++) fragment.appendChild(toNode(args[i], doc));
    return fragment;
  }
  function viableSibling(node, args, dir) {
    var s = dir < 0 ? node.previousSibling : node.nextSibling;
    while (s) {
      var found = false;
      for (var i = 0; i < args.length; i++) { if (args[i] === s) { found = true; break; } }
      if (!found) return s;
      s = dir < 0 ? s.previousSibling : s.nextSibling;
    }
    return null;
  }
  var childNodeMixin = {
    remove: function() { var p = this.parentNode; if (p) p.removeChild(this); },
    before: function() {
      var p = this.parentNode; if (!p || !arguments.length) return;
      var prev = viableSibling(this, arguments, -1);
      var node = convertNodes(arguments, ownerDocumentOf(this));
      p.insertBefore(node, prev ? prev.nextSibling : p.firstChild);
    },
    after: function() {
      var p = this.parentNode; if (!p || !arguments.length) return;
      var next = viableSibling(this, arguments, 1);
      p.insertBefore(convertNodes(arguments, ownerDocumentOf(this)), next);
    },
    replaceWith: function() {
      var p = this.parentNode; if (!p) return;
      var next = viableSibling(this, arguments, 1);
      var node = arguments.length ? convertNodes(arguments, ownerDocumentOf(this)) : null;
      if (this.parentNode === p) {
        if (node) p.replaceChild(node, this); else p.removeChild(this);
      } else if (node) {
        p.insertBefore(node, next);
      }
    }
  };
  var parentNodeMixin = {
    append: function() {
      if (!arguments.length) return;
      this.appendChild(convertNodes(arguments, this.nodeType === 9 ? this : ownerDocumentOf(this)));
    },
    prepend: function() {
      if (!arguments.length) return;
      var doc = this.nodeType === 9 ? this : ownerDocumentOf(this);
      this.insertBefore(convertNodes(arguments, doc), this.firstChild);
    },
    replaceChildren: function() {
      var doc = this.nodeType === 9 ? this : ownerDocumentOf(this);
      var inputs = [];
      for (var a = 0; a < arguments.length; a++) inputs.push(toNode(arguments[a], doc));
      ensureInsertionNodes(this, inputs, undefined, undefined, true);
      var node = inputs.length ? takeOutOfShadow(convertNodes(inputs, doc)) : null;
      var move = node ? prepareNodeMove(this, node) : null;
      if (node) {
        ensureInsertable(this, node, undefined, undefined, true);
        adoptMovedRoots(move, node);
        adoptIntoInsertionArena(this, node);
      }
      moBeginGroup(this);
      try {
        var kids = rawChildNodes(this);
        for (var i = 0; i < kids.length; i++) this.removeChild(kids[i]);
        if (node) insertNodeInto(this, node, undefined);
      } finally { moEndGroup(); }
      if (move) {
        finalizeNodeMove(move);
        prepareScriptsAfterInsertion(this, move.roots);
      }
    }
  };
  function installMixin(proto, mixin) {
    for (var k in mixin) {
      if (Object.prototype.hasOwnProperty.call(mixin, k)) {
        Object.defineProperty(proto, k, {
          configurable: true, writable: true, enumerable: false, value: mixin[k]
        });
      }
    }
  }
  function attributeRecords(el) {
    var out = [];
    __attributeRecords(privateGet(formRefs, el), function(ns, prefix, local) {
      out.push({ ns: ns || null, prefix: prefix || null, local: local,
        qname: prefix ? prefix + ':' + local : local });
    });
    return out;
  }
  function Attr() { throw new TypeError('Illegal constructor'); }
  Attr.prototype = Object.create(Node.prototype);
  Object.defineProperty(Attr.prototype, 'constructor', {
    configurable: true, writable: true, value: Attr
  });
  function attrReference(attr) {
    var ref = privateGet(formRefs, attr);
    if (!ref || +formNodeType(ref) !== 2) throw new TypeError('Illegal Attr receiver');
    return ref;
  }
  function attrElementReference(el) {
    var ref = privateGet(formRefs, el);
    if (!ref || +formNodeType(ref) !== 1) throw new TypeError('Illegal Element receiver');
    return ref;
  }
  function createAttr(doc, ns, prefix, local, value) {
    var ref = privateGet(formRefs, doc);
    if (!ref || +formNodeType(ref) !== 9) throw new TypeError('Illegal Document receiver');
    var attr = wrapNode(__createAttribute(ref, ns || '', prefix || '', local, value));
    ownerDocuments.set(attr, doc);
    return attr;
  }
  function attrFor(el, ns, local) {
    var attr = wrapNode(__attributeNode(privateGet(formRefs, el), ns || '', local));
    if (attr && !ownerDocuments.has(attr)) ownerDocuments.set(attr, ownerDocumentOf(el));
    return attr;
  }
  function attrOwner(attr) { return wrapNode(__attributeOwner(attrReference(attr))); }
  Object.defineProperty(Attr.prototype, 'namespaceURI', {
    configurable: true, get: function() { return __namespaceURI(attrReference(this)); }
  });
  Object.defineProperty(Attr.prototype, 'prefix', {
    configurable: true, get: function() { return __prefix(attrReference(this)); }
  });
  Object.defineProperty(Attr.prototype, 'localName', {
    configurable: true, get: function() { return __localName(attrReference(this)); }
  });
  Object.defineProperty(Attr.prototype, 'name', {
    configurable: true, get: function() { return __nodeName(attrReference(this)); }
  });
  Object.defineProperty(Attr.prototype, 'ownerElement', {
    configurable: true, get: function() { return attrOwner(this); }
  });
  Object.defineProperty(Attr.prototype, 'specified', {
    configurable: true, get: function() { attrReference(this); return true; }
  });
  function attrValue(attr) { return __nodeValue(attrReference(attr)); }
  function setAttrValue(attr, value) {
    var ref = attrReference(attr);
    var ownerRef = __attributeOwner(ref), isPlain = ownerRef && !formNamespace(ref);
    var name = isPlain && nativeBodyLoadLocalName(ref), old = isPlain ? layerAttribute(ownerRef, name) : undefined;
    __setAttributeNodeValue(ref, value);
    if (ownerRef) {
      if (!formNamespace(ref)) handlerAttributeMutated(nativeBodyLoadLocalName(ref));
      if (__nodeName(ref) === 'style') inlineStyleStates.delete(wrapNode(ownerRef));
      moAfterMutation(ownerRef);
      if (old !== undefined) layers.changed(ownerRef, name, old);
    }
  }
  Object.defineProperty(Attr.prototype, 'value', {
    configurable: true, get: function() { return attrValue(this); },
    set: function(value) { setAttrValue(this, String(value)); }
  });
  var nullableAttrValue = {
    configurable: true, get: function() { return attrValue(this); },
    set: function(value) { setAttrValue(this, value == null ? '' : String(value)); }
  };
  Object.defineProperty(Attr.prototype, 'nodeValue', nullableAttrValue);
  Object.defineProperty(Attr.prototype, 'textContent', nullableAttrValue);
  globalThis.Attr = Attr;

  var namedNodeMaps = globalThis.__agentTimers.domNamedNodeMaps;
  if (!namedNodeMaps) namedNodeMaps = globalThis.__agentTimers.domNamedNodeMaps = new WeakMap();
  var namedNodeMapElements = globalThis.__agentTimers.domNamedNodeMapElements;
  if (!namedNodeMapElements) namedNodeMapElements = globalThis.__agentTimers.domNamedNodeMapElements = new WeakMap();
  function namedNodeMapElement(map) {
    var el = privateGet(namedNodeMapElements, map);
    if (!el) throw new TypeError('Illegal invocation');
    return el;
  }
  function findAttributeRecord(records, name) {
    for (var i = 0; i < records.length; i++) {
      if (records[i].qname === name) return records[i];
    }
    return null;
  }
  function NamedNodeMap() { throw new TypeError('Illegal constructor'); }
  NamedNodeMap.prototype.item = function(i) {
    var el = namedNodeMapElement(this);
    i = Number(i) >>> 0;
    var recs = attributeRecords(el);
    if (i >= recs.length) return null;
    var r = recs[i];
    return attrFor(el, r.ns, r.local);
  };
  NamedNodeMap.prototype.getNamedItem = function(qname) {
    return namedNodeMapElement(this).getAttributeNode(qname);
  };
  NamedNodeMap.prototype.getNamedItemNS = function(ns, local) {
    return namedNodeMapElement(this).getAttributeNodeNS(ns, local);
  };
  NamedNodeMap.prototype.setNamedItem = function(attr) { return namedNodeMapElement(this).setAttributeNode(attr); };
  NamedNodeMap.prototype.setNamedItemNS = function(attr) { return namedNodeMapElement(this).setAttributeNodeNS(attr); };
  NamedNodeMap.prototype.removeNamedItem = function(qname) {
    var el = namedNodeMapElement(this);
    var a = el.getAttributeNode(qname);
    if (!a) throw new DOMException("No attribute named '" + qname + "'.", "NotFoundError");
    el.removeAttribute(qname);
    return a;
  };
  NamedNodeMap.prototype.removeNamedItemNS = function(ns, local) {
    var el = namedNodeMapElement(this);
    var a = el.getAttributeNodeNS(ns, local);
    if (!a) throw new DOMException("No such attribute.", "NotFoundError");
    el.removeAttributeNS(ns, local);
    return a;
  };
  Object.defineProperty(NamedNodeMap.prototype, 'length', {
    configurable: true, get: function() { return attributeRecords(namedNodeMapElement(this)).length; }
  });
  globalThis.NamedNodeMap = NamedNodeMap;
  function namedNodeMapFor(el) {
    var existing = privateGet(namedNodeMaps, el);
    if (existing) return existing;
    var map = makeIndexedNamedCollection(NamedNodeMap.prototype,
      function() { return attributeRecords(el); },
      function(record) { return attrFor(el, record.ns, record.local); },
      function(records, name) {
        return attributeName(el, name) === name ? findAttributeRecord(records, name) : null;
      },
      function(record, appendName) {
        if (attributeName(el, record.qname) === record.qname) appendName(record.qname);
      });
    privateSet(namedNodeMapElements, map, el);
    privateSet(namedNodeMaps, el, map);
    return map;
  }
  Object.defineProperty(Element.prototype, 'attributes', {
    configurable: true,
    get: function() {
      attrElementReference(this);
      return namedNodeMapFor(this);
    }
  });
  Element.prototype.getAttributeNode = function(qname) {
    attrElementReference(this);
    qname = attributeName(this, String(qname));
    var record = findAttributeRecord(attributeRecords(this), qname);
    return record ? attrFor(this, record.ns, record.local) : null;
  };
  Element.prototype.getAttributeNodeNS = function(ns, local) {
    attrElementReference(this);
    return attrFor(this, nsArg(ns), String(local));
  };
  function setAttrNode(el, attr) {
    var elementRef = attrElementReference(el);
    var ref = attrReference(attr);
    var owner = wrapNode(__attributeOwner(ref));
    if (owner === el) return attr;
    if (owner) {
      throw new DOMException("The attribute is in use by another element.", "InUseAttributeError");
    }
    var doc = ownerDocumentOf(el);
    if (domAgentDispatch && domAgentDispatch('prepareAdoption', elementRef, ref)) {
      moFlush();
      domAgentDispatch('adopt', elementRef, ref);
    }
    var name = !formNamespace(ref) && nativeBodyLoadLocalName(ref);
    var oldText = name ? layerAttribute(elementRef, name) : undefined;
    var old = wrapNode(__setAttributeNode(elementRef, ref));
    ownerDocuments.set(attr, doc);
    if (old) ownerDocuments.set(old, doc);
    if (!formNamespace(ref)) handlerAttributeMutated(nativeBodyLoadLocalName(ref));
    if (__nodeName(ref) === 'style') inlineStyleStates.delete(el);
    scriptAttributeAdded(elementRef, formNamespace(ref), nativeBodyLoadLocalName(ref));
    moAfterMutation(elementRef);
    scriptSourceChanged(el, formNamespace(ref), nativeBodyLoadLocalName(ref));
    if (oldText !== undefined) layers.changed(elementRef, name, oldText);
    return old;
  }
  Element.prototype.setAttributeNode = function(attr) { return setAttrNode(this, attr); };
  Element.prototype.setAttributeNodeNS = function(attr) { return setAttrNode(this, attr); };
  function removeAttrNode(el, attr) {
    var elementRef = attrElementReference(el);
    var ref = attrReference(attr);
    if (wrapNode(__attributeOwner(ref)) !== el) {
      throw new DOMException("The attribute is not on this element.", "NotFoundError");
    }
    ownerDocuments.set(attr, ownerDocumentOf(el));
    if (__nodeName(ref) === 'style') inlineStyleStates.delete(el);
    moRemoveAttributeNS(elementRef, formNamespace(ref) || '', __localName(ref));
    return attr;
  }
  Element.prototype.removeAttributeNode = function(attr) { return removeAttrNode(this, attr); };

  installMixin(Element.prototype, childNodeMixin);
  installMixin(CharacterData.prototype, childNodeMixin);
  installMixin(DocumentType.prototype, childNodeMixin);
  installMixin(Element.prototype, parentNodeMixin);
  installMixin(DocumentFragment.prototype, parentNodeMixin);
  for (var pnI = 0; pnI < 4; pnI++) {
    var pnName = ['children', 'firstElementChild', 'lastElementChild', 'childElementCount'][pnI];
    var pnDesc = Object.getOwnPropertyDescriptor(Element.prototype, pnName);
    if (pnDesc) Object.defineProperty(DocumentFragment.prototype, pnName, pnDesc);
  }

  function customElementSyntaxError(name) {
    return new DOMException("'" + name + "' is not a valid custom element name.", 'SyntaxError');
  }

  var customElementNamePattern = /^[a-z][^A-Z\0\t\n\f\r \/>]*$/;
  function isValidCustomElementName(name) {
    return name.indexOf('-') > 0 && !reservedCustomElementNames[name] && customElementNamePattern.test(name);
  }

  function customElementCallback(holder, name) {
    var value = holder[name];
    if (value !== undefined && typeof value !== 'function') {
      throw new TypeError(name + ' must be a function');
    }
    return value || null;
  }

  function toDomStringSequence(value) {
    if (value === undefined) return [];
    var iter = idlIsObject(value) ? value[Symbol.iterator] : undefined;
    if (typeof iter !== 'function') throw new TypeError('value is not iterable');
    var iterator = iter.call(value);
    var out = [];
    while (true) {
      var step = iterator.next();
      if (step.done) return out;
      out.push(`${step.value}`);
    }
  }

  var ceApply = Reflect.apply, ceConstruct = Reflect.construct, ceSetPrototype = Reflect.setPrototypeOf;
  var nativeState = globalThis.__ceState, nativeSetState = globalThis.__ceSetState;
  var nativeUpgradables = globalThis.__ceUpgradables, nativeIsValue = globalThis.__ceIsValue;
  var nativeSetPrefix = globalThis.__ceSetPrefix, nativeCreateLike = globalThis.__ceCreateLike;
  var nativeIsConnected = globalThis.__ceConnected, nativeCreateElement = globalThis.__createElement;
  var nativeCreateElementNS = globalThis.__createElementNS;
  delete globalThis.__ceUpgradables;
  delete globalThis.__ceIsValue;
  delete globalThis.__ceSetPrefix;
  delete globalThis.__ceCreateLike;
  delete globalThis.__ceConnected;
  var nativeFinishParsed = globalThis.__ceFinishParsed, nativeReflectNode = globalThis.__reflectNode;
  delete globalThis.__ceFinishParsed;
  var nativeRegistry = globalThis.__ceRegistry, nativeSetRegistry = globalThis.__ceSetRegistry;
  var nativeCopyShadow = globalThis.__ceCopyShadow, nativeSettleAdopted = globalThis.__ceSettleAdopted;
  var nativeInitialize = globalThis.__ceInitialize;
  delete globalThis.__ceRegistry;
  delete globalThis.__ceSetRegistry;
  delete globalThis.__ceCopyShadow;
  delete globalThis.__ceSettleAdopted;
  delete globalThis.__ceInitialize;
  var ceShared = globalThis.__agentTimers.ceReactions;
  if (!ceShared) {
    ceShared = globalThis.__agentTimers.ceReactions = {
      __proto__: null, active: false, stack: [], backup: [], isScheduled: false,
      reactions: new WeakMap(), definitions: new WeakMap(), constructors: new WeakMap(),
      names: Object.create(null), registries: [], registryData: new WeakMap()
    };
  }
  var ceResolved = Promise.resolve();
  var ceThen = Promise.prototype.then;
  function makeRegistry(code) {
    return {
      __proto__: null, isRunning: false, pending: Object.create(null), code: code, isScoped: code !== '',
      byName: Object.create(null), byConstructor: new WeakMap(), documents: [], object: null
    };
  }
  var pageRegistry = makeRegistry('');

  function globalRegistryOf(doc) {
    if (doc === document) return pageRegistry;
    var platform = doc && privateGet(documentPlatforms, doc);
    return platform && platform.registry || null;
  }
  function registryOfCode(code, doc) {
    if (code === '') return globalRegistryOf(doc);
    return code === 'n' || code === 'k' ? null : ceShared.registries[code] || null;
  }
  function registryOfNode(node, ref) {
    return registryOfCode(nativeRegistry(ref), node.nodeType === 9 ? node : ownerDocumentOf(node));
  }
  function registryOfDocument(doc) {
    return globalRegistryOf(doc) || (ceShared.registries.length ? registryOfNode(doc, privateGet(formRefs, doc)) : null);
  }
  function setRegistry(node, doc, registry) {
    var code = registry ? registry.code : globalRegistryOf(doc) ? 'n' : '';
    if (code !== '') nativeSetRegistry(privateGet(formRefs, node), code);
  }
  function inertMark(doc) { return globalRegistryOf(doc) ? '0' : '1'; }
  function copyRule(node, doc) {
    return inertMark(node.nodeType === 9 ? node : ownerDocumentOf(node)) + inertMark(doc);
  }
  function markupView(node) {
    var doc = node.nodeType === 9 ? node : ownerDocumentOf(node);
    if (globalRegistryOf(doc)) return '';
    var registry = registryOfDocument(doc);
    return '!' + (registry ? registry.code : '');
  }
  function givenRegistry(value, doc) {
    var registry = idlIsObject(value) ? privateGet(ceShared.registryData, value) : undefined;
    if (!registry) throw new TypeError('customElementRegistry is not a CustomElementRegistry');
    if (!registry.isScoped && registry !== registryOfDocument(doc)) {
      throw new DOMException('The registry belongs to another document.', 'NotSupportedError');
    }
    return registry;
  }
  function registryObjectOf(node) {
    var registry = registryOfNode(node, privateGet(formRefs, node));
    return registry ? registry.object : null;
  }
  function lookUpDefinition(registry, local, isValue) {
    if (!registry) return null;
    var def = registry.byName[local];
    if (def && def.localName === local) return def;
    def = isValue === null ? null : registry.byName[isValue];
    return def && def.localName === local ? def : null;
  }
  function definitionFor(el, ref) {
    if (nativeNodeFacts(ref).charAt(0) !== 'h') return null;
    return lookUpDefinition(registryOfNode(el, ref), __localName(ref), nativeIsValue(ref));
  }

  function ceReport(culprit, error) {
    if (domAgentDispatch) domAgentDispatch('ceReport', culprit, error);
    else reportListenerException(error);
  }

  function ceEnqueueElement(el) {
    var stack = ceShared.stack;
    if (stack.length) {
      stack[stack.length - 1].push(el);
      return;
    }
    ceShared.backup.push(el);
    if (!ceShared.isScheduled) ceScheduleBackup();
  }
  function ceScheduleBackup() {
    ceShared.isScheduled = true;
    ceApply(ceThen, ceResolved, [ceProcessBackupQueue]);
  }

  function ceProcessBackupQueue() {
    ceShared.isScheduled = false;
    ceDrainCandidates();
    var queue = ceShared.backup;
    ceShared.backup = [];
    ceInvokeReactions(queue);
  }

  function ceReact(el, reaction) {
    var list = privateGet(ceShared.reactions, el);
    if (!list) privateSet(ceShared.reactions, el, list = []);
    list.push(reaction);
    ceEnqueueElement(el);
  }

  function ceEnqueueUpgrade(el, def) {
    ceReact(el, { __proto__: null, upgrade: def });
  }

  function ceEnqueueCallback(el, name, args) {
    var def = privateGet(ceShared.definitions, el);
    if (!def) return;
    var callback = def.callbacks[name];
    if (name === 'connectedMoveCallback' && !callback) {
      ceEnqueueCallback(el, 'disconnectedCallback', args);
      ceEnqueueCallback(el, 'connectedCallback', args);
      return;
    }
    if (!callback) return;
    if (name === 'attributeChangedCallback' && def.observedAttributes.indexOf(args[0]) < 0) return;
    ceReact(el, { __proto__: null, callback: callback, args: args });
  }

  function ceInvokeReactions(queue) {
    for (var i = 0; i < queue.length; i++) {
      var el = queue[i];
      var list = privateGet(ceShared.reactions, el);
      while (list && list.length) {
        var reaction = list.shift();
        if (reaction.upgrade) {
          upgradeElement(el, reaction.upgrade);
          continue;
        }
        try {
          ceApply(reaction.callback, el, reaction.args);
        } catch (err) {
          ceReport(reaction.callback, err);
        }
      }
    }
  }

  function ceDrainCandidates() {
    if (!ceShared.active) return;
    if (domAgentDispatch) return domAgentDispatch('ceFlush');
    ceRecords(__ceTake());
  }

  function ceUnescape(text) {
    if (text.indexOf('\\') < 0) return text;
    return text.replace(/\\(.)/g, function(_, c) {
      return c === 'n' ? '\n' : c === 'r' ? '\r' : c === 't' ? '\t' : c;
    });
  }

  function tryToUpgrade(fields, only) {
    var local = ceUnescape(fields[2]), isValue = fields[3] === '1' ? ceUnescape(fields[4]) : null;
    if (!ceShared.names[local] && (isValue === null || !ceShared.names[isValue])) return;
    var el = nodeByRawId(fields[1]);
    var registry = el && registryOfCode(fields[5], ownerDocumentOf(el));
    var def = only && registry !== only ? null : lookUpDefinition(registry, local, isValue);
    if (def) ceEnqueueUpgrade(el, def);
  }

  function ceRecords(blob, only) {
    if (!blob) return;
    var lines = String(blob).split('\n');
    for (var i = 0; i < lines.length; i++) {
      var f = lines[i].split('\t');
      if (f[0] === 'U') {
        tryToUpgrade(f, only);
        continue;
      }
      if (f[0] === 'S') {
        ceShared.registries[f[2]].documents.push(f[1]);
        continue;
      }
      var el = nodeByRawId(f[1]);
      if (!el || !privateHas(ceShared.definitions, el)) continue;
      if (f[0] === 'C') ceEnqueueCallback(el, 'connectedCallback', []);
      else if (f[0] === 'D') ceEnqueueCallback(el, 'disconnectedCallback', []);
      else if (f[0] === 'M') ceEnqueueCallback(el, 'connectedMoveCallback', []);
      else if (f[0] === 'J') {
        ceEnqueueCallback(el, 'adoptedCallback', [nodeByRawId(f[2]), nodeByRawId(f[3])]);
      } else if (f[0] === 'F') {
        ceEnqueueCallback(el, 'formAssociatedCallback', [f[2] ? nodeByRawId(f[2]) : null]);
      } else if (f[0] === 'O') {
        ceEnqueueCallback(el, 'formDisabledCallback', [f[2] === '1']);
      } else if (f[0] === 'A') {
        ceEnqueueCallback(el, 'attributeChangedCallback', [
          ceUnescape(f[2]),
          f[4] === '1' ? ceUnescape(f[5]) : null,
          f[6] === '1' ? ceUnescape(f[7]) : null,
          f[3] ? ceUnescape(f[3]) : null
        ]);
      }
    }
  }

  function ceRunScoped(fn, self, args, quick) {
    var stack = ceShared.stack;
    if (stack.length) ceDrainCandidates();
    stack.push([]);
    try {
      if (quick && quick(self, args[0], args[1])) return args[0];
      return ceApply(fn, self, args);
    } finally {
      ceDrainCandidates();
      ceInvokeReactions(stack.pop());
    }
  }

  var rawAppendChild = Node.prototype.appendChild;
  function appendQuietly(parent, child) {
    if (!plainInsert(parent, child)) ceApply(rawAppendChild, parent, [child]);
  }
  var quickMoves = new Map([
    [Node.prototype.appendChild, plainInsert],
    [Node.prototype.insertBefore, plainInsert],
    [Node.prototype.removeChild, plainRemove]
  ]);
  function ceReactionsScope(fn) {
    var quick = fn === Node.prototype.appendChild ? function(self, node) { return plainInsert(self, node); }
      : quickMoves.get(fn);
    var scoped = quick ? function(node, reference) {
      if (ceShared.active) return ceRunScoped(fn, this, arguments, quick);
      return quick(this, node, reference) ? node : ceApply(fn, this, arguments);
    } : function() {
      if (!ceShared.active) return ceApply(fn, this, arguments);
      return ceRunScoped(fn, this, arguments);
    };
    Object.defineProperty(scoped, 'name', { configurable: true, value: fn.name });
    Object.defineProperty(scoped, 'length', { configurable: true, value: fn.length });
    return scoped;
  }

  function ceActivate() {
    if (ceShared.active) return;
    ceShared.active = true;
    if (domAgentDispatch) domAgentDispatch('ceActive');
    else __ceRecording('1');
  }

  function installCustomElementReactions() {
    var wrapped = new Map();
    var members = String(__ceReactionMembers()).split(',');
    for (var i = 0; i < members.length; i++) {
      var dot = members[i].indexOf('.');
      if (dot < 0) continue;
      var Iface = globalThis[members[i].slice(0, dot)];
      var name = members[i].slice(dot + 1);
      var owner = Iface && Iface.prototype;
      while (owner && !Object.prototype.hasOwnProperty.call(owner, name)) {
        owner = Object.getPrototypeOf(owner);
      }
      if (!owner) continue;
      var done = wrapped.get(owner);
      if (!done) wrapped.set(owner, done = Object.create(null));
      if (done[name]) continue;
      done[name] = true;
      var desc = Object.getOwnPropertyDescriptor(owner, name);
      if (desc.set) desc.set = ceReactionsScope(desc.set);
      else if (typeof desc.value === 'function') desc.value = ceReactionsScope(desc.value);
      else continue;
      Object.defineProperty(owner, name, desc);
    }
  }
  globalThis.__cePump = function() {
    ceDrainCandidates();
    if (ceShared.backup.length) ceScheduleBackup();
  };

  function constructFor(def, registry) {
    var ctor = def.constructor, before = privateGet(ceShared.constructors, ctor);
    if (registry) privateSet(ceShared.constructors, ctor, registry);
    else privateDelete(ceShared.constructors, ctor);
    try {
      return ceConstruct(ctor, []);
    } finally {
      if (before) privateSet(ceShared.constructors, ctor, before);
      else privateDelete(ceShared.constructors, ctor);
    }
  }

  function upgradeElement(el, def) {
    var ref = privateGet(formRefs, el), state = nativeState(ref);
    if (state !== 'undefined' && state !== 'uncustomized') return;
    privateSet(ceShared.definitions, el, def);
    nativeSetState(ref, 'failed');
    if (def.callbacks.attributeChangedCallback) {
      attributeRecords(el).forEach(function(record) {
        var value = __getAttributeNS(ref, record.ns || '', record.local);
        ceEnqueueCallback(el, 'attributeChangedCallback', [record.local, null, value, record.ns]);
      });
    }
    if (nativeIsConnected(ref)) ceEnqueueCallback(el, 'connectedCallback', []);
    var failure = null;
    def.stack.push(el);
    try {
      if (def.disabledFeatures.indexOf('shadow') >= 0 && shadowRootOfAny(el)) {
        throw new DOMException('The element has a shadow root, which its definition disables.', 'NotSupportedError');
      }
      becomeFormControl(el, def);
      nativeSetState(ref, 'precustomized');
      if (constructFor(def, registryOfNode(el, ref)) !== el) {
        throw new TypeError('The custom element constructor returned another object');
      }
    } catch (error) {
      failure = { error: error };
    }
    def.stack.pop();
    if (!failure) {
      nativeSetState(ref, 'custom');
      if (def.formAssociated) ceDrainCandidates();
      return;
    }
    privateDelete(ceShared.definitions, el);
    var reactions = privateGet(ceShared.reactions, el);
    if (reactions) reactions.length = 0;
    ceReport(def.constructor, failure.error);
  }

  function makeHtmlElement(doc, prefix, local, isValue, state) {
    var given = isValue === null ? '' : '=' + isValue;
    var ref = prefix === null ? nativeCreateElement(local, 'true', given)
      : nativeCreateElementNS(XHTML_NS, prefix + ':' + local, given);
    if (state) nativeSetState(ref, state);
    var el = wrapNode(ref);
    privateSet(ownerDocuments, el, doc);
    return el;
  }
  function checkConstructed(el, doc, local) {
    var ref = privateSetHas(domNodes, el) ? privateGet(formRefs, el) : undefined;
    if (ref === undefined || nativeNodeFacts(ref).charAt(0) !== 'h') {
      throw new TypeError('The custom element constructor did not return an HTML element');
    }
    var problem = attributeRecords(el).length ? 'attributes' : __firstChild(ref) ? 'children'
      : __parentNode(ref) ? 'a parent' : ownerDocumentOf(el) !== doc ? 'another document'
      : __localName(ref) !== local ? 'another name' : null;
    if (problem) throw new DOMException('The constructed custom element has ' + problem + '.', 'NotSupportedError');
  }
  function createHtmlElement(doc, prefix, local, isValue, registry) {
    var def = lookUpDefinition(registry, local, isValue);
    if (def && !def.isBuiltIn) return constructAutonomous(doc, prefix, local, def, registry);
    var el = makeHtmlElement(doc, prefix, local, isValue);
    setRegistry(el, doc, registry);
    if (def) upgradeBuiltIn(el, def);
    return el;
  }
  function upgradeBuiltIn(el, def) {
    var ref = privateGet(formRefs, el);
    upgradeElement(el, def);
    if (nativeState(ref) !== 'custom') nativeSetState(ref, 'failed');
  }
  function constructAutonomous(doc, prefix, local, def, registry) {
    var el;
    try {
      el = constructFor(def, registry);
      checkConstructed(el, doc, local);
      setRegistry(el, doc, registry);
    } catch (error) {
      ceReport(def.constructor, error);
      el = makeHtmlElement(doc, prefix, local, null, 'failed');
      setRegistry(el, doc, registry);
      return el;
    }
    if (prefix !== null) nativeSetPrefix(privateGet(formRefs, el), prefix);
    return el;
  }
  function copyElement(node, doc, how) {
    var copy = wrapNode(nativeCreateLike(privateGet(formRefs, node), how));
    privateSet(ownerDocuments, copy, doc);
    if (!ceShared.active) return copy;
    var ref = privateGet(formRefs, copy);
    var def = nativeState(ref) === 'undefined' ? definitionFor(copy, ref) : null;
    if (def) ceEnqueueUpgrade(copy, def);
    return copy;
  }

  function createElementForHtmlConstructor(Ctor, htmlName, newTarget) {
    var registry = privateGet(ceShared.constructors, newTarget) || pageRegistry;
    var def = privateGet(registry.byConstructor, newTarget);
    if (!def) throw new TypeError('Illegal constructor');
    var tags = htmlInterfaceDefinitions[htmlName].tags || [];
    if (def.isBuiltIn ? tags.indexOf(def.localName) < 0 : htmlName !== 'HTMLElement') {
      throw new TypeError('The custom element extends another interface');
    }
    var proto = newTarget.prototype;
    if (!idlIsObject(proto)) {
      proto = domAgentDispatch && domAgentDispatch('cePrototype', newTarget, htmlName) || Ctor.prototype;
    }
    var stack = def.stack, el;
    if (stack.length) {
      el = stack[stack.length - 1];
      if (el === null) throw new TypeError('The custom element is constructed already');
      if (!ceSetPrototype(el, proto)) throw new TypeError('The prototype of the element is fixed');
      stack[stack.length - 1] = null;
      return el;
    }
    el = makeHtmlElement(document, null, def.localName, def.isBuiltIn ? def.name : null);
    ceSetPrototype(el, proto);
    setRegistry(el, document, registry);
    privateSet(ceShared.definitions, el, def);
    becomeFormControl(el, def);
    nativeSetState(privateGet(formRefs, el), 'custom');
    return el;
  }

  function becomeFormControl(el, def) {
    if (!def.formAssociated) return;
    nativeInternals(privateGet(formRefs, el), 'control');
    applyDOMBrand(gcWeakMapSet, formValidityCreators, [el, validityObjectLocal]);
    applyDOMBrand(gcWeakMapSet, formInvalidEventCreators, [el, fireInvalidLocal]);
  }

  function upgradeWithin(node) {
    if (ceShared.active) ceRecords(nativeUpgradables(privateGet(formRefs, node)));
  }

  function creationOptions(options, doc) {
    var given = { __proto__: null, isValue: null, registry: undefined };
    if (idlIsObject(options)) {
      var registry = options.customElementRegistry, isValue = options.is;
      if (isValue !== undefined) given.isValue = `${isValue}`;
      if (registry !== undefined) {
        if (registry !== null && given.isValue !== null) {
          throw new DOMException('is and customElementRegistry cannot be given together.', 'NotSupportedError');
        }
        given.registry = registry === null ? null : givenRegistry(registry, doc);
      }
    }
    if (given.registry === undefined) given.registry = registryOfDocument(doc);
    return given;
  }
  function needsOptions(options) { return options !== undefined || ceShared.registries.length > 0; }

  function Document() {
    if (!(this instanceof Document)) {
      throw new TypeError("Constructor Document requires 'new'");
    }
    return newDocument('xml', 'application/xml');
  }
  Document.prototype = Object.create(Node.prototype);
  Object.defineProperty(Document.prototype, 'contentType', Object.getOwnPropertyDescriptor({
    get contentType() { return requireDocumentMetadata(this).contentType; }
  }, 'contentType'));
  function documentURL() {
    var response = requireDocumentMetadata(this).response;
    var platform = privateGet(documentPlatforms, this);
    return response ? response.url : platform ? platform.readURL() : 'about:blank';
  }
  Object.defineProperties(Document.prototype, {
    URL: { configurable: true, enumerable: true, get: documentURL },
    documentURI: { configurable: true, enumerable: true, get: documentURL },
    domain: { configurable: true, enumerable: true, get: function() {
      var response = requireDocumentMetadata(this).response;
      var platform = privateGet(documentPlatforms, this);
      var origin = response ? response.origin : platform ? platform.readOrigin() : 'null';
      return documentHostname(origin);
    } },
    referrer: { configurable: true, enumerable: true, get: function() {
      var response = requireDocumentMetadata(this).response;
      var platform = privateGet(documentPlatforms, this);
      return !response && platform ? platform.readReferrer() : '';
    } },
    lastModified: { configurable: true, enumerable: true, get: function() {
      var response = requireDocumentMetadata(this).response;
      var platform = privateGet(documentPlatforms, this);
      var timestamp = response ? response.lastModified : platform && platform.readLastModified();
      return documentLastModified(timestamp == null ? documentDateNow() : +timestamp);
    } }
  });
  function projectedFocus(root) {
    var ref = currentFocus(), projected = ref;
    while (ref) {
      if (ref === root) return wrapNode(projected);
      var parent = focusParent(ref);
      if (parent) { ref = parent; continue; }
      projected = ref = +focusType(ref) === 11 ? focusShadowHost(ref) : null;
    }
    return null;
  }
  Object.defineProperty(Document.prototype, 'activeElement', {
    configurable: true, get: function() {
      var platform = documentPlatformFor(this);
      var ref = privateGet(formRefs, this);
      return (platform && platform.readFocus()) || wrapNode(focusBody(ref) || focusRoot(ref));
    }
  });
  Document.prototype.hasFocus = function() {
    var platform = documentPlatformFor(this);
    return !!platform && !!focusFact(platform.focusDocument(), 'has');
  };
  Object.defineProperty(Document.prototype, 'defaultView', {
    get: function() {
      var platform = documentPlatformFor(this);
      return platform ? platform.view : null;
    },
    configurable: true
  });
  var documentCollectionFactories = Object.create(null);
  function registerDocumentCollections(doc) {
    var collections;
    privateSet(documentCollectionGetters, doc, function(name) {
      if (!collections) collections = domObjectCreate(null);
      if (collections[name] === undefined) {
        collections[name] = documentCollectionFactories[name](doc);
      }
      return collections[name];
    });
  }
  function defineDocumentCollection(name, create) {
    documentCollectionFactories[name] = create;
    Object.defineProperty(Document.prototype, name, {
      configurable: true, enumerable: true, get: function() {
        var getCollection = privateGet(documentCollectionGetters, this);
        if (!getCollection) throw new TypeError('Illegal invocation');
        return getCollection(name);
      }
    });
  }
  defineDocumentCollection('images', function(doc) {
    return liveElementsByTagNameNS(doc, XHTML_NS, 'img');
  });
  defineDocumentCollection('forms', function(doc) {
    return liveElementsByTagNameNS(doc, XHTML_NS, 'form');
  });
  defineDocumentCollection('scripts', function(doc) {
    return liveElementsByTagNameNS(doc, XHTML_NS, 'script');
  });
  defineDocumentCollection('links', function(doc) {
    return makeHtmlCollection(function() {
      var links = [];
      queryTagNameNS(privateGet(formRefs, doc), XHTML_NS, '*', function(ref) {
        var name = __localName(ref);
        if ((name === 'a' || name === 'area') && __getAttributeNS(ref, '', 'href') !== null) links.push(wrapNode(ref));
      });
      return links;
    });
  });
  Object.defineProperty(Document.prototype, 'cookie', {
    get: function() {
      var platform = documentPlatformFor(this);
      return platform ? platform.readCookie() : '';
    },
    set: function(value) {
      var platform = documentPlatformFor(this);
      if (platform) platform.writeCookie(String(value));
    },
    configurable: true,
    enumerable: true
  });
  var elementNames = Object.create(null);
  function loweredElementName(tag) {
    var lowered = elementNames[tag];
    if (lowered !== undefined) return lowered;
    validateElementName(tag);
    return elementNames[tag] = asciiLower(tag);
  }
  Document.prototype.createElement = function(tag, options) {
    tag = String(tag);
    var lowered = loweredElementName(tag);
    var metadata = privateGet(documentMetadata, this);
    var isHtml = !!(metadata && metadata.isHtml);
    if (isHtml) tag = lowered;
    var htmlNamespace = isHtml || !!(metadata && metadata.contentType === 'application/xhtml+xml');
    var given = needsOptions(options) ? creationOptions(options, this) : null;
    var isValue = given ? given.isValue : null;
    if (htmlNamespace && (isValue !== null || ceShared.active && tag.indexOf('-') > 0)) {
      return createHtmlElement(this, null, tag, isValue, given ? given.registry : registryOfDocument(this));
    }
    var el = wrapNode(__createElement(tag, String(htmlNamespace)));
    ownerDocuments.set(el, this);
    if (given) setRegistry(el, this, given.registry);
    return el;
  };
  Document.prototype.createElementNS = function(ns, qname, options) {
    ns = (ns === null || ns === undefined) ? null : String(ns);
    qname = String(qname);
    var given = needsOptions(options) ? creationOptions(options, this) : null;
    var isValue = given ? given.isValue : null;
    validateNS(ns, qname);
    if (ns === XHTML_NS && (isValue !== null || ceShared.active && qname.indexOf('-') > 0)) {
      var cut = qname.indexOf(':');
      return createHtmlElement(this, cut < 0 ? null : qname.slice(0, cut), qname.slice(cut + 1), isValue,
        given ? given.registry : registryOfDocument(this));
    }
    var el = wrapNode(__createElementNS(ns === null ? '' : ns, qname));
    ownerDocuments.set(el, this);
    if (given) setRegistry(el, this, given.registry);
    return el;
  };
  Document.prototype.createTextNode = function(data) {
    var node = wrapNode(__createTextNode(String(data)));
    ownerDocuments.set(node, this);
    return node;
  };
  Document.prototype.createComment = function(data) {
    var node = wrapNode(__createComment(String(data)));
    ownerDocuments.set(node, this);
    return node;
  };
  Document.prototype.createProcessingInstruction = function(target, data) {
    target = String(target);
    validateName(target);
    data = String(data);
    if (data.indexOf('?>') >= 0) {
      throw new DOMException("data contains '?>'", "InvalidCharacterError");
    }
    var node = wrapNode(__createProcessingInstruction(target, data));
    ownerDocuments.set(node, this);
    return node;
  };
  Document.prototype.createCDATASection = function(data) {
    if (isHtmlDocument(this)) {
      throw new DOMException("createCDATASection is not available on an HTML document.", "NotSupportedError");
    }
    data = String(data);
    if (data.indexOf(']]>') >= 0) {
      throw new DOMException("data contains ']]>'", "InvalidCharacterError");
    }
    var node = wrapNode(__createCDATASection(data));
    ownerDocuments.set(node, this);
    return node;
  };
  Document.prototype.createAttribute = function(local) {
    local = String(local); validateAttributeName(local);
    if (isHtmlDocument(this)) local = asciiLower(local);
    return createAttr(this, null, null, local, '');
  };
  Document.prototype.createAttributeNS = function(ns, qname) {
    ns = nsArg(ns) || null;
    qname = String(qname); validateNS(ns, qname, true);
    var cut = qname.indexOf(':');
    var prefix = cut === -1 ? null : qname.slice(0, cut);
    var local = cut === -1 ? qname : qname.slice(cut + 1);
    return createAttr(this, ns, prefix, local, '');
  };
  Document.prototype.createDocumentFragment = function() {
    var node = wrapNode(__createFragment());
    ownerDocuments.set(node, this);
    return node;
  };
  Document.prototype.createRange = function() {
    var range = new Range();
    setBothBP(range, this, 0, this, 0);
    return range;
  };
  Document.prototype.getSelection = function() { return getSelection(); };
  Document.prototype.importNode = function(node, options) {
    if (!node || node.nodeType === undefined) {
      throw new TypeError('importNode requires a node');
    }
    if (node.nodeType === 9) {
      throw new DOMException("Cannot import a document node.", "NotSupportedError");
    }
    if (isShadowRoot(node)) throw new DOMException("Cannot import a shadow root.", "NotSupportedError");
    var deep = options === null || !!options, registry = registryOfDocument(this);
    if (idlIsObject(options)) {
      var given = options.customElementRegistry;
      deep = !options.selfOnly;
      if (given !== undefined) registry = givenRegistry(given, this);
    }
    return cloneNodeInto(node, this, deep, copyRule(node, this) + '=' + (registry ? registry.code : ''));
  };
  Document.prototype.adoptNode = function(node) {
    ensureLocalNode(this);
    ensureLocalNode(node);
    if (!node) return node;
    if (node.nodeType === 9) {
      throw new DOMException("Cannot adopt a document node.", "NotSupportedError");
    }
    if (isShadowRoot(node)) throw new DOMException("Cannot adopt a shadow root.", "HierarchyRequestError");
    if (node.nodeType === 11 && hostIncludingParent(node)) return node;
    var move = prepareNodeMove(this, node);
    move.newDoc = this;
    if (!move.snapshot && move.oldDoc !== move.newDoc) move.snapshot = snapshotMovedNodes(node);
    var attrElement = node.nodeType === 2 && attrOwner(node);
    if (attrElement) removeAttrNode(attrElement, node);
    if (move.oldParent) moRemoveChild(move.oldParent.__ref, node.__ref);
    if (move.crossArena) {
      moFlush();
      domAgentDispatch('adopt', this.__ref, node.__ref);
    }
    if (move.oldDoc !== move.newDoc) {
      setOwnerDocumentSnapshot(move.snapshot, move.newDoc);
      for (var i = 0; i < move.roots.length; i++) rehomeTemplateOwners(move.roots[i]);
      recordAdoptedRoots(move);
    }
    return node;
  };
  var creatableEvents = { __proto__: null, htmlevents: 'Event', events: 'Event', svgevents: 'Event',
    mouseevents: 'MouseEvent', uievents: 'UIEvent' };
  ['BeforeUnloadEvent', 'CompositionEvent', 'CustomEvent', 'DeviceMotionEvent', 'DeviceOrientationEvent',
    'DragEvent', 'Event', 'FocusEvent', 'HashChangeEvent', 'KeyboardEvent', 'MessageEvent', 'MouseEvent',
    'StorageEvent', 'TextEvent', 'TouchEvent', 'UIEvent'].forEach(function(name) {
    creatableEvents[name.toLowerCase()] = name;
  });
  Document.prototype.createEvent = function(name) {
    if (arguments.length < 1) throw new TypeError('createEvent needs 1 argument');
    name = `${name}`;
    var known = creatableEvents[asciiLower(name)];
    var isKnown = known !== undefined && eventCore.has(known);
    if (!isKnown || (known === 'TouchEvent' && !('ontouchstart' in this))) {
      throw new DOMException("createEvent doesn't know '" + name + "'.", "NotSupportedError");
    }
    var event = eventCore.make(known, '', undefined, false);
    eventCore.find(event).isReady = false;
    return event;
  };
  var nativeElementFromPoint = globalThis.__geomElementFromPoint;
  var nativeElementsFromPoint = globalThis.__geomElementsFromPoint;
  delete globalThis.__geomElementFromPoint;
  delete globalThis.__geomElementsFromPoint;
  function pointCoordinate(value) {
    var number = +value;
    if (number !== number || number === Infinity || number === -Infinity) throw new TypeError('Point coordinates must be finite');
    return number;
  }
  function documentPointHits(doc, x, y, argc, all) {
    var ref = privateGet(formRefs, doc);
    if (!ref || +formNodeType(ref) !== 9) throw new TypeError('Illegal invocation');
    if (argc < 2) throw new TypeError('Two point coordinates are required');
    x = pointCoordinate(x);
    y = pointCoordinate(y);
    if (!all) return wrapNode(nativeElementFromPoint(ref, x, y));
    var hits = [];
    nativeElementsFromPoint(ref, x, y, function(nodeRef) {
      hits.push(wrapNode(nodeRef));
    });
    return hits;
  }
  Document.prototype.elementFromPoint = function(x, y) {
    return documentPointHits(this, x, y, arguments.length, false);
  };
  Document.prototype.elementsFromPoint = function(x, y) {
    return documentPointHits(this, x, y, arguments.length, true);
  };
  Document.prototype.getElementById = function(id) { return wrapNode(__getElementById(this.__ref, String(id))); };
  Document.prototype.getElementsByTagName = getElementsByTagName;
  Document.prototype.getElementsByTagNameNS = makeGetElementsByTagNameNS(9);
  Document.prototype.getElementsByClassName = getElementsByClassName;
  Document.prototype.querySelector = querySelector;
  Document.prototype.querySelectorAll = querySelectorAll;
  function xpathMutationVersion(doc) { return __xpathMutationCursor(doc.__ref); }
  var xpathResults = globalThis.__agentTimers.domXPathResults;
  function xpathResultSlot(result) {
    var slot = privateGet(xpathResults, result);
    if (!slot) throw new TypeError('Illegal XPathResult receiver');
    return slot;
  }
  function xpathResultNodes(value) { return value.kind === 'nodes' ? value.nodes : []; }
  function firstXPathNode(nodes) { return nodes.length ? nodes[0] : null; }
  function xpathStringValue(value) {
    if (value.kind === 'nodes') {
      var node = firstXPathNode(xpathResultNodes(value));
      return node ? node.textContent : '';
    }
    return String(value.value);
  }
  function xpathNumberValue(value) {
    if (value.kind === 'boolean') return value.value === 'true' ? 1 : 0;
    return Number(xpathStringValue(value));
  }
  function xpathBooleanValue(value) {
    if (value.kind === 'nodes') return xpathResultNodes(value).length > 0;
    if (value.kind === 'number') {
      var n = Number(value.value);
      return n !== 0 && n === n;
    }
    if (value.kind === 'string') return value.value.length > 0;
    return value.value === 'true';
  }
  function XPathResult(resultType, value, doc) {
    var nodes = xpathResultNodes(value);
    privateSet(xpathResults, this, {
      type: resultType, nodes: nodes, cursor: 0,
      document: doc, version: xpathMutationVersion(doc)
    });
    this.resultType = resultType;
    this.booleanValue = false;
    this.numberValue = 0;
    this.stringValue = '';
    this.singleNodeValue = null;
    this.snapshotLength = nodes.length;
    if (nodes.length) this.singleNodeValue = nodes[0];
    if (resultType === XPathResult.BOOLEAN_TYPE) {
      this.booleanValue = xpathBooleanValue(value);
    } else if (resultType === XPathResult.NUMBER_TYPE) {
      this.numberValue = xpathNumberValue(value);
    } else if (resultType === XPathResult.STRING_TYPE) {
      this.stringValue = xpathStringValue(value);
    }
  }
  XPathResult.ANY_TYPE = 0;
  XPathResult.NUMBER_TYPE = 1;
  XPathResult.STRING_TYPE = 2;
  XPathResult.BOOLEAN_TYPE = 3;
  XPathResult.UNORDERED_NODE_ITERATOR_TYPE = 4;
  XPathResult.ORDERED_NODE_ITERATOR_TYPE = 5;
  XPathResult.UNORDERED_NODE_SNAPSHOT_TYPE = 6;
  XPathResult.ORDERED_NODE_SNAPSHOT_TYPE = 7;
  XPathResult.ANY_UNORDERED_NODE_TYPE = 8;
  XPathResult.FIRST_ORDERED_NODE_TYPE = 9;
  for (var xk in XPathResult) {
    if (Object.prototype.hasOwnProperty.call(XPathResult, xk)) {
      XPathResult.prototype[xk] = XPathResult[xk];
    }
  }
  function xpathIteratorInvalidated(slot) {
    return (slot.type === XPathResult.UNORDERED_NODE_ITERATOR_TYPE ||
            slot.type === XPathResult.ORDERED_NODE_ITERATOR_TYPE) &&
           __xpathIteratorInvalidated(slot.document.__ref, slot.version) === 'true';
  }
  Object.defineProperty(XPathResult.prototype, 'invalidIteratorState', {
    configurable: true,
    get: function() {
      return xpathIteratorInvalidated(xpathResultSlot(this));
    }
  });
  XPathResult.prototype.iterateNext = function() {
    var slot = xpathResultSlot(this);
    if (xpathIteratorInvalidated(slot)) {
      throw new DOMException('The document changed after XPath evaluation.', 'InvalidStateError');
    }
    return slot.cursor < slot.nodes.length ? slot.nodes[slot.cursor++] : null;
  };
  XPathResult.prototype.snapshotItem = function(i) {
    var slot = xpathResultSlot(this);
    i = i >>> 0;
    return i < slot.nodes.length ? slot.nodes[i] : null;
  };
  globalThis.XPathResult = XPathResult;
  function parseXPathRecord(record, nodes) {
    var s = String(record);
    var cut = s.indexOf('\n');
    var kind = cut < 0 ? s : s.slice(0, cut);
    var value = cut < 0 ? '' : s.slice(cut + 1);
    if (kind === 'error') throw new DOMException(value, 'SyntaxError');
    return { kind: kind, value: value, nodes: nodes };
  }
  function xpathContextInfo(context) {
    var ref = privateGet(formRefs, context);
    var attrRef = ref && +formNodeType(ref) === 2 ? ref : null;
    var owner = attrRef ? wrapNode(__attributeOwner(attrRef)) : context;
    var doc = privateHas(documentMetadata, context) ? context : ownerDocumentOf(context);
    if (!doc || !privateHas(documentMetadata, doc)) {
      throw new DOMException('Document.evaluate requires a context node', 'NotSupportedError');
    }
    return { attrRef: attrRef, owner: owner, doc: doc };
  }
  Document.prototype.evaluate = function(expression, contextNode, namespaceResolver, resultType, result) {
    var context = contextNode == null ? this : contextNode;
    var requested = resultType == null ? XPathResult.ANY_TYPE : (resultType >>> 0);
    if (requested > XPathResult.FIRST_ORDERED_NODE_TYPE) {
      throw new DOMException('Unsupported XPathResult type', 'NotSupportedError');
    }
    var state = xpathContextInfo(context);
    var nodes = [];
    var resolvePrefix = function(prefix) {
      if (prefix === 'xml') return 'http://www.w3.org/XML/1998/namespace';
      if (namespaceResolver == null) return '';
      var uri;
      if (typeof namespaceResolver === 'function') uri = namespaceResolver(prefix);
      else if (typeof namespaceResolver.lookupNamespaceURI === 'function') {
        uri = namespaceResolver.lookupNamespaceURI(prefix);
      } else throw new TypeError('XPath namespace resolver is not callable');
      return uri == null ? '' : String(uri);
    };
    var append = function(kind, reference, ns, local) {
      if (kind === 'detached-attr') nodes.push(context);
      else if (kind === 'attr') nodes.push(attrFor(wrapNode(reference), ns, local));
      else nodes.push(wrapNode(reference));
    };
    var contextState = function(field) {
      if (field === 'ref' || field === 'html') state = xpathContextInfo(context);
      if (field === 'ref') return state.owner ? privateGet(formRefs, state.owner) : null;
      if (field === 'kind') return state.attrRef ? (state.owner ? 'attr' : 'detached-attr') : 'node';
      if (field === 'ns') return state.attrRef ? (formNamespace(state.attrRef) || '') : '';
      if (field === 'prefix') return state.attrRef ? (__prefix(state.attrRef) || '') : '';
      if (field === 'local') return state.attrRef ? __localName(state.attrRef) : '';
      if (field === 'value') return state.attrRef ? __nodeValue(state.attrRef) : '';
      if (field === 'html') return String(isHtmlDocument(state.doc));
      return '';
    };
    var record = __xpathEvaluate(String(expression), contextState, resolvePrefix, append);
    var parsed = parseXPathRecord(record, nodes);
    var actual = requested;
    if (requested === XPathResult.ANY_TYPE) {
      actual = parsed.kind === 'number' ? XPathResult.NUMBER_TYPE
        : parsed.kind === 'string' ? XPathResult.STRING_TYPE
        : parsed.kind === 'boolean' ? XPathResult.BOOLEAN_TYPE
        : XPathResult.ORDERED_NODE_ITERATOR_TYPE;
    }
    if (actual >= XPathResult.UNORDERED_NODE_ITERATOR_TYPE && parsed.kind !== 'nodes') {
      throw new DOMException('XPath expression did not return a node set', 'TypeError');
    }
    return new XPathResult(actual, parsed, xpathContextInfo(context).doc);
  };
  installMixin(Document.prototype, parentNodeMixin);
  for (var docPnI = 0; docPnI < 4; docPnI++) {
    var docPnName = ['children', 'firstElementChild', 'lastElementChild', 'childElementCount'][docPnI];
    var docPnDesc = Object.getOwnPropertyDescriptor(Element.prototype, docPnName);
    if (docPnDesc && !Object.getOwnPropertyDescriptor(Document.prototype, docPnName))
      Object.defineProperty(Document.prototype, docPnName, docPnDesc);
  }
  DocumentFragment.prototype.querySelector = querySelector;
  DocumentFragment.prototype.querySelectorAll = querySelectorAll;
  DocumentFragment.prototype.getElementById = function(id) { return wrapNode(__getElementById(this.__ref, String(id))); };
  Object.defineProperty(Document.prototype, 'doctype', {
    configurable: true, get: function() { return wrapNode(__documentDoctype(this.__ref)); }
  });
  Object.defineProperty(Document.prototype, 'documentElement', {
    configurable: true, get: function() { return wrapNode(__documentElement(this.__ref)); }
  });
  Object.defineProperty(Document.prototype, 'body', {
    configurable: true,
    get: function() { return wrapNode(__documentBody(this.__ref)); },
    set: function(v) {
      var old = this.body;
      if (old) { old.parentNode.replaceChild(v, old); }
      else { var root = this.documentElement; if (root) root.appendChild(v); }
    }
  });
  Object.defineProperty(Document.prototype, 'head', {
    configurable: true, get: function() { return wrapNode(__documentHead(this.__ref)); }
  });
  Object.defineProperty(Document.prototype, 'implementation', {
    configurable: true,
    get: function() {
      var self = this;
      return {
        hasFeature: function() { return true; },
        createDocumentType: function(name, pub, sys) {
          name = String(name);
          if (/[\0\t\n\f\r >]/.test(name)) {
            throw new DOMException("The string '" + name + "' is not a valid doctype name.", 'InvalidCharacterError');
          }
          var d = wrapNode(__createDoctype(name, pub === undefined ? '' : String(pub),
                                           sys === undefined ? '' : String(sys)));
          ownerDocuments.set(d, self);
          return d;
        },
        createHTMLDocument: function(title) {
          var doc = newDocument('html', 'text/html');
          var html = doc.createElement('html'); doc.appendChild(html);
          var head = doc.createElement('head'); html.appendChild(head);
          if (title !== undefined) { var t = doc.createElement('title'); t.textContent = String(title); head.appendChild(t); }
          html.appendChild(doc.createElement('body'));
          return doc;
        },
        createDocument: function(ns, qname, doctype) {
          ns = nsArg(ns);
          var type = ns === XHTML_NS ? 'application/xhtml+xml' : ns === SVG_NS ? 'image/svg+xml' : 'application/xml';
          var doc = newDocument('xml', type);
          if (doctype) doc.appendChild(doctype);
          if (qname) { doc.appendChild(doc.createElementNS(ns, String(qname))); }
          return doc;
        }
      };
    }
  });
  function documentTitleElement(doc, root) {
    if (root && root.namespaceURI === SVG_NS && root.localName === 'svg') {
      for (var child = root.firstElementChild; child; child = child.nextElementSibling) {
        if (child.namespaceURI === SVG_NS && child.localName === 'title') return child;
      }
      return null;
    }
    return doc.getElementsByTagNameNS(XHTML_NS, 'title').item(0);
  }
  Object.defineProperty(Document.prototype, 'title', {
    configurable: true,
    get: function() {
      var title = documentTitleElement(this, this.documentElement), value = '';
      if (title) for (var child = title.firstChild; child; child = child.nextSibling) {
        if (child.nodeType === 3 || child.nodeType === 4) value += child.data;
      }
      return value.replace(/[ \t\n\f\r]+/g, ' ').replace(/^ | $/g, '');
    },
    set: function(v) {
      var root = this.documentElement;
      if (!root) return;
      var title = documentTitleElement(this, root);
      if (root.namespaceURI === SVG_NS && root.localName === 'svg') {
        if (!title) {
          title = this.createElementNS(SVG_NS, 'title');
          root.insertBefore(title, root.firstChild);
        }
      } else if (root.namespaceURI === XHTML_NS) {
        if (!title) {
          var head = this.head;
          if (!head) return;
          title = this.createElementNS(XHTML_NS, 'title');
          head.appendChild(title);
        }
      } else {
        return;
      }
      title.textContent = String(v);
    }
  });
  Object.defineProperty(Document.prototype, 'dir', {
    configurable: true,
    get: function() { var r = this.documentElement; return r ? r.dir : ''; },
    set: function(v) { var r = this.documentElement; if (r) r.dir = v; }
  });
  ['characterSet', 'charset', 'inputEncoding'].forEach(function(name) {
    Object.defineProperty(Document.prototype, name, {
      configurable: true, get: function() { return __documentEncodingName(this.__ref); }
    });
  });
  Object.defineProperty(Document.prototype, 'compatMode', {
    configurable: true, get: function() { return __documentCompatMode(this.__ref); }
  });
  Object.defineProperty(Document.prototype, 'readyState', {
    configurable: true, get: function() {
      var platform = documentPlatformFor(this);
      return platform ? platform.readReadyState() : 'complete';
    }
  });

  globalThis.Node = Node;
  globalThis.Element = Element;
  globalThis.Document = Document;
  function makeHtmlInterfaceConstructor(name, parent, htmlConstructor) {
    var Ctor = class extends parent {
      constructor() {
        if (new.target === Ctor || !htmlConstructor) throw new TypeError('Illegal constructor');
        return createElementForHtmlConstructor(Ctor, name, new.target);
      }
    };
    try { Object.defineProperty(Ctor, 'name', { configurable: true, value: name }); } catch (_) {}
    return Ctor;
  }

  function formOwner(control) {
    return wrapNode(nativeFormOwner(applyDOMBrand(gcWeakMapGet, formRefs, [control]))) || null;
  }
  function formControlError(error) {
    if (error === 'TypeError') throw new TypeError('Illegal invocation');
    if (error) throw new DOMException('This operation is not supported by this input type.', error);
  }
  function formUnsignedLong(value) {
    value = Number(value);
    if (!isFinite(value) || value === 0) return 0;
    return (value < 0 ? Math.ceil(value) : Math.floor(value)) >>> 0;
  }
  function formSelection(control, start, end, direction) {
    var oldStart = control.selectionStart, oldEnd = control.selectionEnd, oldDirection = control.selectionDirection;
    formControlError(__formControlSelect(control.__ref, String(formUnsignedLong(start)), String(formUnsignedLong(end)), String(direction)));
    if (oldStart !== control.selectionStart || oldEnd !== control.selectionEnd || oldDirection !== control.selectionDirection) {
      queueTask(function() {
        eventTask(function() { fireAt(control, 'Event', 'select', { __proto__: null, bubbles: true }); });
      });
    }
  }
  var nativeValidityGet = globalThis.__formControlValidityGet;
  var nativeQueueValidationReport = globalThis.__queueValidationReport;
  var nativeControlGet = globalThis.__formControlGet;
  var nativeSetCustomValidity = globalThis.__setCustomValidity;
  var nativeControlEach = globalThis.__formControlEach;
  var nativeInternals = globalThis.__internals;
  delete globalThis.__internals;
  var nativeControlListCount = globalThis.__formControlListCount;
  var nativeControlListItem = globalThis.__formControlListItem;
  var formToString = String;
  var formNodeHas = WeakSet.prototype.has;
  delete globalThis.__formControlValidityGet;
  delete globalThis.__queueValidationReport;
  delete globalThis.__setCustomValidity;
  delete globalThis.__formControlListCount;
  delete globalThis.__formControlListItem;
  function validationControlRef(control, kind) {
    if (!applyDOMBrand(formNodeHas, domNodes, [control])) throw new formTypeError('Illegal invocation');
    var ref = applyDOMBrand(gcWeakMapGet, formRefs, [control]);
    if (kind !== undefined && nativeControlGet(ref, 'kind') !== kind) throw new formTypeError('Illegal invocation');
    if (nativeValidityGet(ref, 'valid') === null) throw new formTypeError('Illegal invocation');
    return ref;
  }
  function formInterfaceRef(control, kind) {
    if (!applyDOMBrand(formNodeHas, domNodes, [control]) || nativeControlGet(applyDOMBrand(gcWeakMapGet, formRefs, [control]), 'kind') !== kind) {
      throw new formTypeError('Illegal invocation');
    }
    return applyDOMBrand(gcWeakMapGet, formRefs, [control]);
  }
  function readValidityFlag(control, key) {
    return nativeValidityGet(validationControlRef(control), key) === 'true';
  }
  function ValidityState() { throw new TypeError('Illegal constructor'); }
  setClassString(ValidityState.prototype, 'ValidityState');
  ['valueMissing', 'typeMismatch', 'patternMismatch', 'tooLong', 'tooShort',
   'rangeUnderflow', 'rangeOverflow', 'stepMismatch', 'badInput', 'customError', 'valid'].forEach(function(key) {
    gcDefineProperty(ValidityState.prototype, key, { configurable: true, enumerable: true,
      get: function() {
        var control = applyDOMBrand(gcWeakMapGet, formValidityOwners, [this]);
        if (!control) throw new TypeError('Illegal invocation');
        return readValidityFlag(control, key);
      }
    });
  });
  var validityStatePrototype = ValidityState.prototype;
  globalThis.ValidityState = ValidityState;
  function validityObject(control, kind) {
    validationControlRef(control, kind);
    var object = applyDOMBrand(gcWeakMapGet, formValidityObjects, [control]);
    if (object) return object;
    var creator = applyDOMBrand(gcWeakMapGet, formValidityCreators, [control]);
    return applyDOMBrand(creator, undefined, [control]);
  }
  function validityObjectLocal(control) {
    validationControlRef(control);
    var object = applyDOMBrand(gcWeakMapGet, formValidityObjects, [control]);
    if (object) return object;
    object = domObjectCreate(validityStatePrototype);
    applyDOMBrand(gcWeakMapSet, formValidityOwners, [object, control]);
    applyDOMBrand(gcWeakMapSet, formValidityObjects, [control, object]);
    return object;
  }
  function invalidControl(control) {
    return readValidityFlag(control, 'willValidate') && !readValidityFlag(control, 'valid');
  }
  function fireInvalid(control) {
    var creator = applyDOMBrand(gcWeakMapGet, formInvalidEventCreators, [control]);
    if (!creator) throw new TypeError('Invalid validation target');
    return applyDOMBrand(creator, undefined, [control]);
  }
  function fireInvalidLocal(control) {
    return fireAt(control, 'Event', 'invalid', { __proto__: null, cancelable: true });
  }
  function nativeControlList(control, kind) {
    var result = [], count = 0;
    nativeControlEach(applyDOMBrand(gcWeakMapGet, formRefs, [control]), kind, function(ref) {
      gcDefineProperty(result, count++, { __proto__: null, value: wrapNode(ref), writable: true, enumerable: true, configurable: true });
    });
    return result;
  }
  function validateControl(control, report, kind) {
    var ref = validationControlRef(control, kind);
    if (!invalidControl(control)) return true;
    var message = report ? nativeValidityGet(ref, 'validationMessage') : '';
    var unhandled = fireInvalid(control);
    if (report && unhandled) nativeQueueValidationReport(ref, message);
    return false;
  }
  function installValidationMembers(proto, kind) {
    gcDefineProperty(proto, 'willValidate', { configurable: true, enumerable: true,
      get: function() { return nativeValidityGet(validationControlRef(this, kind), 'willValidate') === 'true'; }
    });
    gcDefineProperty(proto, 'validity', { configurable: true, enumerable: true,
      get: function() { return validityObject(this, kind); }
    });
    gcDefineProperty(proto, 'validationMessage', { configurable: true, enumerable: true,
      get: function() { return nativeValidityGet(validationControlRef(this, kind), 'validationMessage'); }
    });
    proto.setCustomValidity = function(message) {
      if (arguments.length === 0) throw new TypeError('setCustomValidity requires a message');
      var ref = validationControlRef(this, kind);
      if (typeof message === 'symbol') throw new TypeError('Cannot convert a Symbol to a DOMString');
      formControlError(nativeSetCustomValidity(ref, formToString(message)));
    };
    proto.checkValidity = function() { return validateControl(this, false, kind); };
    proto.reportValidity = function() { return validateControl(this, true, kind); };
  }
  function installTextControlMembers(proto, kind) {
    Object.defineProperty(proto, 'form', { configurable: true, enumerable: true, get: function() { formInterfaceRef(this, kind); return formOwner(this); } });
    ['selectionStart', 'selectionEnd', 'selectionDirection'].forEach(function(key) {
      Object.defineProperty(proto, key, { configurable: true, enumerable: true,
        get: function() { var value = __formControlGet(this.__ref, key); return value === null || key === 'selectionDirection' ? value : Number(value); },
        set: function(value) {
          var start = this.selectionStart, end = this.selectionEnd, direction = this.selectionDirection;
          if (key === 'selectionStart') { start = formUnsignedLong(value); if (end < start) end = start; }
          else if (key === 'selectionEnd') end = formUnsignedLong(value);
          else direction = String(value);
          formSelection(this, start, end, direction);
        }
      });
    });
    proto.setSelectionRange = function(start, end, direction) {
      if (arguments.length < 2) throw new TypeError('setSelectionRange requires two arguments');
      formSelection(this, start, end, direction === undefined ? 'none' : String(direction));
    };
    proto.select = function() {
      if (this.selectionStart === null) return;
      formSelection(this, 0, this.value.length, 'none');
    };
    proto.setRangeText = function(replacement, start, end, mode) {
      if (arguments.length === 0) throw new TypeError('setRangeText requires a replacement');
      if (this.selectionStart === null) throw new DOMException('Unsupported control type', 'InvalidStateError');
      var original = this.value, oldStart = this.selectionStart, oldEnd = this.selectionEnd;
      replacement = String(replacement);
      if (arguments.length === 1) { start = oldStart; end = oldEnd; }
      else { if (arguments.length < 3) throw new TypeError('Both range offsets are required'); start = formUnsignedLong(start); end = formUnsignedLong(end); }
      mode = mode === undefined ? 'preserve' : String(mode);
      if (['select','start','end','preserve'].indexOf(mode) < 0) throw new TypeError('Invalid SelectionMode');
      if (start > end) throw new DOMException('Start is greater than end', 'IndexSizeError');
      start = Math.min(start, original.length); end = Math.min(end, original.length);
      this.value = original.slice(0, start) + replacement + original.slice(end);
      var newEnd = start + replacement.length;
      if (mode === 'select') formSelection(this, start, newEnd, 'none');
      else if (mode === 'start') formSelection(this, start, start, 'none');
      else if (mode === 'end') formSelection(this, newEnd, newEnd, 'none');
      else {
        var delta = replacement.length - (end - start);
        if (oldStart > end) oldStart += delta; else if (oldStart > start) oldStart = start;
        if (oldEnd > end) oldEnd += delta; else if (oldEnd > start) oldEnd = newEnd;
        formSelection(this, oldStart, oldEnd, 'none');
      }
    };
  }

  function toUSVString(value) {
    if (typeof value === 'symbol') throw new TypeError('Cannot convert a Symbol to a string');
    return String(value).replace(/[\uD800-\uDBFF][\uDC00-\uDFFF]|[\uD800-\uDFFF]/g,
      function(pair) { return pair.length === 2 ? pair : '\uFFFD'; });
  }

  function installHyperlinkMembers(proto, tag) {
    function checkReceiver(element) {
      if (!privateSetHas(domNodes, element) || element.namespaceURI !== XHTML_NS || element.localName !== tag) {
        throw new TypeError('Illegal invocation');
      }
    }
    function components(element, href) {
      if (href === null) return null;
      var doc = ownerDocumentOf(element);
      var base = readNodeBase(doc, 'urlResolution');
      var parsed = __parseDocumentUrl(doc.__ref, href, base, 'components');
      return parsed ? JSON.parse(parsed) : null;
    }
    function href() {
      checkReceiver(this);
      var input = this.getAttribute('href');
      var parsed = components(this, input);
      return parsed ? parsed.href : input === null ? '' : toUSVString(input);
    }
    gcDefineProperty(proto, 'href', { configurable: true, enumerable: true,
      get: href,
      set: function(value) { checkReceiver(this); setContentAttribute(this, 'href', toUSVString(value)); }
    });
    proto.toString = function() { return href.call(this); };
    ['origin', 'protocol', 'username', 'password', 'host', 'hostname', 'port', 'pathname', 'search', 'hash'].forEach(function(name) {
      var descriptor = { configurable: true, enumerable: true,
        get: function() {
          checkReceiver(this);
          var parsed = components(this, this.getAttribute('href'));
          return parsed ? parsed[name] : name === 'protocol' ? ':' : '';
        }
      };
      if (name !== 'origin') descriptor.set = function(value) {
        checkReceiver(this);
        var text = toUSVString(value);
        var parsed = components(this, this.getAttribute('href'));
        if (!parsed) return;
        var href = __setHyperlinkUrlComponent(parsed.href, name, text);
        if (href) setContentAttribute(this, 'href', href);
      };
      gcDefineProperty(proto, name, descriptor);
    });
  }

  function installHtmlInterfaceMembers(name, proto) {
    if (name === 'HTMLAnchorElement' || name === 'HTMLAreaElement') {
      installHyperlinkMembers(proto, name === 'HTMLAnchorElement' ? 'a' : 'area');
      return;
    }
    if (['HTMLInputElement', 'HTMLTextAreaElement', 'HTMLSelectElement', 'HTMLButtonElement',
         'HTMLFieldSetElement', 'HTMLOutputElement', 'HTMLObjectElement'].indexOf(name) >= 0) {
      var validationKind = { HTMLInputElement: 'input', HTMLTextAreaElement: 'textarea',
        HTMLSelectElement: 'select', HTMLButtonElement: 'button', HTMLFieldSetElement: 'fieldset',
        HTMLOutputElement: 'output', HTMLObjectElement: 'object' }[name];
      installValidationMembers(proto, validationKind);
      if (name !== 'HTMLInputElement' && name !== 'HTMLTextAreaElement') {
        gcDefineProperty(proto, 'form', { configurable: true, enumerable: true,
          get: function() { formInterfaceRef(this, validationKind); return formOwner(this); }
        });
      }
    }
    if (name === 'HTMLInputElement' || name === 'HTMLTextAreaElement') {
      installTextControlMembers(proto, name === 'HTMLInputElement' ? 'input' : 'textarea');
      if (name === 'HTMLTextAreaElement') {
        Object.defineProperty(proto, 'textLength', { configurable: true, enumerable: true, get: function() { return this.value.length; } });
      }
      return;
    }
    if (name === 'HTMLFormElement') {
      function checkForm(form) {
        formInterfaceRef(form, 'form');
      }
      function validateForm(form, report) {
        checkForm(form);
        var controls = nativeControlList(form, 'form'), invalid = [], unhandled = [];
        for (var i = 0; i < controls.length; i++) {
          if (invalidControl(controls[i])) {
            var ref = applyDOMBrand(gcWeakMapGet, formRefs, [controls[i]]);
            invalid.push({ ref: ref, control: controls[i],
              message: report ? nativeValidityGet(ref, 'validationMessage') : '' });
          }
        }
        for (var j = 0; j < invalid.length; j++) {
          if (fireInvalid(invalid[j].control)) unhandled.push(invalid[j]);
        }
        if (report && unhandled.length) {
          var first = unhandled[0];
          nativeQueueValidationReport(first.ref, first.message);
        }
        return invalid.length === 0;
      }
      privateValidateForm = function(form) { return validateForm(form, true); };
      proto.checkValidity = function() { return validateForm(this, false); };
      proto.reportValidity = function() { return validateForm(this, true); };
      var resetting = new WeakSet(), endReset = WeakSet.prototype.delete;
      var resetControl = globalThis.__resetFormControl;
      proto.reset = function() {
        checkForm(this);
        if (privateSetHas(resetting, this)) return;
        applyDOMBrand(addDOMNode, resetting, [this]);
        try {
          if (!fireAt(this, 'Event', 'reset', { __proto__: null, bubbles: true, cancelable: true })) return;
          var controls = nativeControlList(this, 'form');
          for (var i = 0; i < controls.length; i++) {
            var control = privateElementRef(controls[i]), reset = controlResets[__localName(control)];
            if (reset) reset(controls[i]);
            else resetControl(control);
            ceEnqueueCallback(controls[i], 'formResetCallback', []);
          }
        } finally { applyDOMBrand(endReset, resetting, [this]); }
      };
      return;
    }
    if (name === 'HTMLSelectElement') {
      gcDefineProperty(proto, 'value', { configurable: true, enumerable: true,
        get: function() { return nativeControlGet(formInterfaceRef(this, 'select'), 'value') || ''; },
        set: function(value) { formControlError(__formControlSet(formInterfaceRef(this, 'select'), 'value', String(value))); }
      });
      gcDefineProperty(proto, 'selectedIndex', { configurable: true, enumerable: true,
        get: function() { return Number(nativeControlGet(formInterfaceRef(this, 'select'), 'selectedIndex')); },
        set: function(value) { formControlError(__formControlSet(formInterfaceRef(this, 'select'), 'selectedIndex', String(Number(value) >> 0))); }
      });
      gcDefineProperty(proto, 'options', { configurable: true, enumerable: true,
        get: function() {
          var select = this;
          formInterfaceRef(select, 'select');
          return makeHtmlCollection(function() { return nativeControlList(select, 'select'); });
        }
      });
      gcDefineProperty(proto, 'length', { configurable: true, enumerable: true,
        get: function() { formInterfaceRef(this, 'select'); return nativeControlList(this, 'select').length; }
      });
      proto.item = function(index) { return this.options.item(index); };
      proto.namedItem = function(name) { return this.options.namedItem(String(name)); };
      proto.add = function(element, before) {
        formInterfaceRef(this, 'select');
        requireNode(element, 'select.add');
        if (element.namespaceURI !== XHTML_NS || ['option', 'optgroup'].indexOf(element.localName) < 0) {
          throw new TypeError('Expected an option or optgroup');
        }
        if (before !== undefined && before !== null && typeof before !== 'object') {
          before = this.options.item(Number(before) >> 0);
        }
        if (before === undefined) before = null;
        if (before !== null && !this.contains(before)) throw new DOMException('The reference option is not in this select', 'NotFoundError');
        (before ? before.parentNode : this).insertBefore(element, before);
      };
      proto.remove = function(index) {
        formInterfaceRef(this, 'select');
        if (arguments.length === 0) {
          if (this.parentNode) this.parentNode.removeChild(this);
        } else {
          var option = this.options.item(Number(index) >> 0);
          if (option && option.parentNode) option.parentNode.removeChild(option);
        }
      };
      return;
    }
    if (name === 'HTMLOptionElement') {
      gcDefineProperty(proto, 'label', { configurable: true, enumerable: true,
        get: function() {
          var ref = formInterfaceRef(this, 'option');
          var label = this.getAttributeNS(null, 'label');
          return label === null ? nativeControlGet(ref, 'optionText') : label;
        },
        set: function(value) {
          formInterfaceRef(this, 'option');
          if (typeof value === 'symbol') throw new TypeError('Cannot convert a Symbol to a DOMString');
          this.setAttributeNS(null, 'label', String(value));
        }
      });
      gcDefineProperty(proto, 'selected', { configurable: true, enumerable: true,
        get: function() { return nativeControlGet(formInterfaceRef(this, 'option'), 'selected') === 'true'; },
        set: function(value) { formControlError(__formControlSet(formInterfaceRef(this, 'option'), 'selected', String(!!value))); }
      });
      gcDefineProperty(proto, 'value', { configurable: true, enumerable: true,
        get: function() { return nativeControlGet(formInterfaceRef(this, 'option'), 'optionValue'); },
        set: function(value) { setContentAttribute(this, 'value', String(value)); }
      });
      gcDefineProperty(proto, 'text', { configurable: true, enumerable: true,
        get: function() { return nativeControlGet(formInterfaceRef(this, 'option'), 'optionText'); },
        set: function(value) { formInterfaceRef(this, 'option'); this.textContent = String(value); }
      });
      return;
    }
    if (name === 'HTMLIFrameElement') {
      Object.defineProperty(proto, 'referrerPolicy', {
        configurable: true, enumerable: true,
        get: function() {
          var value = (this.getAttribute('referrerpolicy') || '').toLowerCase();
          return ['', 'no-referrer', 'no-referrer-when-downgrade', 'same-origin', 'origin', 'strict-origin', 'origin-when-cross-origin', 'strict-origin-when-cross-origin', 'unsafe-url'].indexOf(value) < 0 ? '' : value;
        },
        set: function(value) { setContentAttribute(this, 'referrerpolicy', String(value)); }
      });
      Object.defineProperty(proto, 'srcdoc', {
        configurable: true,
        get: function() { return this.getAttribute('srcdoc') || ''; },
        set: function(value) { setContentAttribute(this, 'srcdoc', String(value)); }
      });
      Object.defineProperty(proto, 'contentWindow', {
        configurable: true,
        get: function() { return typeof __frameWindow === 'function' ? __frameWindow(this.__ref) : null; }
      });
      Object.defineProperty(proto, 'contentDocument', {
        configurable: true,
        get: function() {
          var child = this.contentWindow;
          if (!child) return null;
          try { return child.document; }
          catch (error) { if (error && error.name === 'SecurityError') return null; throw error; }
        }
      });
      return;
    }
    if (name === 'HTMLScriptElement') {
      gcDefineProperty(proto, 'async', { configurable: true, enumerable: true,
        get: function() {
          var ref = formInterfaceRef(this, 'script');
          return scriptForcesAsync(ref, '') !== '' || nativeReadContentAttribute(ref, '', 'async') !== null;
        },
        set: function(value) {
          scriptForcesAsync(formInterfaceRef(this, 'script'), 'end');
          if (value) setContentAttribute(this, 'async', '');
          else this.removeAttributeNS(null, 'async');
        }
      });
      gcDefineProperty(proto, 'text', { configurable: true, enumerable: true,
        get: function() {
          formInterfaceRef(this, 'script');
          var text = '', kids = rawChildNodes(this);
          for (var i = 0; i < kids.length; i++) {
            if (kids[i].nodeType === 3 || kids[i].nodeType === 4) text += kids[i].data;
          }
          return text;
        },
        set: function(value) { formInterfaceRef(this, 'script'); this.textContent = String(value); }
      });
      proto.constructor.supports = function(type) {
        if (!arguments.length) throw new TypeError('A script type is required');
        type = String(type);
        return type === 'classic' || type === 'module' || type === 'importmap';
      };
      return;
    }
    if (name !== 'HTMLCanvasElement') return;
    proto.getContext = function(contextType, options = undefined) {
      if (!(this instanceof HTMLCanvasElement)) throw new TypeError('Illegal invocation');
      if (!arguments.length) throw new TypeError('Canvas context identifier required');
      var t = String(contextType);
      if (t === '2d') {
        if (this.__webglContext || !canvas2dBridge.getContext) return null;
        return canvas2dBridge.getContext(this, options);
      }
      if (canvas2dBridge.has && canvas2dBridge.has(this)) return null;
      if (t !== 'webgl' && t !== 'experimental-webgl' && t !== 'webgl2') return null;
      var profile = t === 'webgl2' ? 2 : 1;
      if (this.__webglContext)
        return webglCanvasBridge.profile(this.__webglContext) === profile ? this.__webglContext : null;
      if (typeof globalThis.WebGLRenderingContext !== 'function') return null;
      var create = globalThis.__createWebGLContext;
      if (typeof create !== 'function') return null;
      var w = parseInt(this.getAttribute('width'), 10); if (!(w >= 0)) w = 300;
      var h = parseInt(this.getAttribute('height'), 10); if (!(h >= 0)) h = 150;
      var context = create(w, h, profile, options);
      if (context === null) return null;
      this.__webglContext = context;
      if (webglCanvasBridge.bind) webglCanvasBridge.bind(context, this);
      __noteCanvasContext(this.__ref);
      if (this.__webglContext._externalTextureKey) {
        setContentAttribute(this, 'data-genet-external-texture-key', this.__webglContext._externalTextureKey);
      }
      return this.__webglContext;
    };
  }


  function exposedOnWindow(def) {
    var e = def.exposed || [];
    if (!e.length) return true;
    return e.indexOf('Window') !== -1;
  }

  function setClassString(proto, name) {
    try {
      Object.defineProperty(proto, Symbol.toStringTag, {
        configurable: true, value: name
      });
    } catch (_) {}
  }

  function installNamedConstructor(alias, Ctor, tag) {
    var F = function(a, b, c, d) {
      var el = document.createElement(tag);
      if (alias === 'Image') {
        if (a !== undefined) el.setAttribute('width', String(a));
        if (b !== undefined) el.setAttribute('height', String(b));
      } else if (alias === 'Audio') {
        el.setAttribute('preload', 'auto');
        if (a !== undefined) { el.setAttribute('src', String(a)); }
      } else if (alias === 'Option') {
        if (a !== undefined && a !== '') el.textContent = String(a);
        if (b !== undefined) el.setAttribute('value', String(b));
        if (c) el.setAttribute('selected', '');
        el.selected = !!d;
      }
      return el;
    };
    F.prototype = Ctor.prototype;
    try { Object.defineProperty(F, 'name', { configurable: true, value: alias }); } catch (_) {}
    globalThis[alias] = F;
  }

  function installHtmlInterfaceTable() {
    var table = globalThis.__genetHtmlInterfaceTable || [];
    for (var i = 0; i < table.length; i++) {
      var def = table[i];
      if (!exposedOnWindow(def)) continue;
      htmlInterfaceDefinitions[def.name] = def;
      var parent = htmlInterfaceConstructors[def.parent] || globalThis[def.parent];
      if (typeof parent !== 'function') {
        throw new Error('Unknown HTML interface parent: ' + def.parent);
      }
      var Ctor = makeHtmlInterfaceConstructor(def.name, parent, def.htmlConstructor !== false);
      setClassString(Ctor.prototype, def.name);
      globalThis[def.name] = Ctor;
      htmlInterfaceConstructors[def.name] = Ctor;
      if (def.name === 'HTMLUnknownElement') htmlUnknownElementPrototype = Ctor.prototype;
      installReflectedAttributes(Ctor.prototype, def.reflected || []);
      installHtmlInterfaceMembers(def.name, Ctor.prototype);

      var tags = def.tags || [];
      for (var j = 0; j < tags.length; j++) {
        elementSubclassProto[String(tags[j])] = Ctor.prototype;
      }
      var named = def.namedConstructors || [];
      for (var n = 0; n < named.length; n++) {
        if (tags.length) installNamedConstructor(named[n], Ctor, tags[0]);
      }
    }
    try { delete globalThis.__genetHtmlInterfaceTable; } catch (_) {}
  }

  function installShapeInterfaces() {
    var table = globalThis.__genetShapeInterfaceTable || [];
    for (var i = 0; i < table.length; i++) {
      var def = table[i];
      if (!exposedOnWindow(def)) continue;
      var existing = globalThis[def.name];
      if (typeof existing === 'function') {
        if (existing.prototype) setClassString(existing.prototype, def.name);
        continue;
      }
      var parent = def.parent ? globalThis[def.parent] : null;
      var Ctor = (function(name, constructible) {
        return function() {
          if (!constructible) throw new TypeError('Illegal constructor');
          throw new TypeError(name + ' is not implemented');
        };
      })(def.name, def.constructible);
      Ctor.prototype = typeof parent === 'function'
        ? Object.create(parent.prototype)
        : Object.create(Object.prototype);
      Object.defineProperty(Ctor.prototype, 'constructor', {
        configurable: true, writable: true, value: Ctor
      });
      setClassString(Ctor.prototype, def.name);
      try { Object.defineProperty(Ctor, 'name', { configurable: true, value: def.name }); } catch (_) {}
      globalThis[def.name] = Ctor;
    }
    try { delete globalThis.__genetShapeInterfaceTable; } catch (_) {}
  }


  var moLocalRegistrations = new WeakSet();
  var moRegisteredIds = Object.create(null);
  var moRegistrationCount = 0;
  var moActive = false;
  var moNotifySet = [];
  var moNotifyQueued = false;

  function moSyncActive() {
    var want = moRegistrationCount > 0;
    if (want === moActive) return;
    moActive = want;
    if (domAgentDispatch) domAgentDispatch('moActive', want);
    else __moObserving(want ? '1' : '0');
  }

  function moKey(node) { return __nodeRawId(node.__ref); }

  function moAddRegistration(node, reg) {
    moLocalRegistrations.add(reg);
    if (!node.__moRegs) node.__moRegs = [];
    node.__moRegs.push(reg);
    var key = moKey(node);
    moRegisteredIds[key] = (moRegisteredIds[key] || 0) + 1;
    moRegistrationCount++;
    moSyncActive();
    if (reg.observer.__nodes.indexOf(node) < 0) reg.observer.__nodes.push(node);
  }

  function moRemoveRegs(node, pred) {
    var regs = node.__moRegs;
    if (!regs || !regs.length) return;
    var kept = [];
    for (var i = 0; i < regs.length; i++) {
      if (moLocalRegistrations.has(regs[i]) && pred(regs[i])) {
        var key = moKey(node);
        moRegisteredIds[key]--;
        if (!moRegisteredIds[key]) delete moRegisteredIds[key];
        moRegistrationCount--;
      } else {
        kept.push(regs[i]);
      }
    }
    node.__moRegs = kept;
    moSyncActive();
  }

  function moUnescape(v) {
    if (!v || v.indexOf('\\') < 0) return v;
    var out = '';
    for (var i = 0; i < v.length; i++) {
      var c = v.charAt(i);
      if (c !== '\\') { out += c; continue; }
      var n = v.charAt(++i);
      if (n === 'u') {
        out += String.fromCharCode(parseInt(v.slice(i + 1, i + 5), 16));
        i += 4;
        continue;
      }
      out += n === 'n' ? '\n' : n === 'r' ? '\r' : n === 't' ? '\t' : n === '\\' ? '\\' : n;
    }
    return out;
  }

  function nodeByRawId(id) {
    return id ? wrapNode(domAgentDispatch ? domAgentDispatch('recordNode', id) : __reflectNode(id)) : null;
  }
  function moNodeById(id) {
    return nodeByRawId(id);
  }
  function moNodesById(csv) {
    var out = [];
    if (!csv) return out;
    var parts = csv.split(',');
    for (var i = 0; i < parts.length; i++) {
      var n = moNodeById(parts[i]);
      if (n) out.push(n);
    }
    return out;
  }

  function MutationRecord() { throw new TypeError('Illegal constructor'); }
  MutationRecord.prototype = Object.create(Object.prototype);
  Object.defineProperty(MutationRecord.prototype, 'constructor', {
    configurable: true, writable: true, value: MutationRecord
  });
  globalThis.MutationRecord = MutationRecord;

  function moMakeRecord(type, target, fields) {
    var r = Object.create(MutationRecord.prototype);
    var added = fields.added || [];
    var removed = fields.removed || [];
    r.type = type;
    r.target = target;
    r.addedNodes = makeStaticNodeList(added);
    r.removedNodes = makeStaticNodeList(removed);
    r.previousSibling = fields.previousSibling || null;
    r.nextSibling = fields.nextSibling || null;
    r.attributeName = fields.attributeName === undefined ? null : fields.attributeName;
    r.attributeNamespace = fields.attributeNamespace === undefined ? null : fields.attributeNamespace;
    r.oldValue = fields.oldValue === undefined ? null : fields.oldValue;
    return r;
  }

  function moQueueRecord(type, targetId, chainCsv, fields, oldValue) {
    var chain = chainCsv ? chainCsv.split(',') : [];
    var interested = [];
    for (var i = 0; i < chain.length; i++) {
      var id = chain[i];
      if (!moRegisteredIds[id]) continue;
      var node = moNodeById(id);
      if (!node || !node.__moRegs) continue;
      var regs = node.__moRegs.slice();
      for (var j = 0; j < regs.length; j++) {
        if (!moLocalRegistrations.has(regs[j])) continue;
        var o = regs[j].options;
        if (id !== targetId && !o.subtree) continue;
        if (type === 'attributes' && !o.attributes) continue;
        if (type === 'attributes' && o.attributeFilter &&
            (fields.attributeNamespace !== null ||
             o.attributeFilter.indexOf(fields.attributeName) < 0)) continue;
        if (type === 'characterData' && !o.characterData) continue;
        if (type === 'childList' && !o.childList) continue;
        var wants = (type === 'attributes' && o.attributeOldValue) ||
                    (type === 'characterData' && o.characterDataOldValue);
        var slot = null;
        for (var k = 0; k < interested.length; k++) {
          if (interested[k][0] === regs[j].observer) { slot = interested[k]; break; }
        }
        if (!slot) { slot = [regs[j].observer, false]; interested.push(slot); }
        if (wants) slot[1] = true;
      }
    }
    if (!interested.length) return;
    var target = moNodeById(targetId);
    if (!target) return;
    for (var m = 0; m < interested.length; m++) {
      fields.oldValue = interested[m][1] ? oldValue : null;
      moEnqueue(interested[m][0], moMakeRecord(type, target, fields));
    }
  }

  function moAddTransient(removed, chainCsv) {
    if (!removed.length) return;
    var chain = chainCsv ? chainCsv.split(',') : [];
    var sources = [];
    for (var i = 0; i < chain.length; i++) {
      if (!moRegisteredIds[chain[i]]) continue;
      var n = moNodeById(chain[i]);
      if (!n || !n.__moRegs) continue;
      for (var j = 0; j < n.__moRegs.length; j++) {
        if (moLocalRegistrations.has(n.__moRegs[j]) && n.__moRegs[j].options.subtree) sources.push(n.__moRegs[j]);
      }
    }
    if (!sources.length) return;
    for (var r = 0; r < removed.length; r++) {
      var node = removed[r];
      for (var s = 0; s < sources.length; s++) {
        var dup = false;
        var have = node.__moRegs || [];
        for (var h = 0; h < have.length; h++) {
          if (have[h].source === sources[s]) { dup = true; break; }
        }
        if (dup) continue;
        moAddRegistration(node, {
          observer: sources[s].observer,
          options: sources[s].options,
          transient: true,
          source: sources[s]
        });
      }
    }
  }

  function moFlush() {
    if (domAgentDispatch) return domAgentDispatch('moFlush');
    if (moActive) moRecords(__moTake());
  }
  function moRecords(blob) {
    if (!moActive || !blob) return;
    var lines = blob.split('\n');
    for (var i = 0; i < lines.length; i++) {
      var f = lines[i].split('\t');
      if (f[0] === 'C') {
        var removed = moNodesById(f[5]);
        moQueueRecord('childList', f[1], f[6], {
          added: moNodesById(f[4]),
          removed: removed,
          previousSibling: moNodeById(f[2]),
          nextSibling: moNodeById(f[3])
        }, null);
        moAddTransient(removed, f[6]);
      } else if (f[0] === 'A') {
        moQueueRecord('attributes', f[1], f[6], {
          attributeName: moUnescape(f[2]),
          attributeNamespace: f[3] ? moUnescape(f[3]) : null
        }, f[4] === '1' ? moUnescape(f[5]) : null);
      } else if (f[0] === 'D') {
        moQueueRecord('characterData', f[1], f[4], {},
          f[2] === '1' ? moUnescape(f[3]) : null);
      }
    }
  }

  function moEnqueue(observer, record) {
    observer.__queue.push(record);
    if (moNotifySet.indexOf(observer) < 0) moNotifySet.push(observer);
    if (moNotifyQueued) return;
    moNotifyQueued = true;
    Promise.resolve().then(moNotify);
  }

  function moNotify() {
    moNotifyQueued = false;
    moFlush();
    var list = moNotifySet;
    moNotifySet = [];
    for (var i = 0; i < list.length; i++) {
      var ob = list[i];
      var records = ob.__queue;
      ob.__queue = [];
      moDropTransients(ob, null);
      if (!records.length) continue;
      try {
        ob.__cb.call(ob, records, ob);
      } catch (e) {
        if (typeof globalThis.reportError === 'function') globalThis.reportError(e);
      }
    }
    moFlush();
  }

  function moDropTransients(observer, source) {
    var nodes = observer.__nodes.slice();
    for (var i = 0; i < nodes.length; i++) {
      moRemoveRegs(nodes[i], function(reg) {
        return reg.transient && reg.observer === observer &&
               (source === null || reg.source === source);
      });
    }
    moPruneNodes(observer);
  }

  function moPruneNodes(observer) {
    var kept = [];
    for (var i = 0; i < observer.__nodes.length; i++) {
      var node = observer.__nodes[i];
      var regs = node.__moRegs || [];
      for (var j = 0; j < regs.length; j++) {
        if (regs[j].observer === observer) { kept.push(node); break; }
      }
    }
    observer.__nodes = kept;
  }

  function MutationObserver(callback) {
    if (!(this instanceof MutationObserver)) {
      throw new TypeError("Constructor MutationObserver requires 'new'");
    }
    if (typeof callback !== 'function') {
      throw new TypeError('MutationObserver: callback is not a function');
    }
    this.__cb = callback;
    this.__queue = [];
    this.__nodes = [];
  }

  MutationObserver.prototype.observe = function(target, options) {
    if (!target || !target.__ref) {
      throw new TypeError('MutationObserver.observe: target is not a Node');
    }
    var src = options === undefined || options === null ? {} : options;
    var o = {
      childList: !!src.childList,
      subtree: !!src.subtree,
      attributes: src.attributes,
      characterData: src.characterData,
      attributeOldValue: !!src.attributeOldValue,
      characterDataOldValue: !!src.characterDataOldValue,
      attributeFilter: src.attributeFilter
    };
    if (('attributeOldValue' in src || 'attributeFilter' in src) && !('attributes' in src)) {
      o.attributes = true;
    }
    if ('characterDataOldValue' in src && !('characterData' in src)) o.characterData = true;
    o.attributes = !!o.attributes;
    o.characterData = !!o.characterData;
    if (o.attributeFilter === undefined || o.attributeFilter === null) {
      o.attributeFilter = null;
    } else {
      var filter = [];
      for (var i = 0; i < o.attributeFilter.length; i++) filter.push(String(o.attributeFilter[i]));
      o.attributeFilter = filter;
    }
    if (o.attributeOldValue && !o.attributes) {
      throw new TypeError('MutationObserver.observe: attributeOldValue without attributes');
    }
    if (o.attributeFilter && !o.attributes) {
      throw new TypeError('MutationObserver.observe: attributeFilter without attributes');
    }
    if (o.characterDataOldValue && !o.characterData) {
      throw new TypeError('MutationObserver.observe: characterDataOldValue without characterData');
    }
    if (!o.childList && !o.attributes && !o.characterData) {
      throw new TypeError('MutationObserver.observe: childList, attributes or characterData is required');
    }
    moFlush();
    var regs = target.__moRegs || [];
    var existing = null;
    for (var r = 0; r < regs.length; r++) {
      if (regs[r].observer === this && !regs[r].transient) { existing = regs[r]; break; }
    }
    if (existing) {
      moDropTransients(this, existing);
      existing.options = o;
      if (this.__nodes.indexOf(target) < 0) this.__nodes.push(target);
    } else {
      moAddRegistration(target, { observer: this, options: o, transient: false, source: null });
    }
  };

  MutationObserver.prototype.disconnect = function() {
    moFlush();
    var self = this;
    var nodes = this.__nodes.slice();
    for (var i = 0; i < nodes.length; i++) {
      moRemoveRegs(nodes[i], function(reg) { return reg.observer === self; });
    }
    this.__nodes = [];
    this.__queue = [];
  };

  MutationObserver.prototype.takeRecords = function() {
    moFlush();
    var records = this.__queue;
    this.__queue = [];
    return records;
  };

  setClassString(MutationObserver.prototype, 'MutationObserver');
  setClassString(MutationRecord.prototype, 'MutationRecord');
  globalThis.MutationObserver = MutationObserver;

  var moGroupDepth = 0;
  function moAfterMutation(target) {
    if (layers.isLive && !moGroupDepth) layers.departed();
    if (hostFocusedRef) currentFocus();
    if (domAgentDispatch && nativeMutationDue(target) === undefined) return;
    var name = nativeBodyLoadLocalName(target);
    if (name === 'head' || name === 'meta' || name === 'html') {
      var owner = ownerDocumentOf(wrapNode(target));
      var platform = owner && privateGet(documentPlatforms, owner);
      if (platform) platform.bodyLoadState('capture');
    }
    if ((domAgentDispatch || moActive) && !moGroupDepth) moFlush();
    if (!moGroupDepth) flushSlotChanges();
  }
  var moGroupTargets = [];
  function moBeginGroup(parent) {
    if (domAgentDispatch) domAgentDispatch('moGroup', parent.__ref, 1);
    else if (!moGroupDepth) __moGroup('1');
    moGroupTargets.push(parent);
    moGroupDepth++;
  }
  function moEndGroup() {
    var parent = moGroupTargets.pop();
    moGroupDepth--;
    if (domAgentDispatch) domAgentDispatch('moGroup', parent.__ref, 0);
    else if (!moGroupDepth) __moGroup('0');
    if (!moGroupDepth) moAfterMutation(parent.__ref);
  }
  function moAppendChild(p, c) {
    rangeWillRemove(wrapNode(c)); discardFrameSubtree(wrapNode(c), true); __appendChild(p, c);
    rangeDidInsert(wrapNode(c)); moAfterMutation(p); syncFrameSubtree(wrapNode(c));
  }
  function moInsertBefore(p, n, r) {
    rangeWillRemove(wrapNode(n)); discardFrameSubtree(wrapNode(n), true); __insertBefore(p, n, r);
    rangeDidInsert(wrapNode(n)); moAfterMutation(p); syncFrameSubtree(wrapNode(n));
  }
  function moMoveBefore(p, n, r) {
    rangeWillRemove(wrapNode(n)); __moveBefore(p, n, r);
    rangeDidInsert(wrapNode(n)); moAfterMutation(p);
  }
  function rememberResponseOwner(parent, child) {
    var doc = nodeDocumentForBase(parent, privateGet(nodeBaseReaders, parent));
    if (responseDocumentURL(doc) === undefined) return;
    if (child) privateSet(ownerDocuments, child, doc);
    else setOwnerDocumentSnapshot(rawChildNodes(parent), doc);
  }
  function moRemoveChild(p, c) {
    var child = wrapNode(c);
    if (responseDocumentState.hasParsed) rememberResponseOwner(wrapNode(p), child);
    rangeWillRemove(child); discardFrameSubtree(child, true); __removeChild(p, c);
    moAfterMutation(p); refreshFramesAfterRemoval();
  }
  function moSetAttribute(e, n, v, content) {
    var old = layerAttribute(e, n);
    var namespace = content ? __setContentAttribute(e, n, v) : __setAttribute(e, n, v);
    if (namespace === null) handlerAttributeMutated(n);
    scriptAttributeAdded(e, namespace, n);
    moAfterMutation(e);
    if (old !== undefined) layers.changed(e, n, old);
    return namespace;
  }
  function moRemoveAttribute(e, n) {
    var old = layerAttribute(e, n);
    __removeAttribute(e, n);
    handlerAttributeMutated(n);
    moAfterMutation(e);
    if (old !== undefined && old !== null) layers.changed(e, n, old);
  }
  function moSetAttributeNS(e, ns, q, v) {
    var old = ns ? undefined : layerAttribute(e, q);
    __setAttributeNS(e, ns, q, v);
    if (!ns) handlerAttributeMutated(q);
    scriptAttributeAdded(e, ns, q);
    moAfterMutation(e);
    if (old !== undefined) layers.changed(e, q, old);
  }
  function scriptAttributeAdded(ref, ns, name) {
    if (name === 'async' && !ns) scriptForcesAsync(ref, 'end');
  }
  function moRemoveAttributeNS(e, ns, l) {
    var old = ns ? undefined : layerAttribute(e, l);
    __removeAttributeNS(e, ns, l);
    if (!ns) handlerAttributeMutated(l);
    moAfterMutation(e);
    if (old !== undefined && old !== null) layers.changed(e, l, old);
  }
  function moSetTextContent(n, t) {
    var nodeType = +__nodeType(n);
    if (nodeType === 9 || nodeType === 10) return;
    var node = wrapNode(n);
    if (nodeType === 2) { setAttrValue(node, t); return; }
    if (responseDocumentState.hasParsed && (nodeType === 1 || nodeType === 11)) rememberResponseOwner(node);
    rangeWillReplaceAll(node); discardFrameSubtree(node, false);
    __setTextContent(n, t); moAfterMutation(n); refreshFramesAfterRemoval();
  }
  function moSetInnerHtml(n, h) {
    var node = wrapNode(n);
    var context = node.nodeType === 11 ? hostIncludingParent(node) || node : node;
    var fragment = parseMarkupFragment(context, ownerDocumentOf(context), h, node);
    if (context !== node) setOwnerDocumentSnapshot(snapshotMovedNodes(fragment), ownerDocumentOf(node));
    if (responseDocumentState.hasParsed) rememberResponseOwner(node);
    rangeWillReplaceAll(node); discardFrameSubtree(node, false);
    __setInnerHtml(n, fragment.__ref); moAfterMutation(n);
    syncFrameSubtree(wrapNode(n)); refreshFramesAfterRemoval();
  }

  var framesWereDiscarded = false;
  function discardFrameSubtree(node, includeSelf) {
    framesWereDiscarded = false;
    if (!node || typeof __discardFrame !== 'function') return;
    var type = node.nodeType;
    if (type !== 1 && type !== 9 && type !== 11) return;
    if (typeof __liveFrameCount !== 'function' || +__liveFrameCount() === 0) return;
    if (!node.isConnected) return;
    if (includeSelf && node.localName === 'iframe') {
      __discardFrame(node.__ref); framesWereDiscarded = true; return;
    }
    var frames;
    try { frames = node.querySelectorAll('iframe'); } catch (_) { return; }
    for (var i = 0; i < frames.length; i++) __discardFrame(frames[i].__ref);
    framesWereDiscarded = frames.length > 0;
  }
  function refreshFramesAfterRemoval() {
    if (framesWereDiscarded) { framesWereDiscarded = false; __refreshFrameWindows(); }
  }

  function frameSourceChanged(el, name, oldValue, newValue) {
    if (name !== 'src' || oldValue === newValue) return;
    if (el.localName !== 'iframe' || !el.isConnected) return;
    if (__getAttributeNS(el.__ref, '', 'srcdoc') !== null) return;
    if (typeof __navigateFrame !== 'function') return;
    __navigateFrame(el.__ref, newValue === null || newValue === '' ? 'about:blank' : String(newValue));
  }

  function syncFrameSubtree(node) {
    if (!node || typeof __frameWindow !== 'function') return;
    if (nativeFrameInside(node.__ref) === undefined || !node.isConnected) return;
    if (node.localName === 'iframe') { __frameWindow(node.__ref); __refreshFrameWindows(); return; }
    var children = node.childNodes;
    for (var i = 0; i < children.length; i++) syncFrameSubtree(children[i]);
  }
  globalThis.__frameElementById = function(raw) { return wrapNode(__reflectNode(String(raw))); };

  globalThis.__moPump = function() { moFlush(); };

  var rangeIndex = Object.create(null);
  var liveRangeCount = 0;
  var haveWeakRef = typeof WeakRef === 'function';

  function indexAdd(node, range, which) {
    var key = __nodeRawId(node.__ref);
    var bucket = rangeIndex[key] || (rangeIndex[key] = []);
    var entry = [haveWeakRef ? new WeakRef(range) : range, which];
    bucket.push(entry);
    if (which === 0) range.__se = entry; else range.__ee = entry;
  }

  function setStartBP(range, node, offset) {
    if (range.__sc !== node) {
      if (range.__se) range.__se[0] = null;
      range.__sc = node;
      indexAdd(node, range, 0);
    }
    range.__so = offset;
  }
  function setEndBP(range, node, offset) {
    if (range.__ec !== node) {
      if (range.__ee) range.__ee[0] = null;
      range.__ec = node;
      indexAdd(node, range, 1);
    }
    range.__eo = offset;
  }
  function setBothBP(range, sc, so, ec, eo) {
    setStartBP(range, sc, so);
    setEndBP(range, ec, eo);
  }

  function boundariesAt(node) {
    if (!liveRangeCount) return null;
    var key = __nodeRawId(node.__ref);
    var bucket = rangeIndex[key];
    if (!bucket) return null;
    var live = [], kept = [];
    for (var i = 0; i < bucket.length; i++) {
      var entry = bucket[i];
      if (!entry[0]) continue;
      var range = haveWeakRef ? entry[0].deref() : entry[0];
      if (!range) { entry[0] = null; continue; }
      kept.push(entry);
      live.push([entry[0], entry[1], range]);
    }
    if (!live.length) { delete rangeIndex[key]; return null; }
    rangeIndex[key] = kept;
    return live;
  }

  function nodeLengthOf(node) {
    var t = node.nodeType;
    if (t === 2 || t === 10) return 0;
    if (t === 3 || t === 8 || t === 7) return node.data.length;
    return +__childNodesCount(node.__ref);
  }

  function childAt(node, index) {
    var ref = __childNodesItem(node.__ref, index);
    return (ref === null || ref === undefined) ? null : wrapNode(ref);
  }

  function nodeIndex(node) {
    var i = 0, n = node.previousSibling;
    while (n) { i++; n = n.previousSibling; }
    return i;
  }

  function rootOf(node) { return node.getRootNode(); }

  function bpPosition(an, ao, bn, bo) {
    if (an === bn) return ao < bo ? -1 : ao > bo ? 1 : 0;
    var pos = an.compareDocumentPosition(bn);
    if (pos & 1) return 0;
    if (pos & 2) return -bpPosition(bn, bo, an, ao);
    if (pos & 16) {
      var child = bn;
      while (child.parentNode !== an) child = child.parentNode;
      return nodeIndex(child) < ao ? 1 : -1;
    }
    return -1;
  }

  function moveBoundariesUnder(root, parent, index) {
    var stack = [root];
    while (stack.length) {
      var node = stack.pop();
      var live = boundariesAt(node);
      if (live) {
        for (var i = 0; i < live.length; i++) {
          var range = live[i][2];
          if (live[i][1] === 0) { if (range.__sc === node) setStartBP(range, parent, index); }
          else if (range.__ec === node) setEndBP(range, parent, index);
        }
      }
      var count = +__childNodesCount(node.__ref);
      for (var k = 0; k < count; k++) stack.push(childAt(node, k));
    }
  }

  function rangeWillRemove(node) {
    if (!rangeShared.live) return;
    if (domAgentDispatch) return domAgentDispatch('rangeRemove', node);
    return rangeWillRemoveLocal(node);
  }
  function rangeWillRemoveLocal(node) {
    if (!liveRangeCount || !node) return;
    var parent = node.parentNode;
    if (!parent) return;
    var index = nodeIndex(node);
    moveBoundariesUnder(node, parent, index);
    var live = boundariesAt(parent);
    if (!live) return;
    for (var i = 0; i < live.length; i++) {
      var range = live[i][2];
      if (live[i][1] === 0) { if (range.__sc === parent && range.__so > index) range.__so--; }
      else if (range.__ec === parent && range.__eo > index) range.__eo--;
    }
  }

  function rangeDidInsert(node) {
    if (!rangeShared.live) return;
    if (domAgentDispatch) return domAgentDispatch('rangeInsert', node);
    return rangeDidInsertLocal(node);
  }
  function rangeDidInsertLocal(node) {
    if (!liveRangeCount || !node) return;
    var parent = node.parentNode;
    if (!parent) return;
    var live = boundariesAt(parent);
    if (!live) return;
    var index = nodeIndex(node);
    for (var i = 0; i < live.length; i++) {
      var range = live[i][2];
      if (live[i][1] === 0) { if (range.__sc === parent && range.__so > index) range.__so++; }
      else if (range.__ec === parent && range.__eo > index) range.__eo++;
    }
  }

  function rangeWillReplaceAll(parent) {
    if (!rangeShared.live) return;
    if (domAgentDispatch) return domAgentDispatch('rangeReplace', parent);
    return rangeWillReplaceAllLocal(parent);
  }
  function rangeWillReplaceAllLocal(parent) {
    if (!liveRangeCount || !parent) return;
    var count = +__childNodesCount(parent.__ref);
    if (!count) return;
    for (var i = 0; i < count; i++) moveBoundariesUnder(childAt(parent, i), parent, 0);
    var live = boundariesAt(parent);
    if (!live) return;
    for (var j = 0; j < live.length; j++) {
      var range = live[j][2];
      if (live[j][1] === 0) { if (range.__sc === parent) range.__so = 0; }
      else if (range.__ec === parent) range.__eo = 0;
    }
  }

  function cdReplaceData(node, offset, count, data) {
    var current = node.data;
    var length = current.length;
    offset = offset >>> 0;
    if (offset > length) {
      throw new DOMException("offset out of range", "IndexSizeError");
    }
    count = count >>> 0;
    if (offset + count > length) count = length - offset;
    moSetTextContent(node.__ref, current.slice(0, offset) + data + current.slice(offset + count));
    if (rangeShared.live) {
      if (domAgentDispatch) domAgentDispatch('rangeData', node, offset, count, data.length);
      else rangeDataLocal(node, offset, count, data.length);
    }
    var parent = node.parentNode;
    if (parent && parent.localName === 'script') prepareScriptsAfterInsertion(parent, null);
  }
  function rangeDataLocal(node, offset, count, added) {
    var live = boundariesAt(node);
    if (!live) return;
    for (var i = 0; i < live.length; i++) {
      var range = live[i][2];
      if (live[i][1] === 0) {
        if (range.__sc !== node) continue;
        if (range.__so > offset && range.__so <= offset + count) range.__so = offset;
        else if (range.__so > offset + count) range.__so += added - count;
      } else {
        if (range.__ec !== node) continue;
        if (range.__eo > offset && range.__eo <= offset + count) range.__eo = offset;
        else if (range.__eo > offset + count) range.__eo += added - count;
      }
    }
  }

  function rangeMergeLocal(sibling, survivor, offset, siblingIndex) {
    if (!liveRangeCount) return;
    function transfer(container, index) {
      var live = boundariesAt(container);
      if (!live) return;
      for (var i = 0; i < live.length; i++) {
        var range = live[i][2];
        if (live[i][1] === 0 && range.__sc === container && (index < 0 || range.__so === index)) {
          setStartBP(range, survivor, offset + (index < 0 ? range.__so : 0));
        } else if (live[i][1] === 1 && range.__ec === container && (index < 0 || range.__eo === index)) {
          setEndBP(range, survivor, offset + (index < 0 ? range.__eo : 0));
        }
      }
    }
    transfer(sibling, -1);
    transfer(sibling.parentNode, siblingIndex);
  }

  function rangeDidSplit(node, newNode, offset) {
    if (!rangeShared.live) return;
    if (domAgentDispatch) return domAgentDispatch('rangeSplit', node, newNode, offset);
    return rangeDidSplitLocal(node, newNode, offset);
  }
  function rangeDidSplitLocal(node, newNode, offset) {
    if (!liveRangeCount) return;
    var live = boundariesAt(node);
    var i, range;
    if (live) {
      for (i = 0; i < live.length; i++) {
        range = live[i][2];
        if (live[i][1] === 0) {
          if (range.__sc === node && range.__so > offset) setStartBP(range, newNode, range.__so - offset);
        } else if (range.__ec === node && range.__eo > offset) {
          setEndBP(range, newNode, range.__eo - offset);
        }
      }
    }
    var parent = node.parentNode;
    if (!parent) return;
    var after = nodeIndex(node) + 1;
    live = boundariesAt(parent);
    if (!live) return;
    for (i = 0; i < live.length; i++) {
      range = live[i][2];
      if (live[i][1] === 0) {
        if (range.__sc === parent && range.__so === after) setStartBP(range, newNode, 0);
      } else if (range.__ec === parent && range.__eo === after) {
        setEndBP(range, newNode, 0);
      }
    }
  }

  function AbstractRange() { throw new TypeError('Illegal constructor'); }
  AbstractRange.prototype = Object.create(Object.prototype);
  Object.defineProperty(AbstractRange.prototype, 'constructor', {
    configurable: true, writable: true, value: AbstractRange
  });
  function defineBoundaryAccessors(proto) {
    Object.defineProperty(proto, 'startContainer', {
      configurable: true, get: function() { return this.__sc; }
    });
    Object.defineProperty(proto, 'startOffset', {
      configurable: true, get: function() { return this.__so; }
    });
    Object.defineProperty(proto, 'endContainer', {
      configurable: true, get: function() { return this.__ec; }
    });
    Object.defineProperty(proto, 'endOffset', {
      configurable: true, get: function() { return this.__eo; }
    });
    Object.defineProperty(proto, 'collapsed', {
      configurable: true,
      get: function() { return this.__sc === this.__ec && this.__so === this.__eo; }
    });
  }
  defineBoundaryAccessors(AbstractRange.prototype);
  setClassString(AbstractRange.prototype, 'AbstractRange');
  globalThis.AbstractRange = AbstractRange;

  function StaticRange(init) {
    if (!(this instanceof StaticRange)) {
      throw new TypeError("Constructor StaticRange requires 'new'");
    }
    if (init === null || (typeof init !== 'object' && typeof init !== 'function')) {
      throw new TypeError('StaticRange: init is not a StaticRangeInit');
    }
    var ec = init.endContainer;
    if (!privateSetHas(domNodes, ec)) throw new TypeError('StaticRange: endContainer must be a Node');
    var eo = init.endOffset;
    if (eo === undefined) throw new TypeError('StaticRange: endOffset is required');
    eo >>>= 0;
    var sc = init.startContainer;
    if (!privateSetHas(domNodes, sc)) throw new TypeError('StaticRange: startContainer must be a Node');
    var so = init.startOffset;
    if (so === undefined) throw new TypeError('StaticRange: startOffset is required');
    so >>>= 0;

    var startType = +formNodeType(privateGet(formRefs, sc));
    var endType = +formNodeType(privateGet(formRefs, ec));
    if (startType === 10 || endType === 10 || startType === 2 || endType === 2) {
      throw new DOMException('DocumentType or Attr boundary', 'InvalidNodeTypeError');
    }
    this.__sc = sc;
    this.__so = so;
    this.__ec = ec;
    this.__eo = eo;
  }
  StaticRange.prototype = Object.create(AbstractRange.prototype);
  Object.defineProperty(StaticRange.prototype, 'constructor', {
    configurable: true, writable: true, value: StaticRange
  });
  defineBoundaryAccessors(StaticRange.prototype);
  setClassString(StaticRange.prototype, 'StaticRange');
  globalThis.StaticRange = StaticRange;
  eventCore.isStaticRange = function(value) { return value instanceof StaticRange; };
  eventCore.retarget = function(node, against) {
    var other = against ? privateGet(formRefs, against) : undefined;
    for (var ref = privateGet(formRefs, node);;) {
      for (var root = ref, above; (above = focusParent(root));) root = above;
      var host = focusShadowHost(root);
      if (!host || other !== undefined && askLayers(other, 'inside', root) === '1') return wrapNode(ref);
      ref = host;
    }
  };
  eventCore.isElement = function(value) {
    return privateSetHas(domNodes, value) && +formNodeType(privateGet(formRefs, value)) === 1;
  };

  function Range() {
    if (!(this instanceof Range)) {
      throw new TypeError("Constructor Range requires 'new'");
    }
    this.__sc = null; this.__so = 0; this.__ec = null; this.__eo = 0;
    this.__se = null; this.__ee = null;
    liveRangeCount++;
    rangeShared.live = true;
    setBothBP(this, document, 0, document, 0);
  }
  Range.prototype = Object.create(AbstractRange.prototype);
  Object.defineProperty(Range.prototype, 'constructor', {
    configurable: true, writable: true, value: Range
  });
  defineBoundaryAccessors(Range.prototype);
  Range.START_TO_START = Range.prototype.START_TO_START = 0;
  Range.START_TO_END = Range.prototype.START_TO_END = 1;
  Range.END_TO_END = Range.prototype.END_TO_END = 2;
  Range.END_TO_START = Range.prototype.END_TO_START = 3;

  function requireNode(node, what) {
    if (!node || !node.__ref) {
      throw new TypeError(what + ' is not a Node');
    }
    return node;
  }

  function checkBoundary(node, offset) {
    if (node.nodeType === 10) {
      throw new DOMException('boundary node is a DocumentType', 'InvalidNodeTypeError');
    }
    if (offset > nodeLengthOf(node)) {
      throw new DOMException('offset is past the end of the node', 'IndexSizeError');
    }
  }

  function rangeSetStart(range, node, offset) {
    checkBoundary(node, offset);
    if (rootOf(node) !== rootOf(range.__ec) || bpPosition(node, offset, range.__ec, range.__eo) === 1) {
      setEndBP(range, node, offset);
    }
    setStartBP(range, node, offset);
  }
  function rangeSetEnd(range, node, offset) {
    checkBoundary(node, offset);
    if (rootOf(node) !== rootOf(range.__sc) || bpPosition(node, offset, range.__sc, range.__so) === -1) {
      setStartBP(range, node, offset);
    }
    setEndBP(range, node, offset);
  }

  Range.prototype.setStart = function(node, offset) {
    rangeSetStart(this, requireNode(node, 'setStart: node'), offset >>> 0);
    selectionMayHaveChanged(this);
  };
  Range.prototype.setEnd = function(node, offset) {
    rangeSetEnd(this, requireNode(node, 'setEnd: node'), offset >>> 0);
    selectionMayHaveChanged(this);
  };
  function siblingBoundary(node, what) {
    requireNode(node, what + ': node');
    var parent = node.parentNode;
    if (!parent) throw new DOMException('node has no parent', 'InvalidNodeTypeError');
    return parent;
  }
  Range.prototype.setStartBefore = function(node) {
    var parent = siblingBoundary(node, 'setStartBefore');
    rangeSetStart(this, parent, nodeIndex(node));
    selectionMayHaveChanged(this);
  };
  Range.prototype.setStartAfter = function(node) {
    var parent = siblingBoundary(node, 'setStartAfter');
    rangeSetStart(this, parent, nodeIndex(node) + 1);
    selectionMayHaveChanged(this);
  };
  Range.prototype.setEndBefore = function(node) {
    var parent = siblingBoundary(node, 'setEndBefore');
    rangeSetEnd(this, parent, nodeIndex(node));
    selectionMayHaveChanged(this);
  };
  Range.prototype.setEndAfter = function(node) {
    var parent = siblingBoundary(node, 'setEndAfter');
    rangeSetEnd(this, parent, nodeIndex(node) + 1);
    selectionMayHaveChanged(this);
  };
  Range.prototype.collapse = function(toStart) {
    if (toStart) setEndBP(this, this.__sc, this.__so);
    else setStartBP(this, this.__ec, this.__eo);
    selectionMayHaveChanged(this);
  };
  Range.prototype.selectNode = function(node) {
    var parent = siblingBoundary(node, 'selectNode');
    var index = nodeIndex(node);
    setBothBP(this, parent, index, parent, index + 1);
    selectionMayHaveChanged(this);
  };
  Range.prototype.selectNodeContents = function(node) {
    requireNode(node, 'selectNodeContents: node');
    if (node.nodeType === 10) {
      throw new DOMException('node is a DocumentType', 'InvalidNodeTypeError');
    }
    setBothBP(this, node, 0, node, nodeLengthOf(node));
    selectionMayHaveChanged(this);
  };
  Range.prototype.compareBoundaryPoints = function(how, sourceRange) {
    how = how >>> 0;
    if (how > 3) {
      throw new DOMException('invalid comparison method', 'NotSupportedError');
    }
    if (!sourceRange || sourceRange.__sc === undefined) {
      throw new TypeError('compareBoundaryPoints: sourceRange is not a Range');
    }
    if (rootOf(this.__sc) !== rootOf(sourceRange.__sc)) {
      throw new DOMException('ranges are in different trees', 'WrongDocumentError');
    }
    var thisNode, thisOffset, otherNode, otherOffset;
    if (how === 0) { thisNode = this.__sc; thisOffset = this.__so; otherNode = sourceRange.__sc; otherOffset = sourceRange.__so; }
    else if (how === 1) { thisNode = this.__ec; thisOffset = this.__eo; otherNode = sourceRange.__sc; otherOffset = sourceRange.__so; }
    else if (how === 2) { thisNode = this.__ec; thisOffset = this.__eo; otherNode = sourceRange.__ec; otherOffset = sourceRange.__eo; }
    else { thisNode = this.__sc; thisOffset = this.__so; otherNode = sourceRange.__ec; otherOffset = sourceRange.__eo; }
    return bpPosition(thisNode, thisOffset, otherNode, otherOffset);
  };
  Range.prototype.comparePoint = function(node, offset) {
    requireNode(node, 'comparePoint: node');
    offset = offset >>> 0;
    if (rootOf(node) !== rootOf(this.__sc)) {
      throw new DOMException('node is in a different tree', 'WrongDocumentError');
    }
    if (node.nodeType === 10) {
      throw new DOMException('node is a DocumentType', 'InvalidNodeTypeError');
    }
    if (offset > nodeLengthOf(node)) {
      throw new DOMException('offset is past the end of the node', 'IndexSizeError');
    }
    if (bpPosition(node, offset, this.__sc, this.__so) === -1) return -1;
    if (bpPosition(node, offset, this.__ec, this.__eo) === 1) return 1;
    return 0;
  };
  Range.prototype.isPointInRange = function(node, offset) {
    requireNode(node, 'isPointInRange: node');
    offset = offset >>> 0;
    if (rootOf(node) !== rootOf(this.__sc)) return false;
    if (node.nodeType === 10) {
      throw new DOMException('node is a DocumentType', 'InvalidNodeTypeError');
    }
    if (offset > nodeLengthOf(node)) {
      throw new DOMException('offset is past the end of the node', 'IndexSizeError');
    }
    return bpPosition(node, offset, this.__sc, this.__so) !== -1 &&
           bpPosition(node, offset, this.__ec, this.__eo) !== 1;
  };
  Range.prototype.intersectsNode = function(node) {
    requireNode(node, 'intersectsNode: node');
    if (rootOf(node) !== rootOf(this.__sc)) return false;
    var parent = node.parentNode;
    if (!parent) return true;
    var offset = nodeIndex(node);
    return bpPosition(parent, offset, this.__ec, this.__eo) === -1 &&
           bpPosition(parent, offset + 1, this.__sc, this.__so) === 1;
  };
  Object.defineProperty(Range.prototype, 'commonAncestorContainer', {
    configurable: true,
    get: function() {
      var container = this.__sc;
      while (container && !container.contains(this.__ec)) container = container.parentNode;
      return container || this.__sc;
    }
  });
  Range.prototype.cloneRange = function() {
    var copy = new Range();
    setBothBP(copy, this.__sc, this.__so, this.__ec, this.__eo);
    return copy;
  };
  Range.prototype.detach = function() {};

  function rangeContains(range, node) {
    if (rootOf(node) !== rootOf(range.__sc)) return false;
    return bpPosition(node, 0, range.__sc, range.__so) === 1 &&
           bpPosition(node, nodeLengthOf(node), range.__ec, range.__eo) === -1;
  }
  function rangePartiallyContains(range, node) {
    var a = node.contains(range.__sc);
    var b = node.contains(range.__ec);
    return (a && !b) || (b && !a);
  }

  function appendFragmentChildren(target, fragment) {
    target.appendChild(fragment);
  }

  function containedChildrenOf(range, common) {
    var out = [];
    var count = +__childNodesCount(common.__ref);
    for (var i = 0; i < count; i++) {
      var child = childAt(common, i);
      if (rangeContains(range, child)) out.push(child);
    }
    return out;
  }

  function subRange(sc, so, ec, eo) {
    var r = new Range();
    setBothBP(r, sc, so, ec, eo);
    return r;
  }

  Range.prototype.deleteContents = function() {
    if (this.__sc === this.__ec && this.__so === this.__eo) return;
    var sn = this.__sc, so = this.__so, en = this.__ec, eo = this.__eo;
    if (sn === en && (sn.nodeType === 3 || sn.nodeType === 8 || sn.nodeType === 7)) {
      cdReplaceData(sn, so, eo - so, '');
      return;
    }
    var common = this.commonAncestorContainer;
    var toRemove = containedChildrenOf(this, common);
    var newNode, newOffset;
    if (sn.contains(en)) { newNode = sn; newOffset = so; }
    else {
      var reference = sn;
      while (reference.parentNode && !reference.parentNode.contains(en)) reference = reference.parentNode;
      newNode = reference.parentNode;
      newOffset = nodeIndex(reference) + 1;
    }
    if (sn.nodeType === 3 || sn.nodeType === 8 || sn.nodeType === 7) {
      cdReplaceData(sn, so, nodeLengthOf(sn) - so, '');
    }
    for (var i = 0; i < toRemove.length; i++) {
      if (toRemove[i].parentNode) toRemove[i].parentNode.removeChild(toRemove[i]);
    }
    if (en.nodeType === 3 || en.nodeType === 8 || en.nodeType === 7) {
      cdReplaceData(en, 0, eo, '');
    }
    setBothBP(this, newNode, newOffset, newNode, newOffset);
    selectionMayHaveChanged(this);
  };

  function rangeExtractOrClone(range, extract) {
    var fragment = document.createDocumentFragment();
    var sn = range.__sc, so = range.__so, en = range.__ec, eo = range.__eo;
    if (sn === en && so === eo) return fragment;
    var isCharacterData = function(n) {
      return n.nodeType === 3 || n.nodeType === 8 || n.nodeType === 7;
    };
    if (sn === en && isCharacterData(sn)) {
      var only = sn.cloneNode(false);
      only.data = sn.substringData(so, eo - so);
      fragment.appendChild(only);
      if (extract) cdReplaceData(sn, so, eo - so, '');
      return fragment;
    }
    var common = range.commonAncestorContainer;
    var first = null, last = null;
    var count = +__childNodesCount(common.__ref);
    var i, child;
    if (!sn.contains(en)) {
      for (i = 0; i < count; i++) {
        child = childAt(common, i);
        if (rangePartiallyContains(range, child)) { first = child; break; }
      }
    }
    if (!en.contains(sn)) {
      for (i = count - 1; i >= 0; i--) {
        child = childAt(common, i);
        if (rangePartiallyContains(range, child)) { last = child; break; }
      }
    }
    var contained = containedChildrenOf(range, common);
    for (i = 0; i < contained.length; i++) {
      if (contained[i].nodeType === 10) {
        throw new DOMException('range contains a DocumentType', 'HierarchyRequestError');
      }
    }
    var newNode, newOffset;
    if (sn.contains(en)) { newNode = sn; newOffset = so; }
    else {
      var reference = sn;
      while (reference.parentNode && !reference.parentNode.contains(en)) reference = reference.parentNode;
      newNode = reference.parentNode;
      newOffset = nodeIndex(reference) + 1;
    }
    var clone;
    if (first && isCharacterData(first)) {
      clone = sn.cloneNode(false);
      clone.data = sn.substringData(so, nodeLengthOf(sn) - so);
      fragment.appendChild(clone);
      if (extract) cdReplaceData(sn, so, nodeLengthOf(sn) - so, '');
    } else if (first) {
      clone = first.cloneNode(false);
      fragment.appendChild(clone);
      var head = subRange(sn, so, first, nodeLengthOf(first));
      appendFragmentChildren(clone, rangeExtractOrClone(head, extract));
    }
    for (i = 0; i < contained.length; i++) {
      fragment.appendChild(extract ? contained[i] : contained[i].cloneNode(true));
    }
    if (last && isCharacterData(last)) {
      clone = en.cloneNode(false);
      clone.data = en.substringData(0, eo);
      fragment.appendChild(clone);
      if (extract) cdReplaceData(en, 0, eo, '');
    } else if (last) {
      clone = last.cloneNode(false);
      fragment.appendChild(clone);
      var tail = subRange(last, 0, en, eo);
      appendFragmentChildren(clone, rangeExtractOrClone(tail, extract));
    }
    if (extract) {
      setBothBP(range, newNode, newOffset, newNode, newOffset);
      selectionMayHaveChanged(range);
    }
    return fragment;
  }

  Range.prototype.extractContents = function() { return rangeExtractOrClone(this, true); };
  Range.prototype.cloneContents = function() { return rangeExtractOrClone(this, false); };

  Range.prototype.insertNode = function(node) {
    requireNode(node, 'insertNode: node');
    var sn = this.__sc, so = this.__so;
    if (sn.nodeType === 7 || sn.nodeType === 8 ||
        (sn.nodeType === 3 && !sn.parentNode) || node === sn) {
      throw new DOMException('cannot insert here', 'HierarchyRequestError');
    }
    var reference = sn.nodeType === 3 ? sn : childAt(sn, so);
    var parent = reference === null ? sn : reference.parentNode;
    if (node.contains && node.contains(parent)) {
      throw new DOMException('node is an ancestor of the insertion parent', 'HierarchyRequestError');
    }
    if (sn.nodeType === 3) reference = sn.splitText(so);
    if (node === reference) reference = node.nextSibling;
    if (node.parentNode) node.parentNode.removeChild(node);
    var newOffset = reference === null ? nodeLengthOf(parent) : nodeIndex(reference);
    newOffset += node.nodeType === 11 ? nodeLengthOf(node) : 1;
    parent.insertBefore(node, reference);
    if (this.__sc === this.__ec && this.__so === this.__eo) {
      setEndBP(this, parent, newOffset);
    }
    selectionMayHaveChanged(this);
  };

  Range.prototype.surroundContents = function(newParent) {
    requireNode(newParent, 'surroundContents: newParent');
    var common = this.commonAncestorContainer;
    var node = this.__sc;
    while (node) {
      if (node.nodeType !== 3 && node.nodeType !== 8 && node.nodeType !== 7 &&
          rangePartiallyContains(this, node)) {
        throw new DOMException('range partially contains a non-Text node', 'InvalidStateError');
      }
      if (node === common) break;
      node = node.parentNode;
    }
    node = this.__ec;
    while (node) {
      if (node.nodeType !== 3 && node.nodeType !== 8 && node.nodeType !== 7 &&
          rangePartiallyContains(this, node)) {
        throw new DOMException('range partially contains a non-Text node', 'InvalidStateError');
      }
      if (node === common) break;
      node = node.parentNode;
    }
    if (newParent.nodeType === 9 || newParent.nodeType === 10 || newParent.nodeType === 11) {
      throw new DOMException('invalid surround parent', 'InvalidNodeTypeError');
    }
    var fragment = this.extractContents();
    while (newParent.firstChild) newParent.removeChild(newParent.firstChild);
    this.insertNode(newParent);
    appendFragmentChildren(newParent, fragment);
    this.selectNode(newParent);
  };

  function rangeText(range) {
    var sn = range.__sc, so = range.__so, en = range.__ec, eo = range.__eo;
    if (sn === en && sn.nodeType === 3) return sn.substringData(so, eo - so);
    var out = '';
    if (sn.nodeType === 3) out += sn.substringData(so, nodeLengthOf(sn) - so);
    var common = range.commonAncestorContainer;
    var stack = [];
    var count = +__childNodesCount(common.__ref);
    for (var i = count - 1; i >= 0; i--) stack.push(childAt(common, i));
    while (stack.length) {
      var node = stack.pop();
      if (node.nodeType === 3 && rangeContains(range, node)) out += node.data;
      var kids = +__childNodesCount(node.__ref);
      for (var k = kids - 1; k >= 0; k--) stack.push(childAt(node, k));
    }
    if (en.nodeType === 3) out += en.substringData(0, eo);
    return out;
  }
  Range.prototype.toString = function() { return rangeText(this); };

  function dropPageElements(fragment) {
    var node = fragment.firstChild;
    while (node) {
      var next = node.nextSibling;
      if (node.nodeType === 1 && node.namespaceURI === XHTML_NS && /^(?:html|head|body)$/.test(node.localName)) {
        next = node.firstChild || next;
        while (node.firstChild) fragment.insertBefore(node.firstChild, node);
        fragment.removeChild(node);
      }
      node = next;
    }
  }
  Range.prototype.createContextualFragment = function(markup) {
    if (arguments.length < 1) throw new TypeError('createContextualFragment requires one argument');
    markup = String(markup);
    var node = this.__sc;
    var doc = node.nodeType === 9 ? node : ownerDocumentOf(node);
    if (node.nodeType === 3 || node.nodeType === 4 || node.nodeType === 8) node = node.parentNode;
    var fragment = parseMarkupFragment(markupContext(node, doc), doc, markup, node || doc, true);
    if (!isHtmlDocument(doc)) dropPageElements(fragment);
    upgradeWithin(fragment);
    return fragment;
  };

  function rangeRectList(range) {
    var out = [];
    if (typeof __rangeRects !== 'function') return out;
    var blob = __rangeRects(range.__sc.__ref, range.__so >>> 0, range.__ec.__ref, range.__eo >>> 0);
    if (!blob) return out;
    var lines = String(blob).split('\n');
    for (var i = 0; i < lines.length; i++) {
      if (!lines[i]) continue;
      var f = lines[i].split(',');
      out.push(new DOMRect(+f[0], +f[1], +f[2], +f[3]));
    }
    return out;
  }
  Range.prototype.getClientRects = function() {
    var rects = rangeRectList(this);
    rects.item = function(i) { return this[i] === undefined ? null : this[i]; };
    return rects;
  };
  Range.prototype.getBoundingClientRect = function() {
    var rects = rangeRectList(this);
    if (!rects.length) return new DOMRect(0, 0, 0, 0);
    var left = rects[0].x, top = rects[0].y;
    var right = left + rects[0].width, bottom = top + rects[0].height;
    for (var i = 1; i < rects.length; i++) {
      var r = rects[i];
      if (r.width === 0 && r.height === 0) continue;
      if (r.x < left) left = r.x;
      if (r.y < top) top = r.y;
      if (r.x + r.width > right) right = r.x + r.width;
      if (r.y + r.height > bottom) bottom = r.y + r.height;
    }
    return new DOMRect(left, top, right - left, bottom - top);
  };

  var GEOM = { clientTop: 0, clientLeft: 1, clientWidth: 2, clientHeight: 3,
               scrollLeft: 4, scrollTop: 5, scrollWidth: 6, scrollHeight: 7,
               offsetTop: 8, offsetLeft: 9, offsetWidth: 10, offsetHeight: 11 };
  function geomMetrics(el) {
    if (typeof __geomMetrics !== 'function') return null;
    var blob = __geomMetrics(el.__ref);
    if (!blob) return null;
    var f = String(blob).split(',');
    for (var i = 0; i < f.length; i++) f[i] = +f[i];
    return f;
  }
  var placesOfPoint = globalThis.__geomPlaces;
  delete globalThis.__geomPlaces;
  eventCore.placesOf = function(target, x, y) {
    if (!eventCore.isElement(target)) return null;
    var found = placesOfPoint(privateGet(formRefs, target), x, y);
    return found === '' ? null : applyDOMBrand(formParse, undefined, [found]);
  };
  function geomRects(el) {
    var out = [];
    if (typeof __geomRects !== 'function') return out;
    var blob = __geomRects(el.__ref);
    if (!blob) return out;
    var lines = String(blob).split('\n');
    for (var i = 0; i < lines.length; i++) {
      if (!lines[i]) continue;
      var f = lines[i].split(',');
      out.push(new DOMRect(+f[0], +f[1], +f[2], +f[3]));
    }
    return out;
  }
  Element.prototype.getClientRects = function() {
    var rects = geomRects(this);
    rects.item = function(i) { return this[i] === undefined ? null : this[i]; };
    return rects;
  };
  Element.prototype.getBoundingClientRect = function() {
    var rects = geomRects(this);
    if (!rects.length) return new DOMRect(0, 0, 0, 0);
    var left = rects[0].x, top = rects[0].y;
    var right = left + rects[0].width, bottom = top + rects[0].height;
    for (var i = 1; i < rects.length; i++) {
      var r = rects[i];
      if (r.x < left) left = r.x;
      if (r.y < top) top = r.y;
      if (r.x + r.width > right) right = r.x + r.width;
      if (r.y + r.height > bottom) bottom = r.y + r.height;
    }
    return new DOMRect(left, top, right - left, bottom - top);
  };
  function geomInteger(proto, name) {
    Object.defineProperty(proto, name, {
      configurable: true, enumerable: true,
      get: function() { var m = geomMetrics(this); return m ? Math.round(m[GEOM[name]]) : 0; }
    });
  }
  ['clientTop', 'clientLeft', 'clientWidth', 'clientHeight', 'scrollWidth', 'scrollHeight']
    .forEach(function(name) { geomInteger(Element.prototype, name); });
  function geomFinite(v) { v = Number(v); return isFinite(v) ? v : 0; }
  ['scrollLeft', 'scrollTop'].forEach(function(name) {
    Object.defineProperty(Element.prototype, name, {
      configurable: true, enumerable: true,
      get: function() { var m = geomMetrics(this); return m ? m[GEOM[name]] : 0; },
      set: function(v) {
        if (typeof __geomScroll !== 'function') return;
        v = geomFinite(v);
        if (name === 'scrollLeft') __geomScroll(this.__ref, v, 'keep');
        else __geomScroll(this.__ref, 'keep', v);
      }
    });
  });
  function scrollArgs(el, a, b, relative) {
    var x, y;
    if (a !== null && typeof a === 'object') { x = a.left; y = a.top; }
    else { x = a; y = b; }
    var left = x === undefined ? undefined : geomFinite(x);
    var top = y === undefined ? undefined : geomFinite(y);
    if (relative) {
      left = (left || 0) + el.scrollLeft;
      top = (top || 0) + el.scrollTop;
    }
    if (typeof __geomScroll === 'function') {
      __geomScroll(el.__ref, left === undefined ? 'keep' : left, top === undefined ? 'keep' : top);
    }
  }
  Element.prototype.scrollTo = function(a, b) { scrollArgs(this, a, b, false); };
  Element.prototype.scroll = Element.prototype.scrollTo;
  Element.prototype.scrollBy = function(a, b) { scrollArgs(this, a, b, true); };
  function installOffsetGeometry() {
    var htmlElementProto = htmlInterfaceConstructors.HTMLElement && htmlInterfaceConstructors.HTMLElement.prototype;
  if (htmlElementProto) {
    ['offsetTop', 'offsetLeft', 'offsetWidth', 'offsetHeight'].forEach(function(name) {
      geomInteger(htmlElementProto, name);
    });
    Object.defineProperty(htmlElementProto, 'offsetParent', {
      configurable: true, enumerable: true,
      get: function() {
        if (typeof __geomOffsetParent !== 'function') return null;
        var ref = __geomOffsetParent(this.__ref);
        return ref === undefined ? null : wrapNode(ref);
      }
    });
  }
  }
  Object.defineProperty(Document.prototype, 'scrollingElement', {
    configurable: true, enumerable: true,
    get: function() {
      if (this.compatMode === 'BackCompat') return this.body || null;
      return this.documentElement;
    }
  });

  setClassString(Range.prototype, 'Range');
  globalThis.Range = Range;

  var selectionRange = null;
  var selectionDirection = 'none';
  var selectionChangeQueued = false;
  var theSelection = null;

  function selectionProject() {
    if (typeof __selectionVisual !== 'function') return;
    if (!selectionRange || (selectionRange.__sc === selectionRange.__ec &&
                            selectionRange.__so === selectionRange.__eo)) {
      __selectionVisual();
      return;
    }
    __selectionVisual(selectionRange.__sc.__ref, selectionRange.__so >>> 0,
                      selectionRange.__ec.__ref, selectionRange.__eo >>> 0);
  }

  function selectionMayHaveChanged(range) {
    if (range !== selectionRange) return;
    selectionProject();
    queueSelectionChange();
  }

  function queueSelectionChange() {
    if (selectionChangeQueued) return;
    selectionChangeQueued = true;
    Promise.resolve().then(function() {
      selectionChangeQueued = false;
      try {
        fireAt(document, 'Event', 'selectionchange');
      } catch (_) {}
    });
  }

  function selectionSet(range, direction) {
    selectionRange = range;
    selectionDirection = range ? (direction || 'forward') : 'none';
    selectionProject();
    queueSelectionChange();
  }

  function Selection() { throw new TypeError('Illegal constructor'); }
  Selection.prototype = Object.create(Object.prototype);
  Object.defineProperty(Selection.prototype, 'constructor', {
    configurable: true, writable: true, value: Selection
  });
  function selectionAnchorIsEnd() { return selectionDirection === 'backward'; }
  Object.defineProperty(Selection.prototype, 'anchorNode', {
    configurable: true,
    get: function() {
      if (!selectionRange) return null;
      return selectionAnchorIsEnd() ? selectionRange.__ec : selectionRange.__sc;
    }
  });
  Object.defineProperty(Selection.prototype, 'anchorOffset', {
    configurable: true,
    get: function() {
      if (!selectionRange) return 0;
      return selectionAnchorIsEnd() ? selectionRange.__eo : selectionRange.__so;
    }
  });
  Object.defineProperty(Selection.prototype, 'focusNode', {
    configurable: true,
    get: function() {
      if (!selectionRange) return null;
      return selectionAnchorIsEnd() ? selectionRange.__sc : selectionRange.__ec;
    }
  });
  Object.defineProperty(Selection.prototype, 'focusOffset', {
    configurable: true,
    get: function() {
      if (!selectionRange) return 0;
      return selectionAnchorIsEnd() ? selectionRange.__so : selectionRange.__eo;
    }
  });
  Object.defineProperty(Selection.prototype, 'isCollapsed', {
    configurable: true,
    get: function() {
      return !selectionRange ||
             (selectionRange.__sc === selectionRange.__ec && selectionRange.__so === selectionRange.__eo);
    }
  });
  Object.defineProperty(Selection.prototype, 'rangeCount', {
    configurable: true, get: function() { return selectionRange ? 1 : 0; }
  });
  Object.defineProperty(Selection.prototype, 'type', {
    configurable: true,
    get: function() {
      if (!selectionRange) return 'None';
      return (selectionRange.__sc === selectionRange.__ec && selectionRange.__so === selectionRange.__eo)
        ? 'Caret' : 'Range';
    }
  });
  Object.defineProperty(Selection.prototype, 'direction', {
    configurable: true,
    get: function() { return selectionRange ? selectionDirection : 'none'; }
  });
  Selection.prototype.getRangeAt = function(index) {
    index = index >>> 0;
    if (!selectionRange || index !== 0) {
      throw new DOMException('no range at that index', 'IndexSizeError');
    }
    return selectionRange;
  };
  Selection.prototype.addRange = function(range) {
    if (!range || range.__sc === undefined) {
      throw new TypeError('addRange: argument is not a Range');
    }
    if (rootOf(range.__sc) !== document) return;
    if (selectionRange) return;
    selectionSet(range, 'forward');
  };
  Selection.prototype.removeRange = function(range) {
    if (range !== selectionRange) {
      throw new DOMException('range is not in the selection', 'NotFoundError');
    }
    selectionSet(null, 'none');
  };
  Selection.prototype.removeAllRanges = function() { selectionSet(null, 'none'); };
  Selection.prototype.empty = function() { selectionSet(null, 'none'); };
  function selectionCollapse(node, offset) {
    if (node === null || node === undefined) { selectionSet(null, 'none'); return; }
    requireNode(node, 'collapse: node');
    if (node.nodeType === 10) {
      throw new DOMException('node is a DocumentType', 'InvalidNodeTypeError');
    }
    offset = offset === undefined ? 0 : offset >>> 0;
    if (offset > nodeLengthOf(node)) {
      throw new DOMException('offset is past the end of the node', 'IndexSizeError');
    }
    if (rootOf(node) !== document) return;
    var range = new Range();
    setBothBP(range, node, offset, node, offset);
    selectionSet(range, 'forward');
  }
  Selection.prototype.collapse = function(node, offset) { selectionCollapse(node, offset); };
  Selection.prototype.setPosition = function(node, offset) { selectionCollapse(node, offset); };
  Selection.prototype.collapseToStart = function() {
    if (!selectionRange) {
      throw new DOMException('no selection', 'InvalidStateError');
    }
    selectionCollapse(selectionRange.__sc, selectionRange.__so);
  };
  Selection.prototype.collapseToEnd = function() {
    if (!selectionRange) {
      throw new DOMException('no selection', 'InvalidStateError');
    }
    selectionCollapse(selectionRange.__ec, selectionRange.__eo);
  };
  Selection.prototype.extend = function(node, offset) {
    requireNode(node, 'extend: node');
    if (rootOf(node) !== document) {
      throw new DOMException('node is not in the document', 'InvalidNodeTypeError');
    }
    if (!selectionRange) {
      throw new DOMException('no selection', 'InvalidStateError');
    }
    offset = offset === undefined ? 0 : offset >>> 0;
    if (offset > nodeLengthOf(node)) {
      throw new DOMException('offset is past the end of the node', 'IndexSizeError');
    }
    var anchorNode = selectionAnchorIsEnd() ? selectionRange.__ec : selectionRange.__sc;
    var anchorOffset = selectionAnchorIsEnd() ? selectionRange.__eo : selectionRange.__so;
    var range = new Range();
    if (bpPosition(node, offset, anchorNode, anchorOffset) === -1) {
      setBothBP(range, node, offset, anchorNode, anchorOffset);
      selectionSet(range, 'backward');
    } else {
      setBothBP(range, anchorNode, anchorOffset, node, offset);
      selectionSet(range, 'forward');
    }
  };
  Selection.prototype.setBaseAndExtent = function(anchorNode, anchorOffset, focusNode, focusOffset) {
    requireNode(anchorNode, 'setBaseAndExtent: anchorNode');
    requireNode(focusNode, 'setBaseAndExtent: focusNode');
    anchorOffset = anchorOffset >>> 0;
    focusOffset = focusOffset >>> 0;
    if (anchorOffset > nodeLengthOf(anchorNode) || focusOffset > nodeLengthOf(focusNode)) {
      throw new DOMException('offset is past the end of the node', 'IndexSizeError');
    }
    if (rootOf(anchorNode) !== document || rootOf(focusNode) !== document) return;
    var range = new Range();
    if (bpPosition(anchorNode, anchorOffset, focusNode, focusOffset) === 1) {
      setBothBP(range, focusNode, focusOffset, anchorNode, anchorOffset);
      selectionSet(range, 'backward');
    } else {
      setBothBP(range, anchorNode, anchorOffset, focusNode, focusOffset);
      selectionSet(range, 'forward');
    }
  };
  Selection.prototype.selectAllChildren = function(node) {
    requireNode(node, 'selectAllChildren: node');
    if (node.nodeType === 10) {
      throw new DOMException('node is a DocumentType', 'InvalidNodeTypeError');
    }
    if (rootOf(node) !== document) return;
    var range = new Range();
    setBothBP(range, node, 0, node, nodeLengthOf(node));
    selectionSet(range, 'forward');
  };
  Selection.prototype.deleteFromDocument = function() {
    if (selectionRange) selectionRange.deleteContents();
  };
  Selection.prototype.containsNode = function(node, allowPartial) {
    requireNode(node, 'containsNode: node');
    if (!selectionRange || rootOf(node) !== document) return false;
    if (allowPartial) return selectionRange.intersectsNode(node);
    var parent = node.parentNode;
    if (!parent) return false;
    var index = nodeIndex(node);
    return bpPosition(parent, index, selectionRange.__sc, selectionRange.__so) !== -1 &&
           bpPosition(parent, index + 1, selectionRange.__ec, selectionRange.__eo) !== 1;
  };
  Selection.prototype.getComposedRanges = function() {
    if (!selectionRange) return [];
    return [new StaticRange({
      startContainer: selectionRange.__sc, startOffset: selectionRange.__so,
      endContainer: selectionRange.__ec, endOffset: selectionRange.__eo
    })];
  };
  Selection.prototype.modify = function() {};
  Selection.prototype.toString = function() {
    return selectionRange ? rangeText(selectionRange) : '';
  };
  setClassString(Selection.prototype, 'Selection');
  globalThis.Selection = Selection;

  function getSelection() {
    if (!theSelection) theSelection = Object.create(Selection.prototype);
    return theSelection;
  }
  globalThis.getSelection = getSelection;
  if (globalThis.window) { globalThis.window.getSelection = getSelection; }

  globalThis.__selectionFromHost = function(scRef, so, ecRef, eo) {
    if (scRef === undefined || scRef === null) { selectionSet(null, 'none'); return; }
    var range = new Range();
    setBothBP(range, wrapNode(scRef), so >>> 0, wrapNode(ecRef), eo >>> 0);
    selectionRange = range;
    selectionDirection = 'forward';
    queueSelectionChange();
  };

  var nodeListItems = globalThis.__agentTimers.domNodeListItems;
  if (!nodeListItems) nodeListItems = globalThis.__agentTimers.domNodeListItems = new WeakMap();
  var nodeListBacking = gcWeakMapGet.bind(nodeListItems);
  var nodeListProxy = Proxy, nodeListHasOwn = Object.hasOwn;
  var nodeListDefine = Reflect.defineProperty, nodeListDelete = Reflect.deleteProperty;
  function NodeList() { throw new TypeError('Illegal constructor'); }
  function liveNodeListLength(node) {
    return typeof node === 'function' ? node() : +__childNodesCount(node.__ref);
  }
  function liveNodeListItem(node, index) {
    return typeof node === 'function' ? node(index) : childAt(node, index);
  }
  var nativeNodeListLength = makeNodeListLengthGetter &&
    makeNodeListLengthGetter(nodeListItems, liveNodeListLength);
  Object.defineProperty(NodeList.prototype, 'length', {
    configurable: true, enumerable: true,
    get: nativeNodeListLength || function() {
      var backing = nodeListBacking(this);
      if (typeof backing === 'number') return backing;
      if (backing) return liveNodeListLength(backing);
      throw new TypeError('Illegal invocation');
    }
  });
  NodeList.prototype.item = function item(index) {
    var backing = nodeListBacking(this);
    if (backing === undefined) throw new TypeError('Illegal invocation');
    if (!arguments.length) throw new TypeError('item requires an index');
    index = index >>> 0;
    if (typeof backing === 'number') return index < backing ? this[index] : null;
    return liveNodeListItem(backing, index);
  };
  ['entries', 'keys', 'values', 'forEach'].forEach(function(name) {
    NodeList.prototype[name] = Array.prototype[name];
  });
  Object.defineProperty(NodeList.prototype, Symbol.iterator, {
    configurable: true, writable: true, value: Array.prototype.values
  });
  Object.defineProperty(NodeList, 'prototype', { writable: false });
  setClassString(NodeList.prototype, 'NodeList');
  Object.defineProperty(globalThis, 'NodeList', { configurable: true, writable: true, value: NodeList });

  var staticNodeListMutations = {
    __proto__: null,
    defineProperty: function(target, key, descriptor) {
      return !isArrayIndex(key) && nodeListDefine(target, key, descriptor);
    },
    deleteProperty: function(target, key) {
      return !(isArrayIndex(key) && nodeListHasOwn(target, key)) && nodeListDelete(target, key);
    },
    preventExtensions: function() { return false; }
  };
  function makeStaticNodeList(items) {
    var target = domObjectCreate(NodeList.prototype);
    for (var i = 0; i < items.length; i++) {
      gcDefineProperty(target, i, { __proto__: null, value: items[i], enumerable: true, configurable: true });
    }
    var list = new nodeListProxy(target, staticNodeListMutations);
    privateSet(nodeListItems, list, items.length);
    return list;
  }

  var htmlCollectionItems = globalThis.__agentTimers.domHTMLCollectionItems;
  if (!htmlCollectionItems) htmlCollectionItems = globalThis.__agentTimers.domHTMLCollectionItems = new WeakMap();
  function HTMLCollection() { throw new TypeError('Illegal constructor'); }
  function htmlCollectionGetter(collection) {
    var getItems = privateGet(htmlCollectionItems, collection);
    if (!getItems) throw new TypeError('Illegal invocation');
    return getItems;
  }
  Object.defineProperty(HTMLCollection.prototype, 'length', {
    configurable: true, enumerable: true,
    get: function() { return htmlCollectionGetter(this)().length; }
  });
  HTMLCollection.prototype.item = function item(index) {
    var getItems = htmlCollectionGetter(this);
    if (arguments.length === 0) throw new TypeError('item requires an index');
    index = index >>> 0;
    var items = getItems();
    return index < items.length ? items[index] : null;
  };
  HTMLCollection.prototype.namedItem = function namedItem(name) {
    var getItems = htmlCollectionGetter(this);
    if (arguments.length === 0 || typeof name === 'symbol') throw new TypeError('namedItem requires a string');
    name = String(name);
    return name === '' ? null : namedMatch(getItems(), name);
  };
  Object.defineProperty(HTMLCollection.prototype, Symbol.iterator, {
    configurable: true, writable: true, value: Array.prototype.values
  });
  Object.defineProperty(HTMLCollection, 'prototype', { writable: false });
  setClassString(HTMLCollection.prototype, 'HTMLCollection');
  globalThis.HTMLCollection = HTMLCollection;

  var htmlAllCollectionItems = globalThis.__agentTimers.domHTMLAllCollectionItems;
  if (!htmlAllCollectionItems) {
    htmlAllCollectionItems = globalThis.__agentTimers.domHTMLAllCollectionItems = new WeakMap();
  }
  function HTMLAllCollection() { throw new TypeError('Illegal constructor'); }
  function htmlAllCollectionGetter(collection) {
    var getItems = privateGet(htmlAllCollectionItems, collection);
    if (!getItems) throw new TypeError('Illegal invocation');
    return getItems;
  }
  Object.defineProperties(HTMLAllCollection.prototype, Object.getOwnPropertyDescriptors({
    get length() { return htmlAllCollectionGetter(this)().length; },
    item() { return htmlAllItem(htmlAllCollectionGetter(this), arguments[0]); },
    namedItem(name) {
      var getItems = htmlAllCollectionGetter(this);
      if (arguments.length === 0) throw new TypeError('namedItem requires a string');
      return htmlAllNamedItem(getItems, collectionString(name));
    }
  }));
  Object.defineProperty(HTMLAllCollection, 'prototype', { writable: false });
  setClassString(HTMLAllCollection.prototype, 'HTMLAllCollection');
  if (globalThis.window === globalThis) {
    Object.defineProperty(globalThis, 'HTMLAllCollection', {
      configurable: true, writable: true, value: HTMLAllCollection
    });
  }

  installHtmlInterfaceTable();
  installOffsetGeometry();
  installShapeInterfaces();
  installTraversal();

  function isArrayIndex(k) {
    if (typeof k !== 'string') return false;
    var index = k >>> 0;
    return index !== 4294967295 && '' + index === k;
  }
  function collectionId(element) {
    return __getAttributeNS(element.__ref, '', 'id');
  }
  function collectionName(element) {
    return __namespaceURI(element.__ref) === XHTML_NS
      ? __getAttributeNS(element.__ref, '', 'name') : null;
  }
  function namedMatch(items, name) {
    if (name === '') return null;
    for (var i = 0; i < items.length; i++) {
      var element = items[i];
      if (collectionId(element) === name || collectionName(element) === name) return element;
    }
    return null;
  }
  function makeIndexedNamedCollection(prototype, getItems, itemValue, findNamedItem, visitNames, htmlAllTarget, setItem) {
    function virtualProperty(target, key) {
      if (isArrayIndex(key)) {
        var items = getItems();
        return +key < items.length ? itemValue(items[+key]) : undefined;
      }
      if (typeof key === 'string' && !(key in target)) {
        var item = findNamedItem(getItems(), key);
        return item ? itemValue(item) : undefined;
      }
    }
    var handler = {
      get: function(target, key, receiver) {
        return virtualProperty(target, key) || Reflect.get(target, key, receiver);
      },
      has: function(target, key) {
        return key in target || virtualProperty(target, key) !== undefined;
      },
      ownKeys: function(target) {
        var items = getItems();
        var keys = [];
        var seen = Object.create(null);
        function appendName(name) {
          if (name && !isArrayIndex(name) && !seen[name] && !(name in target)) {
            seen[name] = true;
            keys.push(name);
          }
        }
        for (var i = 0; i < items.length; i++) keys.push(String(i));
        for (var j = 0; j < items.length; j++) visitNames(items[j], appendName);
        return keys.concat(Reflect.ownKeys(target));
      },
      getOwnPropertyDescriptor: function(target, key) {
        var value = virtualProperty(target, key);
        if (value !== undefined) {
          return { value: value, writable: false, enumerable: isArrayIndex(key), configurable: true };
        }
        return Reflect.getOwnPropertyDescriptor(target, key);
      },
      set: function(target, key, value, receiver) {
        if (isArrayIndex(key)) {
          if (setItem) {
            setItem(+key, value);
            return true;
          }
          if (+key < getItems().length) return false;
        }
        return Reflect.set(target, key, value, receiver);
      },
      defineProperty: function(target, key, descriptor) {
        if (isArrayIndex(key)) {
          if (!setItem || !('value' in descriptor)) return false;
          setItem(+key, descriptor.value);
          return true;
        }
        if (typeof key === 'string' && !Reflect.getOwnPropertyDescriptor(target, key)
            && findNamedItem(getItems(), key)) return false;
        return Reflect.defineProperty(target, key, descriptor);
      },
      deleteProperty: function(target, key) {
        return virtualProperty(target, key) === undefined && Reflect.deleteProperty(target, key);
      },
      preventExtensions: function() { return false; }
    };
    if (htmlAllTarget === undefined) return new Proxy(Object.create(prototype), handler);
    var collection = makeHtmlDdaProxy && makeHtmlDdaProxy(htmlAllTarget, handler);
    return collection === undefined ? new Proxy(htmlAllTarget, handler) : collection;
  }
  function makeHtmlCollection(getItems) {
    return makeNamedCollection(HTMLCollection.prototype, getItems);
  }
  function makeNamedCollection(prototype, getItems, findNamed, setItem) {
    var collection = makeIndexedNamedCollection(prototype, getItems,
      function(element) { return element; }, findNamed || namedMatch,
      function(element, appendName) {
        appendName(collectionId(element));
        appendName(collectionName(element));
      }, undefined, setItem);
    privateSet(htmlCollectionItems, collection, getItems);
    if (findNamed) privateSet(collectionFinders, collection, findNamed);
    return collection;
  }
  var collectionFinders = new WeakMap();

  function collectionString(value) {
    if (typeof value === 'symbol') throw new TypeError('Cannot convert a Symbol to a DOMString');
    return userAgentString(value);
  }
  function htmlAllName(element) {
    var name = collectionName(element);
    if (name === null) return null;
    switch (__localName(element.__ref)) {
      case 'a': case 'button': case 'embed': case 'form': case 'frame': case 'frameset':
      case 'iframe': case 'img': case 'input': case 'map': case 'meta': case 'object':
      case 'select': case 'textarea':
        return name;
      default:
        return null;
    }
  }
  function htmlAllNamedItems(items, name) {
    return items.filter(function(element) {
      return collectionId(element) === name || htmlAllName(element) === name;
    });
  }
  function htmlAllNamedItem(getItems, name, items) {
    if (name === '') return null;
    var matches = htmlAllNamedItems(items || getItems(), name);
    if (matches.length < 2) return matches.length === 1 ? matches[0] : null;
    return makeHtmlCollection(function() { return htmlAllNamedItems(getItems(), name); });
  }
  function htmlAllItem(getItems, nameOrIndex) {
    if (nameOrIndex === undefined) return null;
    var key = collectionString(nameOrIndex);
    if (!isArrayIndex(key)) return htmlAllNamedItem(getItems, key);
    var items = getItems();
    return +key < items.length ? items[+key] : null;
  }
  function makeHtmlAllCollection(doc) {
    function getItems() {
      var items = [];
      queryTagNameNS(privateGet(formRefs, doc), '*', '*', function(ref) {
        items.push(wrapNode(ref));
      });
      return items;
    }
    var target = nameOrIndex => htmlAllItem(getItems, nameOrIndex);
    delete target.length;
    delete target.name;
    userAgentSetPrototypeOf(target, HTMLAllCollection.prototype);
    var collection = makeIndexedNamedCollection(HTMLAllCollection.prototype, getItems,
      function(item) { return item; },
      function(items, name) { return htmlAllNamedItem(getItems, name, items); },
      function(element, appendName) {
        appendName(collectionId(element));
        appendName(htmlAllName(element));
      }, target);
    privateSet(htmlAllCollectionItems, collection, getItems);
    return collection;
  }
  defineDocumentCollection('all', makeHtmlAllCollection);

  var childNodeLists = globalThis.__agentTimers.domChildNodeLists;
  if (!childNodeLists) childNodeLists = globalThis.__agentTimers.domChildNodeLists = new WeakMap();
  var labelLists = globalThis.__agentTimers.domLabelLists;
  if (!labelLists) labelLists = globalThis.__agentTimers.domLabelLists = new WeakMap();
  ['button','input','meter','output','progress','select','textarea'].forEach(function(kind) {
    gcDefineProperty(elementSubclassProto[kind], 'labels', {
      configurable: true, enumerable: true, get: function() {
        var ref = formInterfaceRef(this, kind);
        return nativeControlGet(ref, 'labelable') === 'true' ? labelsOf(this, ref) : null;
      }
    });
  });
  function labelsOf(control, ref) {
    return liveNodeList(control, labelLists, function(index) {
      if (index === undefined) return +nativeControlListCount(ref, 'labels');
      return wrapNode(nativeControlListItem(ref, 'labels', formToString(index)));
    });
  }
  function liveChildNodeList(node) { return liveNodeList(node, childNodeLists, node); }
  function liveNodeList(owner, lists, node, prototype) {
    var list = privateGet(lists, owner);
    if (list) return list;
    function supported(key) { return isArrayIndex(key) && +key < liveNodeListLength(node); }
    list = new nodeListProxy(domObjectCreate(prototype || NodeList.prototype), {
      __proto__: null,
      get: function(target, key, receiver) {
        if (isArrayIndex(key)) {
          var child = liveNodeListItem(node, +key);
          if (child) return child;
        }
        return Reflect.get(target, key, receiver);
      },
      has: function(target, key) { return supported(key) || Reflect.has(target, key); },
      ownKeys: function(target) {
        var count = liveNodeListLength(node), keys = [];
        for (var i = 0; i < count; i++) keys.push(String(i));
        return keys.concat(Reflect.ownKeys(target));
      },
      getOwnPropertyDescriptor: function(target, key) {
        if (supported(key)) return { __proto__: null, value: liveNodeListItem(node, +key), enumerable: true, configurable: true, writable: false };
        return Reflect.getOwnPropertyDescriptor(target, key);
      },
      set: function(target, key, value, receiver) {
        return !supported(key) && Reflect.set(target, key, value, receiver);
      },
      deleteProperty: function(target, key) { return !supported(key) && Reflect.deleteProperty(target, key); },
      defineProperty: staticNodeListMutations.defineProperty,
      preventExtensions: staticNodeListMutations.preventExtensions
    });
    privateSet(nodeListItems, list, node);
    privateSet(lists, owner, list);
    return list;
  }
  function rawChildNodes(node) {
    var n = +__childNodesCount(node.__ref);
    var out = [];
    for (var i = 0; i < n; i++) { out.push(wrapNode(__childNodesItem(node.__ref, String(i)))); }
    return out;
  }

  function DOMTokenList() {}
  DOMTokenList.prototype._toks = function() {
    var c = this.__el.getAttribute(this.__attr);
    return c ? c.trim().split(/\s+/).filter(function(s) { return s.length; }) : [];
  };
  DOMTokenList.prototype._write = function(a) { setContentAttribute(this.__el, this.__attr, a.join(' ')); };
  Object.defineProperty(DOMTokenList.prototype, 'length', {
    configurable: true, get: function() { return this._toks().length; }
  });
  Object.defineProperty(DOMTokenList.prototype, 'value', {
    configurable: true,
    get: function() { return this.__el.getAttribute(this.__attr) || ''; },
    set: function(v) { setContentAttribute(this.__el, this.__attr, String(v)); }
  });
  DOMTokenList.prototype.item = function(i) { var t = this._toks(); i = i >>> 0; return i < t.length ? t[i] : null; };
  DOMTokenList.prototype.contains = function(tok) { return this._toks().indexOf(String(tok)) !== -1; };
  var TOKEN_WHITESPACE = String.fromCharCode(32, 9, 10, 12, 13);
  function tokenHasWhitespace(tok) {
    for (var i = 0; i < tok.length; i++) {
      if (TOKEN_WHITESPACE.indexOf(tok.charAt(i)) !== -1) return true;
    }
    return false;
  }
  function tokenListValidate(args) {
    var out = [];
    for (var i = 0; i < args.length; i++) {
      var tok = String(args[i]);
      if (tok === '') throw new DOMException('The token provided must not be empty.', 'SyntaxError');
      if (tokenHasWhitespace(tok)) {
        throw new DOMException("The token '" + tok + "' contains whitespace.", 'InvalidCharacterError');
      }
      out.push(tok);
    }
    return out;
  }
  DOMTokenList.prototype.add = function() {
    var toks = tokenListValidate(arguments); var t = this._toks();
    for (var i = 0; i < toks.length; i++) { if (t.indexOf(toks[i]) === -1) t.push(toks[i]); }
    this._write(t);
  };
  DOMTokenList.prototype.remove = function() {
    var toks = tokenListValidate(arguments); var t = this._toks();
    for (var i = 0; i < toks.length; i++) { var x = t.indexOf(toks[i]); if (x !== -1) t.splice(x, 1); }
    this._write(t);
  };
  DOMTokenList.prototype.toggle = function(tok, force) {
    tok = tokenListValidate([tok])[0]; var t = this._toks(); var has = t.indexOf(tok) !== -1;
    if (force === true || (force === undefined && !has)) { if (!has) { t.push(tok); this._write(t); } return true; }
    if (has) { t.splice(t.indexOf(tok), 1); this._write(t); }
    return false;
  };
  DOMTokenList.prototype.replace = function(oldT, newT) {
    var toks = tokenListValidate([oldT, newT]);
    oldT = toks[0]; newT = toks[1]; var t = this._toks(); var i = t.indexOf(oldT);
    if (i === -1) return false;
    if (t.indexOf(newT) !== -1 && newT !== oldT) { t.splice(i, 1); } else { t[i] = newT; }
    this._write(t); return true;
  };
  DOMTokenList.prototype.supports = function() { return true; };
  DOMTokenList.prototype.forEach = function(cb, thisArg) { var t = this._toks(); for (var i = 0; i < t.length; i++) cb.call(thisArg, t[i], i, this); };
  DOMTokenList.prototype.values = function() { var t = this._toks(); var i = 0; var o = { next: function() { return i < t.length ? { value: t[i++], done: false } : { value: undefined, done: true }; } }; o[Symbol.iterator] = function() { return o; }; return o; };
  DOMTokenList.prototype.keys = function() { var t = this._toks(); var i = 0; var o = { next: function() { return i < t.length ? { value: i++, done: false } : { value: undefined, done: true }; } }; o[Symbol.iterator] = function() { return o; }; return o; };
  DOMTokenList.prototype.entries = function() { var t = this._toks(); var i = 0; var o = { next: function() { return i < t.length ? { value: [i, t[i++]], done: false } : { value: undefined, done: true }; } }; o[Symbol.iterator] = function() { return o; }; return o; };
  DOMTokenList.prototype[Symbol.iterator] = DOMTokenList.prototype.values;
  DOMTokenList.prototype[Symbol.toStringTag] = 'DOMTokenList';
  DOMTokenList.prototype.toString = function() { return this.value; };
  globalThis.DOMTokenList = DOMTokenList;
  function makeDOMTokenList(el, attr) {
    var inst = Object.create(DOMTokenList.prototype);
    inst.__el = el; inst.__attr = attr;
    return new Proxy(inst, {
      get: function(t, k) {
        if (isArrayIndex(k)) { var toks = t._toks(); var i = +k; return i < toks.length ? toks[i] : undefined; }
        return t[k];
      },
      has: function(t, k) { if (isArrayIndex(k)) return (+k) < t._toks().length; return k in t; },
      ownKeys: function(t) { var toks = t._toks(); var keys = []; for (var i = 0; i < toks.length; i++) keys.push(String(i)); return keys; },
      getOwnPropertyDescriptor: function(t, k) {
        if (isArrayIndex(k)) { var toks = t._toks(); var i = +k; if (i < toks.length) return { value: toks[i], writable: false, enumerable: true, configurable: true }; return undefined; }
        return Object.getOwnPropertyDescriptor(t, k);
      }
    });
  }

  function installReflectedAttributes(proto, attrs) {
    function parseHtmlLong(s) {
      if (s === null || s === undefined) return null;
      var m = /^[ \t\n\f\r]*([+-]?[0-9]+)/.exec(String(s));
      if (!m) return null;
      var value = parseInt(m[1], 10);
      return value === 0 ? 0 : value;
    }
    function parseHtmlUnsignedLong(s) {
      if (s === null || s === undefined) return null;
      var m = /^[ \t\n\f\r]*([0-9]+)/.exec(String(s));
      return m ? parseInt(m[1], 10) : null;
    }
    function parseHtmlDouble(s) {
      if (s === null || s === undefined) return null;
      var m = /^[ \t\n\f\r]*([+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?)/.exec(String(s));
      if (!m) return null;
      var n = +m[1];
      return isFinite(n) ? (n === 0 ? 0 : n) : null;
    }
    function toDouble(v) {
      var n = +v;
      if (!isFinite(n)) throw new TypeError('Value must be finite');
      return n;
    }
    function parseBoundedUnsigned(s, max) {
      var match = s === null ? null : /^[ \t\n\f\r]*([+-]?)([0-9]+)/.exec(String(s));
      if (!match) return null;
      var parsed = 0, digits = match[2];
      for (var i = 0; i < digits.length; i++) {
        parsed = Math.min(max + 1, parsed * 10 + digits.charCodeAt(i) - 48);
      }
      return match[1] === '-' && parsed !== 0 ? null : parsed;
    }
    function toLong(v) {
      v = Number(v);
      if (!isFinite(v)) return 0;
      return (v < 0 ? Math.ceil(v) : Math.floor(v)) | 0;
    }
    function toUnsignedLong(v) {
      v = Number(v);
      if (!isFinite(v) || v < 0) return 0;
      return Math.floor(v) >>> 0;
    }
    function def(idl, kind, attr, keywords, miss, invalid, range, readonly) {
      attr = (attr || idl).toLowerCase();
      var desc = { configurable: true, enumerable: true };
      if (kind === 'fv' || kind === 'fc') {
        desc.get = function() { var value = __formControlGet(this.__ref, kind === 'fc' ? 'checked' : 'value'); return kind === 'fc' ? value === 'true' : value === null ? '' : value; };
        desc.set = function(value) { formControlError(__formControlSet(this.__ref, kind === 'fc' ? 'checked' : 'value', kind === 'fc' ? String(!!value) : value === null ? '' : String(value))); };
      } else if (kind === 'td') {
        desc.get = function() { return __formControlGet(this.__ref, 'defaultValue'); };
        desc.set = function(value) { this.textContent = String(value); };
      } else if (kind === 'it') {
        desc.get = function() { var value = asciiLower(this.getAttribute('type') || ''); return ['hidden','text','search','tel','url','email','password','date','month','week','time','datetime-local','number','range','color','checkbox','radio','file','submit','image','reset','button'].indexOf(value) >= 0 ? value : 'text'; };
        desc.set = function(value) { setContentAttribute(this, 'type', String(value)); };
      } else if (kind === 's' || kind === 's-null-empty') {
        desc.get = function() { var v = this.getAttribute(attr); return v === null ? '' : v; };
        desc.set = function(v) {
          setContentAttribute(this, attr, kind === 's-null-empty' && v === null ? '' : String(v));
        };
      } else if (kind === 'tc') {
        desc.get = function() { return this.textContent || ''; };
        desc.set = function(v) { this.textContent = String(v); };
      } else if (kind === 'b') {
        desc.get = function() { return this.hasAttribute(attr); };
        desc.set = function(v) { this.toggleAttribute(attr, !!v); };
      } else if (kind === 'e') {
        var kw = keywords || [];
        var missing = miss || '';
        var htmlEnum = invalid !== null && invalid !== undefined;
        var invalidDefault = htmlEnum ? invalid : missing;
        desc.get = function() {
          var v = this.getAttribute(attr);
          if (v === null) return missing;
          v = htmlEnum ? asciiLower(String(v)) : String(v).toLowerCase();
          return kw.indexOf(v) !== -1 ? v : invalidDefault;
        };
        desc.set = function(v) {
          if (htmlEnum && typeof v === 'symbol') throw new TypeError('Cannot convert a Symbol to a string');
          setContentAttribute(this, attr, String(v));
        };
      } else if (kind === 'l') {
        var longMissing = miss === null || miss === undefined ? -1 : toLong(miss);
        desc.get = function() { var n = parseHtmlLong(this.getAttribute(attr)); return n === null ? longMissing : n; };
        desc.set = function(v) { setContentAttribute(this, attr, String(toLong(v))); };
      } else if (kind === 'meter-double') {
        desc.get = function() {
          var element = this;
          function number(name, fallback) {
            var n = parseHtmlDouble(element.getAttribute(name));
            return n === null ? fallback : n;
          }
          var min = number('min', 0);
          if (idl === 'min') return min;
          var max = Math.max(min, number('max', 1));
          if (idl === 'max') return max;
          if (idl === 'low' || idl === 'high') {
            var low = Math.min(max, Math.max(min, number('low', min)));
            return idl === 'low' ? low : Math.min(max, Math.max(low, number('high', max)));
          }
          var candidate;
          if (idl === 'value') {
            candidate = number('value', 0);
          } else {
            var sum = min + max;
            var midpoint = isFinite(sum) ? sum / 2 : min / 2 + max / 2;
            candidate = number('optimum', midpoint);
          }
          return Math.min(max, Math.max(min, candidate));
        };
        desc.set = function(v) {
          setContentAttribute(this, attr, String(toDouble(v)));
        };
      } else if (kind === 'd-positive') {
        var doubleMissing = miss === null || miss === undefined ? 0 : +miss;
        desc.get = function() {
          var n = parseHtmlDouble(this.getAttribute(attr));
          return n !== null && n > 0 ? n : doubleMissing;
        };
        desc.set = function(v) {
          var n = toDouble(v);
          if (n > 0) setContentAttribute(this, attr, String(n));
        };
      } else if (kind === 'l-nonnegative') {
        var nonnegativeMissing = miss === null || miss === undefined ? -1 : toLong(miss);
        desc.get = function() {
          var n = parseBoundedUnsigned(this.getAttribute(attr), 2147483647);
          return n === null || n > 2147483647 ? nonnegativeMissing : n;
        };
        desc.set = function(v) {
          var n = (+v) | 0;
          if (n < 0) throw new DOMException('Value must be nonnegative', 'IndexSizeError');
          setContentAttribute(this, attr, String(n));
        };
      } else if (kind === 'input-dimension' || kind === 'ul' || kind === 'ul-bounded' || kind === 'ul-positive-fallback' || kind === 'ul-positive') {
        var unsignedMissing = miss === null || miss === undefined ? 0 : toUnsignedLong(miss);
        desc.get = kind === 'input-dimension' ? function() {
          if (asciiLower(__getAttribute(this.__ref, 'type') || '') !== 'image') return 0;
          var box = __geomContentBoxSize(this.__ref);
          if (box) {
            var dimensions = box.split(',');
            return Math.max(0, Math.floor(+(attr === 'width' ? dimensions[0] : dimensions[1])));
          }
          var parsed = parseBoundedUnsigned(__getAttribute(this.__ref, attr), 4294967295);
          return parsed === null || parsed > 4294967295 ? 0 : parsed;
        } : function() {
          if (kind !== 'ul') {
            var bounded = parseBoundedUnsigned(this.getAttribute(attr), 2147483647);
            var minimum = kind === 'ul-bounded' ? 0 : 1;
            return bounded === null || bounded < minimum || bounded > 2147483647 ? unsignedMissing : bounded;
          }
          if (!range) { var n = parseHtmlUnsignedLong(this.getAttribute(attr)); return n === null ? unsignedMissing : n; }
          var parsed = parseBoundedUnsigned(this.getAttribute(attr), range[1]);
          if (parsed === null) {
            return miss === null || miss === undefined ? range[0] : unsignedMissing;
          }
          return Math.min(range[1], Math.max(range[0], parsed));
        };
        desc.set = function(v) {
          if (kind === 'ul' && !range) { setContentAttribute(this, attr, String(toUnsignedLong(v))); return; }
          var n = v >>> 0;
          if (kind === 'ul-positive' && n === 0) throw new DOMException('Value must be positive', 'IndexSizeError');
          setContentAttribute(this, attr, String(n > 2147483647 || (kind === 'ul-positive-fallback' && n === 0) ? unsignedMissing : n));
        };
      } else if (kind === 't') {
        desc.get = function() { return makeDOMTokenList(this, attr); };
        desc.set = function(v) { setContentAttribute(this, attr, String(v)); };
      } else if (kind === 'form-action') {
        desc.get = function() {
          var doc = ownerDocumentOf(this);
          var v = this.getAttribute(attr);
          if (v === null || v === '') return readNodeBase(doc, 'document');
          return __parseDocumentUrl(doc.__ref, v, readNodeBase(doc, 'urlResolution'), 'href');
        };
        desc.set = function(v) { setContentAttribute(this, attr, toUSVString(v)); };
      } else if (kind === 'u') {
        desc.get = function() {
          if (attr === 'href' && this.localName === 'base' && this.namespaceURI === XHTML_NS) {
            var href = __getAttributeNS(this.__ref, '', attr) ?? '';
            var fallback = readNodeBase(this, 'fallback');
            try { return new URL(href, fallback).href; } catch (_) { return href; }
          }
          var v = this.getAttribute(attr);
          return v === null ? '' : __resolve_url(v);
        };
        desc.set = function(v) { setContentAttribute(this, attr, String(v)); };
      }
      if (readonly && kind !== 't') delete desc.set;
      if (desc.get || desc.set) Object.defineProperty(proto, idl, desc);
    }
    for (var i = 0; i < attrs.length; i++) {
      var a = attrs[i];
      def(a.idl, a.kind, a.attr, a.keywords || [], a.missing, a.invalid, a.range, !!a.readonly);
    }
  }

  function installTraversal() {
    var NodeFilter = {
      FILTER_ACCEPT: 1, FILTER_REJECT: 2, FILTER_SKIP: 3,
      SHOW_ALL: 0xFFFFFFFF, SHOW_ELEMENT: 0x1, SHOW_ATTRIBUTE: 0x2, SHOW_TEXT: 0x4,
      SHOW_CDATA_SECTION: 0x8, SHOW_PROCESSING_INSTRUCTION: 0x40, SHOW_COMMENT: 0x80,
      SHOW_DOCUMENT: 0x100, SHOW_DOCUMENT_TYPE: 0x200, SHOW_DOCUMENT_FRAGMENT: 0x400
    };
    globalThis.NodeFilter = NodeFilter;

    function filterNode(node, whatToShow, filter) {
      if (!((whatToShow >>> 0) & (1 << (node.nodeType - 1)))) return NodeFilter.FILTER_SKIP;
      if (!filter) return NodeFilter.FILTER_ACCEPT;
      return (typeof filter === 'function') ? filter(node) : filter.acceptNode(node);
    }

    function TreeWalker(root, whatToShow, filter) {
      this.root = root;
      this.whatToShow = whatToShow >>> 0;
      this.filter = filter || null;
      this.currentNode = root;
    }
    TreeWalker.prototype._f = function(n) { return filterNode(n, this.whatToShow, this.filter); };
    TreeWalker.prototype.parentNode = function() {
      var node = this.currentNode;
      while (node !== null && node !== this.root) {
        node = node.parentNode;
        if (node !== null && this._f(node) === 1) { this.currentNode = node; return node; }
      }
      return null;
    };
    TreeWalker.prototype._traverseChildren = function(first) {
      var node = first ? this.currentNode.firstChild : this.currentNode.lastChild;
      while (node !== null) {
        var result = this._f(node);
        if (result === 1) { this.currentNode = node; return node; }
        if (result === 3) {
          var child = first ? node.firstChild : node.lastChild;
          if (child !== null) { node = child; continue; }
        }
        while (node !== null) {
          var sibling = first ? node.nextSibling : node.previousSibling;
          if (sibling !== null) { node = sibling; break; }
          var parent = node.parentNode;
          if (parent === null || parent === this.root || parent === this.currentNode) return null;
          node = parent;
        }
      }
      return null;
    };
    TreeWalker.prototype.firstChild = function() { return this._traverseChildren(true); };
    TreeWalker.prototype.lastChild = function() { return this._traverseChildren(false); };
    TreeWalker.prototype._traverseSiblings = function(next) {
      var node = this.currentNode;
      if (node === this.root) return null;
      while (true) {
        var sibling = next ? node.nextSibling : node.previousSibling;
        while (sibling !== null) {
          node = sibling;
          var result = this._f(node);
          if (result === 1) { this.currentNode = node; return node; }
          sibling = next ? node.firstChild : node.lastChild;
          if (result === 2 || sibling === null) { sibling = next ? node.nextSibling : node.previousSibling; }
        }
        node = node.parentNode;
        if (node === null || node === this.root) return null;
        if (this._f(node) === 1) return null;
      }
    };
    TreeWalker.prototype.nextSibling = function() { return this._traverseSiblings(true); };
    TreeWalker.prototype.previousSibling = function() { return this._traverseSiblings(false); };
    TreeWalker.prototype.nextNode = function() {
      var node = this.currentNode;
      var result = 1;
      while (true) {
        while (result !== 2 && node.firstChild !== null) {
          node = node.firstChild;
          result = this._f(node);
          if (result === 1) { this.currentNode = node; return node; }
        }
        var temporary = node;
        var sibling = null;
        while (temporary !== null) {
          if (temporary === this.root) return null;
          sibling = temporary.nextSibling;
          if (sibling !== null) break;
          temporary = temporary.parentNode;
        }
        if (sibling === null) return null;
        node = sibling;
        result = this._f(node);
        if (result === 1) { this.currentNode = node; return node; }
      }
    };
    TreeWalker.prototype.previousNode = function() {
      var node = this.currentNode;
      while (node !== this.root) {
        var sibling = node.previousSibling;
        while (sibling !== null) {
          node = sibling;
          var result = this._f(node);
          while (result !== 2 && node.lastChild !== null) {
            node = node.lastChild;
            result = this._f(node);
          }
          if (result === 1) { this.currentNode = node; return node; }
          sibling = node.previousSibling;
        }
        if (node === this.root) return null;
        var parent = node.parentNode;
        if (parent === null) return null;
        node = parent;
        if (this._f(node) === 1) { this.currentNode = node; return node; }
      }
      return null;
    };
    globalThis.TreeWalker = TreeWalker;
    Document.prototype.createTreeWalker = function(root, whatToShow, filter) {
      return new TreeWalker(root, whatToShow === undefined ? 0xFFFFFFFF : whatToShow, filter);
    };

    function following(node, root) {
      if (node.firstChild) return node.firstChild;
      var n = node;
      while (n) {
        if (n === root) return null;
        if (n.nextSibling) return n.nextSibling;
        n = n.parentNode;
      }
      return null;
    }
    function preceding(node, root) {
      if (node === root) return null;
      if (node.previousSibling) {
        var n = node.previousSibling;
        while (n.lastChild) n = n.lastChild;
        return n;
      }
      return node.parentNode === root ? null : node.parentNode;
    }
    function NodeIterator(root, whatToShow, filter) {
      this.root = root;
      this.whatToShow = whatToShow >>> 0;
      this.filter = filter || null;
      this.referenceNode = root;
      this.pointerBeforeReferenceNode = true;
    }
    NodeIterator.prototype._traverse = function(next) {
      var node = this.referenceNode;
      var beforeNode = this.pointerBeforeReferenceNode;
      while (true) {
        if (next) {
          if (!beforeNode) { node = following(node, this.root); if (node === null) return null; }
          else { beforeNode = false; }
        } else {
          if (beforeNode) { node = preceding(node, this.root); if (node === null) return null; }
          else { beforeNode = true; }
        }
        if (filterNode(node, this.whatToShow, this.filter) === 1) {
          this.referenceNode = node;
          this.pointerBeforeReferenceNode = beforeNode;
          return node;
        }
      }
    };
    NodeIterator.prototype.nextNode = function() { return this._traverse(true); };
    NodeIterator.prototype.previousNode = function() { return this._traverse(false); };
    NodeIterator.prototype.detach = function() {};
    globalThis.NodeIterator = NodeIterator;
    Document.prototype.createNodeIterator = function(root, whatToShow, filter) {
      return new NodeIterator(root, whatToShow === undefined ? 0xFFFFFFFF : whatToShow, filter);
    };
  }

  var docRef = __documentRoot();
  var document = Object.create(Document.prototype);
  applyDOMBrand(addDOMNode, domNodes, [document]);
  document.__ref = docRef;
  document.nodeType = 9;
  readDocumentFormat(document);
  wrappers.set(docRef, document);
  applyDOMBrand(gcWeakMapSet, documentWindows, [document, eventCore.windowKey()]);
  registerBaseReader(document);
  registerDocumentCollections(document);
  installDocumentLocation(document);
  if (globalThis.window === globalThis) {
    var unforgeable = typeof __windowProxyGlobal === 'object' && __windowProxyGlobal
      ? __windowProxyGlobal : globalThis;
    Object.defineProperty(unforgeable, 'document', {
      enumerable: true,
      configurable: false,
      get: function() { return document; }
    });
  } else {
    globalThis.document = document;
  }

  globalThis.__rebindDocument = function() {
    if (domRegisterHooks && domRealmHooks) {
      domRegisterHooks(domRealmHooks);
      if (domAgentDispatch) domAgentDispatch('moActive', moRegistrationCount > 0);
    }
    var freshRef = __documentRoot();
    if (freshRef === docRef || freshRef === undefined || freshRef === null) {
      readDocumentFormat(document);
      return;
    }
    wrappers.delete(docRef);
    docRef = freshRef;
    document.__ref = docRef;
    readDocumentFormat(document);
    wrappers.set(docRef, document);
    registerBaseReader(document);
  };

  var installedFrameIndices = 0;
  var hasFrameElements = globalThis.__hasFrameElements;
  globalThis.__refreshFrameWindows = function() {
    drainHandlerChanges();
    if (!installedFrameIndices && hasFrameElements(docRef) === undefined) return;
    var frameElements;
    try { frameElements = document.querySelectorAll('iframe'); } catch (_) { frameElements = []; }
    for (var discoverIndex = 0; discoverIndex < frameElements.length; discoverIndex++) {
      if (typeof __frameWindow === 'function' && frameElements[discoverIndex].isConnected)
        __frameWindow(frameElements[discoverIndex].__ref);
    }
    for (var frameIndex = 0; frameIndex < installedFrameIndices; frameIndex++) {
      try { delete globalThis[String(frameIndex)]; } catch (_) {}
    }
    installedFrameIndices = 0;
    try { frameElements = document.querySelectorAll('iframe'); } catch (_) { frameElements = []; }
    for (var newIndex = 0; newIndex < frameElements.length; newIndex++) {
      (function(container) {
        Object.defineProperty(globalThis, String(installedFrameIndices), {
          configurable: true,
          enumerable: true,
          get: function() { return container.contentWindow; }
        });
      })(frameElements[newIndex]);
      installedFrameIndices += 1;
    }
  };

  (function nameWindowProperties() {
    var win = typeof __windowProxyGlobal === 'object' && __windowProxyGlobal
      ? __windowProxyGlobal : globalThis;
    var namedElement = globalThis.__namedElement, namedElements = globalThis.__namedElements;
    var reflect = { __proto__: null, get: Reflect.get, has: Reflect.has };
    var ownDescriptor = Object.getOwnPropertyDescriptor, getPrototype = Object.getPrototypeOf;
    var target = Object.create(globalThis.EventTarget.prototype), asking = false;
    setClassString(target, 'WindowProperties');
    function shadowed(key) {
      for (var holder = getPrototype(target); holder !== null; holder = getPrototype(holder)) {
        if (ownDescriptor(holder, key) !== undefined) return true;
      }
      return false;
    }
    function find(key) {
      var frame = installedFrameIndices ? __namedFrame(key) : undefined;
      var found = frame === undefined ? namedElement(docRef, key) : frame;
      if (found === undefined || shadowed(key)) return undefined;
      if (frame !== undefined) return frame;
      if (found !== 'several') return wrapNode(found);
      return makeHtmlCollection(function() {
        var items = [];
        namedElements(docRef, key, function(ref) { items.push(wrapNode(ref)); });
        return items;
      });
    }
    function namedObject(key) {
      if (typeof key !== 'string' || asking) return undefined;
      asking = true;
      try { return find(key); } finally { asking = false; }
    }
    var names = new Proxy(target, {
      __proto__: null,
      getOwnPropertyDescriptor: function(target, key) {
        var value = namedObject(key);
        return value === undefined ? ownDescriptor(target, key)
          : { value: value, writable: true, enumerable: false, configurable: true };
      },
      has: function(target, key) { return namedObject(key) !== undefined || reflect.has(target, key); },
      get: function(target, key, receiver) {
        var value = namedObject(key);
        return value === undefined ? reflect.get(target, key, receiver) : value;
      },
      defineProperty: function() { return false; },
      deleteProperty: function() { return false; },
      preventExtensions: function() { return false; },
      setPrototypeOf: function(target, value) { return value === getPrototype(target); }
    });
    class Window extends globalThis.EventTarget {
      constructor() { throw new TypeError('Illegal constructor'); }
    }
    userAgentSetPrototypeOf(Window.prototype, names);
    setClassString(Window.prototype, 'Window');
    Object.defineProperty(win, 'Window', { configurable: true, writable: true, value: Window });
    userAgentSetPrototypeOf(win, Window.prototype);
  })();

  function gcPolicy(clear, spec) {
    function existingWrapper(id) {
      var ref = domAgentDispatch
        ? domAgentDispatch('recordNode', id)
        : gcReflectNode(id);
      if (ref === undefined || ref === null) return null;
      return applyDOMBrand(gcWeakMapGet, wrappers, [ref]) || null;
    }
    function split(text, separator) {
      return applyDOMBrand(gcStringSplit, text, [separator]);
    }
    function indexOf(text, needle) {
      return applyDOMBrand(gcStringIndexOf, text, [needle]);
    }
    function slice(text, start) {
      return applyDOMBrand(gcStringSlice, text, [start]);
    }
    function clearWrapper(id) {
      if (!id) return;
      var w = existingWrapper(id);
      if (w) applyDOMBrand(gcWeakMapDelete, wrapperGroups, [w]);
    }
    function addGroupMember(arr, id) {
      if (!id) return;
      var w = existingWrapper(id);
      if (!w) return;
      var index = arr.length;
      applyDOMBrand(gcDefineProperty, undefined, [arr, '' + index, {
        __proto__: null,
        value: w, writable: true, enumerable: true, configurable: true
      }]);
      applyDOMBrand(gcWeakMapSet, wrapperGroups, [w, arr]);
    }

    var parts, i;
    if (typeof clear === 'string' && clear.length) {
      parts = split(clear, gcCommaSeparator);
      for (i = 0; i < parts.length; i++) {
        clearWrapper(parts[i]);
      }
    }
    if (typeof spec !== 'string' || !spec.length) return;
    var groups = split(spec, gcSemicolonSeparator);
    for (var g = 0; g < groups.length; g++) {
      var group = groups[g];
      var eq = indexOf(group, '=');
      if (eq >= 0) {
        var arr = [];
        parts = split(slice(group, eq + 1), gcCommaSeparator);
        for (i = 0; i < parts.length; i++) {
          addGroupMember(arr, parts[i]);
        }
      }
    }
  }

  globalThis.__dispatchHostEvent = function(rawId, type) {
    var node = wrapNode(__reflectNode(userAgentString(rawId)));
    if (!node) { return false; }
    type = userAgentString(type);
    pressPointer(type, node);
    return fireAt(node, 'Event', type, { __proto__: null, bubbles: true, cancelable: true });
  };
  globalThis.__dispatchScriptLoadError = function(rawId) {
    var node = wrapNode(__reflectNode(userAgentString(rawId)));
    return node ? fireAt(node, 'Event', 'error') : false;
  };
  globalThis.__dispatchFrameLoad = function(rawId) {
    var node = wrapNode(__reflectNode(userAgentString(rawId)));
    return node ? fireAt(node, 'Event', 'load') : false;
  };
  globalThis.__dispatchTransition = function(rawId, type, propertyName, elapsedTime) {
    var node = wrapNode(__reflectNode(userAgentString(rawId)));
    return node ? fireAt(node, 'TransitionEvent', userAgentString(type), { __proto__: null, bubbles: true,
      propertyName: userAgentString(propertyName), elapsedTime: userAgentNumber(elapsedTime) }) : false;
  };
  globalThis.__dispatchAnimation = function(rawId, type, animationName, elapsedTime) {
    var node = wrapNode(__reflectNode(userAgentString(rawId)));
    return node ? fireAt(node, 'AnimationEvent', userAgentString(type), { __proto__: null, bubbles: true,
      animationName: userAgentString(animationName), elapsedTime: userAgentNumber(elapsedTime) }) : false;
  };

  function hasNonPassiveListener(node, type) {
    return eventCore.hasNonPassive(node.__ref, type, windowKeyOf(node));
  }

  globalThis.__dispatchTouch = function(rawId, type, x, y, identifier) {
    var node = wrapNode(__reflectNode(userAgentString(rawId)));
    if (!node) { return false; }
    type = userAgentString(type);
    var lifted = type === 'touchend' || type === 'touchcancel';
    x = userAgentNumber(x);
    y = userAgentNumber(y);
    var touch = eventCore.makeTouch({ __proto__: null, identifier: userAgentNumber(identifier), target: node,
      clientX: x, clientY: y, pageX: x + eventCore.scrolled.x(), pageY: y + eventCore.scrolled.y(), screenX: x, screenY: y,
      force: lifted ? 0 : 1 });
    var active = lifted ? undefined : eventCore.touchList([touch]);
    return fireAt(node, 'TouchEvent', type, { __proto__: null, bubbles: true,
      cancelable: hasNonPassiveListener(node, type), view: globalThis,
      touches: active, targetTouches: active, changedTouches: eventCore.touchList([touch]) });
  };

  globalThis.__dispatchWheel = function(rawId, x, y, deltaX, deltaY, deltaMode) {
    var node = wrapNode(nativeFormReflect(userAgentString(rawId)));
    if (!node) { return false; }
    return fireAt(node, 'WheelEvent', 'wheel', { __proto__: null,
      bubbles: true, composed: true, cancelable: hasNonPassiveListener(node, 'wheel'), view: globalThis,
      clientX: userAgentNumber(x), clientY: userAgentNumber(y),
      screenX: userAgentNumber(x), screenY: userAgentNumber(y),
      deltaX: userAgentNumber(deltaX), deltaY: userAgentNumber(deltaY), deltaMode: userAgentNumber(deltaMode),
      wheelDeltaX: -userAgentNumber(deltaX) * 120, wheelDeltaY: -userAgentNumber(deltaY) * 120 });
  };

  Object.defineProperty(globalThis, 'frames', {
    enumerable: true, configurable: true,
    get: function () { return globalThis.window || globalThis; },
    set: function (value) {
      Object.defineProperty(globalThis, 'frames', {
        value: value, writable: true, enumerable: true, configurable: true
      });
    }
  });
  function childFrameElements() {
    try {
      return document.querySelectorAll('iframe');
    } catch (_) {
      return [];
    }
  }
  Object.defineProperty(globalThis, 'length', {
    configurable: true,
    enumerable: false,
    get: function() { return childFrameElements().length; },
    set: function(value) {
      Object.defineProperty(globalThis, 'length', {
        configurable: true, enumerable: true, writable: true, value: value
      });
    }
  });
  Object.defineProperty(globalThis, 'frameElement', {
    configurable: true,
    enumerable: false,
    get: function() { return null; }
  });

  (function() {
    var idl = globalThis.__webIdl;
    function dataOf(registry) {
      var data = privateGet(ceShared.registryData, registry);
      if (!data) idl.misused();
      return data;
    }
    function isConstructor(value) {
      try {
        new (new Proxy(value, { construct: function() { return {}; } }))();
        return true;
      } catch (_) {
        return false;
      }
    }
    function notSupported(message) { return new DOMException(message, 'NotSupportedError'); }
    function readDefinition(name, ctor, extension) {
      var prototype = ctor.prototype;
      if (!idl.isObject(prototype)) throw new TypeError('constructor prototype must be an object');
      var callbacks = { __proto__: null };
      function read(names) {
        names.forEach(function(name) { callbacks[name] = customElementCallback(prototype, name); });
      }
      read(['connectedCallback', 'disconnectedCallback', 'connectedMoveCallback', 'adoptedCallback',
        'attributeChangedCallback']);
      var observed = callbacks.attributeChangedCallback ? toDomStringSequence(ctor.observedAttributes) : [];
      var disabled = toDomStringSequence(ctor.disabledFeatures);
      var formAssociated = !!ctor.formAssociated;
      if (formAssociated) {
        read(['formAssociatedCallback', 'formResetCallback', 'formDisabledCallback', 'formStateRestoreCallback']);
      }
      return {
        __proto__: null, name: name, localName: extension === undefined ? name : extension, constructor: ctor,
        isBuiltIn: extension !== undefined, observedAttributes: observed, callbacks: callbacks,
        formAssociated: formAssociated, disabledFeatures: disabled, stack: []
      };
    }
    class CustomElementRegistry {
      constructor() {
        var registry = makeRegistry(String(ceShared.registries.length));
        registry.object = this;
        ceShared.registries.push(registry);
        privateSet(ceShared.registryData, this, registry);
        ceActivate();
      }
      define(name, constructor, options) {
        var registry = dataOf(this);
        idl.needArguments(arguments, 2, 'define');
        name = `${name}`;
        if (typeof constructor !== 'function') throw new TypeError('constructor must be a function');
        options = idl.dictionary(options, 'define');
        var extension = options && options.extends;
        if (extension !== undefined) extension = `${extension}`;
        if (!isConstructor(constructor)) throw new TypeError('constructor must be a constructor');
        if (!isValidCustomElementName(name)) throw customElementSyntaxError(name);
        if (registry.byName[name]) throw notSupported("'" + name + "' is defined already.");
        if (privateHas(registry.byConstructor, constructor)) {
          throw notSupported('The constructor is used by another definition.');
        }
        if (extension !== undefined) {
          if (registry.isScoped) throw notSupported('A scoped registry cannot extend built-in elements.');
          var builtIn = elementSubclassProto[extension];
          if (isValidCustomElementName(extension) || !builtIn || builtIn === htmlUnknownElementPrototype) {
            throw notSupported("'" + extension + "' cannot be extended.");
          }
        }
        if (registry.isRunning) throw notSupported('Another definition is being read.');
        registry.isRunning = true;
        var def;
        try {
          def = readDefinition(name, constructor, extension);
        } finally {
          registry.isRunning = false;
        }
        registry.byName[name] = def;
        privateSet(registry.byConstructor, constructor, def);
        ceShared.names[name] = true;
        ceActivate();
        ceDrainCandidates();
        ceRunScoped(function() {
          var isValue = def.isBuiltIn ? '=' + name : '', code = '=' + registry.code;
          var places = registry.isScoped ? registry.documents.map(nodeByRawId) : [document];
          places.forEach(function(place) {
            if (!place) return;
            var ref = privateGet(formRefs, place);
            ceRecords(nativeUpgradables(ref, '=' + def.localName, isValue, code), registry);
          });
          var waiting = registry.pending[name];
          delete registry.pending[name];
          if (waiting) waiting.resolve(constructor);
        }, null, []);
      }
      get(name) {
        var registry = dataOf(this);
        idl.needArguments(arguments, 1, 'get');
        var def = registry.byName[`${name}`];
        return def ? def.constructor : undefined;
      }
      getName(constructor) {
        var registry = dataOf(this);
        if (typeof constructor !== 'function') throw new TypeError('constructor must be a function');
        var def = privateGet(registry.byConstructor, constructor);
        return def ? def.name : null;
      }
      whenDefined(name) {
        try {
          var registry = dataOf(this);
          idl.needArguments(arguments, 1, 'whenDefined');
          name = `${name}`;
          if (!isValidCustomElementName(name)) throw customElementSyntaxError(name);
        } catch (error) {
          return Promise.reject(error);
        }
        if (registry.byName[name]) return Promise.resolve(registry.byName[name].constructor);
        var waiting = registry.pending[name];
        if (!waiting) {
          waiting = registry.pending[name] = {};
          waiting.promise = new Promise(function(resolve) { waiting.resolve = resolve; });
        }
        return waiting.promise;
      }
      upgrade(root) {
        var registry = dataOf(this);
        if (!privateSetHas(domNodes, root)) throw new TypeError('upgrade needs a node');
        ceRunScoped(function() {
          ceRecords(nativeUpgradables(privateGet(formRefs, root), '', '', '=' + registry.code), registry);
        }, null, []);
      }
      initialize(root) {
        var registry = dataOf(this);
        idl.needArguments(arguments, 1, 'initialize');
        var type = privateSetHas(domNodes, root) ? root.nodeType : 0;
        if (type !== 1 && type !== 9 && type !== 11) {
          throw new TypeError('initialize needs a document, a fragment or an element');
        }
        var doc = type === 9 ? root : ownerDocumentOf(root);
        if (!registry.isScoped && (type === 9 || registryOfDocument(doc) !== registry)) {
          throw notSupported('The registry belongs to a window.');
        }
        ceRunScoped(function() {
          var ref = privateGet(formRefs, root);
          ceRecords(nativeInitialize(ref, registry.code, inertMark(doc), privateGet(formRefs, doc)), registry);
        }, null, []);
      }
    }
    idl.expose(CustomElementRegistry);
    globalThis.customElements = Object.create(CustomElementRegistry.prototype);
    pageRegistry.object = globalThis.customElements;
    privateSet(ceShared.registryData, globalThis.customElements, pageRegistry);
    [Element, Document].forEach(function(owner) {
      Object.defineProperty(owner.prototype, 'customElementRegistry', Object.getOwnPropertyDescriptor({
        get customElementRegistry() {
          if (!privateSetHas(domNodes, this)) throw new TypeError('Illegal receiver');
          return registryObjectOf(this);
        }
      }, 'customElementRegistry'));
    });
  })();

  var handlerSlots = globalThis.__agentTimers.domHandlerSlots;
  if (!handlerSlots) handlerSlots = globalThis.__agentTimers.domHandlerSlots = new WeakMap();
  var handlerTypes = Object.create(null), windowHandlerTypes = Object.create(null);
  var takeHandlerChanges = globalThis.__ehTake;
  delete globalThis.__ehTake;
  var compileHandlerFunction = globalThis.Function;
  var windowListenerAdd = globalThis.EventTarget.prototype.addEventListener;
  var windowListenerRemove = globalThis.EventTarget.prototype.removeEventListener;
  var handlerPreventDefault = globalThis.Event.prototype.preventDefault;
  var scopedHandlers = (function() {
    try { return compileHandlerFunction('o', 'with(o){return a}')(Object.create({ a: 1 })) === 1; }
    catch (ex) { return false; }
  })();

  function reflectsToWindow(ref, type) {
    if (!windowHandlerTypes[type] || !ref || +formNodeType(ref) !== 1 || formNamespace(ref) !== XHTML_NS) return false;
    var name = nativeBodyLoadLocalName(ref);
    return name === 'body' || name === 'frameset';
  }
  function nativeOwnerDocumentOfRef(ref) {
    var root = ref;
    for (;;) {
      var parent = focusParent(root);
      if (!parent && +focusType(root) === 11) parent = focusShadowHost(root);
      if (!parent) break;
      root = parent;
    }
    if (+focusType(root) === 9) return wrapNode(root);
    return privateGet(ownerDocuments, wrapNode(ref)) ||
      privateGet(ownerDocuments, wrapNode(root)) || document;
  }
  function handlerPlatform(ref) {
    var owner = nativeOwnerDocumentOfRef(ref);
    return owner && privateGet(documentPlatforms, owner);
  }
  function handlerState(mode, ref) {
    var platform = handlerPlatform(ref);
    return platform ? platform.bodyLoadState(mode, ref) : 'inactive';
  }
  function handlerTarget(node, type) {
    var ref = privateGet(formRefs, node);
    if (!reflectsToWindow(ref, type)) return node;
    var platform = handlerPlatform(ref);
    return platform && platform.bodyLoadState('read', ref) !== 'inactive' ? platform.view : null;
  }
  function slotListener(target, type, listener, add) {
    var ref = privateGet(formRefs, target);
    if (ref) {
      if (add) eventCore.add(target, ref, type, listener);
      else eventCore.remove(target, ref, type, listener);
    } else {
      applyDOMBrand(add ? windowListenerAdd : windowListenerRemove, target, [type, listener]);
    }
  }
  function handlerSlot(target, type) {
    var slots = target && privateGet(handlerSlots, target);
    return (slots && slots[type]) || null;
  }
  function handlerValue(target, type) {
    var slot = handlerSlot(target, type);
    if (!slot) return null;
    return typeof slot.value === 'string' ? slot.compile(slot, target, type) : slot.value;
  }
  function compileHandler(slot, target, type) {
    var isWindow = target === bodyLoadWindow, element = slot.element, name = 'on' + type;
    var state = isWindow ? nativeBodyLoadState(docRef, 'read') : handlerState('read', privateGet(formRefs, element));
    if (state !== 'allowed') return null;
    var params = isWindow && type === 'error' ? 'event, source, lineno, colno, error' : 'event';
    try {
      var handler = compileHandlerFunction(params, slot.value);
      if (scopedHandlers && !isWindow) {
        var form = element.form && element.form.nodeType === 1 ? element.form : {};
        handler = compileHandlerFunction('__genetScope',
          'with(__genetScope[0]){with(__genetScope[1]){with(__genetScope[2]){' +
          'return function ' + name + '(' + params + '){\n' + slot.value + '\n};}}}')(
          [nativeOwnerDocumentOfRef(privateGet(formRefs, element)) || {}, form, element]);
      }
      gcDefineProperty(handler, 'name', { value: name, configurable: true });
      return slot.value = handler;
    } catch (error) {
      slot.value = null;
      if (reportListenerException) reportListenerException(error, undefined, name);
      return null;
    }
  }
  function setHandler(target, type, value, element) {
    if (!target) return;
    var slots = privateGet(handlerSlots, target), slot = slots && slots[type];
    if (value === null) {
      if (slot) {
        delete slots[type];
        slotListener(target, type, slot.listener, false);
      }
      return;
    }
    if (!slots) privateSet(handlerSlots, target, slots = { __proto__: null });
    if (slot) {
      slot.value = value; slot.element = element || null; slot.compile = compileHandler;
      return;
    }
    var listener = function(event) {
      drainHandlerChanges();
      var handler = handlerValue(target, type);
      if (typeof handler !== 'function') return;
      var cancel = false;
      if (type === 'error' && !privateGet(formRefs, target) && event && event.message !== undefined) {
        cancel = applyDOMBrand(handler, this,
          [event.message, event.filename, event.lineno, event.colno, event.error]) === true;
      } else {
        cancel = applyDOMBrand(handler, this, [event]) === false;
      }
      if (cancel) applyDOMBrand(handlerPreventDefault, event, []);
    };
    slots[type] = { value: value, element: element || null, compile: compileHandler, listener: listener };
    slotListener(target, type, listener, true);
  }

  function applyHandlerChange(line) {
    var f = applyDOMBrand(formSplit, line, ['\t']), type = f[1].slice(2);
    if (!handlerTypes[type]) return;
    var element = nodeByRawId(f[0]), ref = element && privateGet(formRefs, element);
    if (!ref || +formNodeType(ref) !== 1) return;
    var target = handlerTarget(element, type);
    if (!target) return;
    if (f[2] === '0') { setHandler(target, type, null); return; }
    var source = nativeReadContentAttribute(ref, '', f[1]);
    if (source === null) return;
    var state = handlerState('capture', ref);
    if (state === 'blocked' || state === 'disabled') return;
    setHandler(target, type, source, element);
  }
  var drainingHandlers = false;
  function drainHandlerChanges() {
    if (drainingHandlers || !takeHandlerChanges) return;
    drainingHandlers = true;
    try {
      var changes = takeHandlerChanges();
      if (!changes) return;
      var lines = applyDOMBrand(formSplit, changes, ['\n']);
      for (var i = 0; i < lines.length; i++) {
        try { applyHandlerChange(lines[i]); }
        catch (ex) { if (reportListenerException) reportListenerException(ex); }
      }
    } finally {
      drainingHandlers = false;
    }
  }
  eventCore.setHandlerSync(drainHandlerChanges);
  function handlerAttributeMutated(name) {
    if (name && (name[0] === 'o' || name[0] === 'O') && (name[1] === 'n' || name[1] === 'N')) drainHandlerChanges();
  }
  function drainHandlersOf(node) {
    drainHandlerChanges();
    var ref = privateGet(formRefs, node), platform = ref && handlerPlatform(ref);
    if (platform && platform.drainHandlerChanges !== drainHandlerChanges) platform.drainHandlerChanges();
  }
  function eraseListeners(target, ref) {
    eventCore.erase(target, ref);
    privateDelete(handlerSlots, target);
  }
  function eraseDocumentListeners(doc) {
    drainHandlerChanges();
    var nodes = moNodesById(listenerNodes(doc.__ref));
    for (var i = 0; i < nodes.length; i++) eraseListeners(nodes[i], nodes[i].__ref);
    var platform = privateGet(documentPlatforms, doc);
    if (platform) platform.eraseWindowListeners();
  }

  (function() {
    var WINDOW_REFLECTING = [
      'load', 'unload', 'resize', 'scroll', 'blur', 'focus', 'error',
      'hashchange', 'popstate', 'beforeunload', 'pagehide', 'pageshow',
      'message', 'messageerror', 'offline', 'online', 'storage', 'languagechange',
      'afterprint', 'beforeprint', 'rejectionhandled', 'unhandledrejection',
      'pagereveal', 'pageswap',
    ];
    var ELEMENT_HANDLERS = [
      'click', 'dblclick', 'auxclick', 'contextmenu',
      'mousedown', 'mouseup', 'mousemove', 'mouseover', 'mouseout', 'mouseenter', 'mouseleave',
      'pointerdown', 'pointerup', 'pointermove', 'pointerover', 'pointerout',
      'pointerenter', 'pointerleave', 'pointercancel', 'pointerrawupdate',
      'gotpointercapture', 'lostpointercapture',
      'keydown', 'keyup', 'keypress',
      'wheel',
      'input', 'change', 'beforeinput', 'submit', 'reset', 'select', 'invalid',
      'focusin', 'focusout', 'abort', 'cancel', 'close',
      'drag', 'dragstart', 'dragend', 'dragenter', 'dragover', 'dragleave', 'drop',
      'copy', 'cut', 'paste',
      'selectionchange', 'selectstart',
      'animationstart', 'animationiteration', 'animationend', 'animationcancel',
      'transitionstart', 'transitionrun', 'transitionend', 'transitioncancel',
      'toggle', 'beforetoggle', 'command', 'beforematch', 'scrollend', 'slotchange', 'formdata',
      'securitypolicyviolation', 'contextlost', 'contextrestored', 'cuechange',
      'canplay', 'canplaythrough', 'durationchange', 'emptied', 'ended', 'loadeddata',
      'loadedmetadata', 'loadstart', 'pause', 'play', 'playing', 'progress', 'ratechange',
      'seeked', 'seeking', 'stalled', 'suspend', 'timeupdate', 'volumechange', 'waiting',
    ];
    for (var w = 0; w < WINDOW_REFLECTING.length; w++) {
      handlerTypes[WINDOW_REFLECTING[w]] = windowHandlerTypes[WINDOW_REFLECTING[w]] = true;
    }
    for (var h = 0; h < ELEMENT_HANDLERS.length; h++) handlerTypes[ELEMENT_HANDLERS[h]] = true;
    function defineHandler(proto, type, resolveTarget) {
      gcDefineProperty(proto, 'on' + type, {
        configurable: true,
        get: function() {
          drainHandlersOf(this);
          return handlerValue(resolveTarget ? resolveTarget(this, type) : this, type);
        },
        set: function(v) {
          drainHandlersOf(this);
          setHandler(resolveTarget ? resolveTarget(this, type) : this, type,
            typeof v === 'function' || (v && typeof v === 'object') ? v : null);
        },
      });
    }
    for (var i = 0; i < ELEMENT_HANDLERS.length; i++) {
      defineHandler(Node.prototype, ELEMENT_HANDLERS[i], null);
    }
    for (var j = 0; j < WINDOW_REFLECTING.length; j++) {
      defineHandler(Node.prototype, WINDOW_REFLECTING[j], handlerTarget);
    }
    var all = ELEMENT_HANDLERS.concat(WINDOW_REFLECTING);
    function ownWindow() { return bodyLoadWindow; }
    for (var k = 0; k < all.length; k++) defineHandler(globalThis, all[k], ownWindow);
    defineHandler(Document.prototype, 'readystatechange', null);
    defineHandler(Document.prototype, 'visibilitychange', null);
    globalThis.__webIdl.secureOnly(Node.prototype, 'onpointerrawupdate');
    globalThis.__webIdl.secureOnly(globalThis, 'onpointerrawupdate');
  })();

  var XML_TYPES = {
    'text/xml': 1, 'application/xml': 1,
    'application/xhtml+xml': 1, 'image/svg+xml': 1
  };
  var nativeParseDocument = globalThis.__parseDocument;
  function parseDocument(source, type, response) {
    var doc = wrapNode(nativeParseDocument(String(source), type));
    if (doc) readDocumentFormat(doc, response);
    return doc;
  }
  if (globalThis.window === globalThis) globalThis.__domParseDocumentForFetch = function(source, type, url, lastModified) {
    return parseDocument(source, type, {
      url: url || 'about:blank',
      origin: privateGet(documentPlatforms, document).readOrigin(),
      lastModified: lastModified
    });
  };
  var parserDocuments = globalThis.__agentTimers.domParserDocuments;
  if (!parserDocuments) parserDocuments = globalThis.__agentTimers.domParserDocuments = new WeakMap();
  function DOMParser() {
    if (!(this instanceof DOMParser)) return new DOMParser();
    privateSet(parserDocuments, this, document);
  }
  DOMParser.prototype.parseFromString = function(source, type) {
    var creator = privateGet(parserDocuments, this);
    if (!creator) throw new TypeError('Illegal DOMParser receiver');
    type = String(type);
    if (type !== 'text/html' && !XML_TYPES[type]) {
      throw new TypeError("DOMParser.parseFromString: unsupported type '" + type + "'");
    }
    var platform = privateGet(documentPlatforms, creator);
    var response = {
      url: documentURL.call(creator),
      origin: platform ? platform.readOrigin() : 'null',
      lastModified: undefined
    };
    var doc = parseDocument(source, type, response);
    if (!doc) {
      var bad = newDocument('xml', type);
      readDocumentFormat(bad, response);
      var err = bad.createElementNS('http://www.mozilla.org/newlayout/xml/parsererror.xml', 'parsererror');
      err.textContent = 'XML parse error';
      bad.appendChild(err);
      return bad;
    }
    return doc;
  };
  setClassString(DOMParser.prototype, 'DOMParser');
  globalThis.DOMParser = DOMParser;

  function XMLSerializer() {
    if (!(this instanceof XMLSerializer)) return new XMLSerializer();
  }
  var XML_NS = 'http://www.w3.org/XML/1998/namespace';
  var XMLNS_NS = 'http://www.w3.org/2000/xmlns/';
  var xmlHtmlVoidElements = new Set([
    'area', 'base', 'basefont', 'bgsound', 'br', 'col', 'embed', 'frame', 'hr', 'img',
    'input', 'keygen', 'link', 'menuitem', 'meta', 'param', 'source', 'track', 'wbr'
  ]);
  function xmlEscape(text, inAttribute) {
    var out = String(text).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
    return inAttribute ? out.replace(/"/g, '&quot;').replace(/\t/g, '&#9;')
      .replace(/\n/g, '&#xA;').replace(/\r/g, '&#xD;') : out;
  }
  function xmlAttribute(name, value) {
    return ' ' + name + '="' + xmlEscape(value, true) + '"';
  }
  var xmlPatterns = null;
  function xmlPattern(name) {
    if (!xmlPatterns) {
      var astral = '[\\uD800-\\uDB7F][\\uDC00-\\uDFFF]';
      xmlPatterns = {
        name: new RegExp('^(?:[' + NAME_START + ']|' + astral + ')(?:[' + NAME_CHAR + ']|' + astral + ')*$'),
        forbidden: new RegExp('[\\0-\\x08\\x0B\\x0C\\x0E-\\x1F\\uFFFE\\uFFFF]|' +
          '[\\uD800-\\uDBFF](?![\\uDC00-\\uDFFF])|(?:[^\\uD800-\\uDBFF]|^)[\\uDC00-\\uDFFF]')
      };
    }
    return xmlPatterns[name];
  }
  function requireXml(state, holds, what) {
    if (state.wellFormed && !holds) {
      throw new DOMException('The ' + what + ' cannot be written as XML.', 'InvalidStateError');
    }
  }
  function requireXmlName(state, name, what) {
    requireXml(state, !state.wellFormed || (name.indexOf(':') === -1 && xmlPattern('name').test(name)), what);
  }
  function requireXmlText(state, text, what) {
    requireXml(state, !state.wellFormed || !xmlPattern('forbidden').test(text), what);
  }
  function assignXmlPrefix(scope, prefix, ns) {
    scope.delete(prefix);
    scope.set(prefix, ns);
  }
  function preferredXmlPrefix(scope, prefix, ns) {
    if (prefix && scope.get(prefix) === ns) return prefix;
    var candidate = null;
    scope.forEach(function(binding, name) { if (binding === ns) candidate = name; });
    return candidate;
  }
  function generateXmlPrefix(scope, state) {
    var prefix;
    do { prefix = 'ns' + state.nextPrefix++; } while (scope.has(prefix));
    return prefix;
  }
  function serializeXmlElement(node, defaultNs, inheritedScope, state) {
    var ns = node.namespaceURI;
    var name = node.localName;
    requireXmlName(state, name, 'element name');
    var scope = new Map(inheritedScope);
    var attrs = attributeRecords(node);
    var localPrefixes = new Set();
    var declaredDefault = null;
    for (var i = 0; i < attrs.length; i++) {
      var attr = attrs[i];
      attr.value = __getAttributeNS(node.__ref, nsArg(attr.ns), attr.local);
      requireXmlName(state, attr.local, 'attribute name');
      requireXml(state, attr.ns !== null || attr.local !== 'xmlns', 'attribute name');
      requireXmlText(state, attr.value, 'attribute value');
      if (attr.ns !== XMLNS_NS) continue;
      requireXml(state, attr.value !== XMLNS_NS && (attr.value !== '' || !attr.prefix),
        'namespace declaration');
      if (!attr.prefix) {
        declaredDefault = attr.value;
      } else if (attr.value !== XML_NS && attr.local !== 'xml' && attr.local !== 'xmlns') {
        if (scope.get(attr.local) !== attr.value) {
          assignXmlPrefix(scope, attr.local, attr.value);
          attr.emitDeclaration = true;
        }
        localPrefixes.add(attr.local);
      }
    }

    var declaration = '';
    var keepDefault = false;
    if (ns === XML_NS) {
      name = 'xml:' + name;
      keepDefault = true;
    } else if (ns !== defaultNs) {
      var prefix = ns && preferredXmlPrefix(scope, node.prefix, ns);
      if (node.prefix === 'xmlns') prefix = 'xmlns';
      if (!prefix && node.prefix) {
        prefix = localPrefixes.has(node.prefix) ? generateXmlPrefix(scope, state) : node.prefix;
        assignXmlPrefix(scope, prefix, ns);
        declaration = xmlAttribute('xmlns:' + prefix, ns);
      }
      if (prefix) {
        name = prefix + ':' + name;
        keepDefault = true;
      } else {
        defaultNs = ns;
        if (declaredDefault === (ns || '')) keepDefault = true;
        else declaration = xmlAttribute('xmlns', ns || '');
      }
    }
    if (keepDefault && declaredDefault !== null && declaredDefault !== XML_NS) {
      defaultNs = declaredDefault || null;
    }

    var out = '<' + name + declaration;
    for (var j = 0; j < attrs.length; j++) {
      var a = attrs[j];
      var attrPrefix = null;
      if (a.ns === XMLNS_NS) {
        if (a.prefix ? !a.emitDeclaration : !keepDefault || a.value === XML_NS) continue;
        attrPrefix = a.prefix;
      } else if (a.ns !== null) {
        attrPrefix = preferredXmlPrefix(scope, a.prefix, a.ns);
        if (!attrPrefix) {
          attrPrefix = a.prefix && !scope.has(a.prefix) ? a.prefix : generateXmlPrefix(scope, state);
          assignXmlPrefix(scope, attrPrefix, a.ns);
          out += xmlAttribute('xmlns:' + attrPrefix, a.ns);
        }
      } else if (a.local === 'xmlns') {
        continue;
      }
      out += xmlAttribute(attrPrefix ? attrPrefix + ':' + a.local : a.local, a.value);
    }

    var contents = ns === XHTML_NS ? templateContentsOf(node) || node : node;
    var children = rawChildNodes(contents);
    if (!children.length) {
      if (ns !== XHTML_NS) return out + '/>';
      if (xmlHtmlVoidElements.has(node.localName)) return out + ' />';
    }
    out += '>';
    for (var k = 0; k < children.length; k++) out += serializeXml(children[k], defaultNs, scope, state);
    return out + '</' + name + '>';
  }
  function serializeXml(node, defaultNs, scope, state) {
    switch (node.nodeType) {
      case 1: return serializeXmlElement(node, defaultNs, scope, state);
      case 3:
        requireXmlText(state, node.data, 'text');
        return xmlEscape(node.data, false);
      case 4:
        requireXmlText(state, node.data, 'text');
        return '<![CDATA[' + node.data + ']]>';
      case 7:
        requireXml(state, node.target.indexOf(':') === -1 && asciiLower(node.target) !== 'xml',
          'instruction target');
        requireXmlText(state, node.data, 'instruction');
        return '<?' + node.target + ' ' + node.data + '?>';
      case 8:
        requireXml(state, !/--|-$/.test(node.data), 'comment');
        requireXmlText(state, node.data, 'comment');
        return '<!--' + node.data + '-->';
      case 10: {
        requireXml(state, /^[ \r\nA-Za-z0-9\-'()+,.\/:=?;!*#@$_%]*$/.test(node.publicId), 'public identifier');
        requireXml(state, !/"[^]*'|'[^]*"/.test(node.systemId), 'system identifier');
        requireXmlText(state, node.systemId, 'system identifier');
        var doctype = '<!DOCTYPE ' + node.name;
        if (node.publicId) doctype += ' PUBLIC "' + node.publicId + '"';
        else if (node.systemId) doctype += ' SYSTEM';
        if (node.systemId) doctype += ' "' + node.systemId + '"';
        return doctype + '>';
      }
      case 9: case 11: {
        var body = '';
        var children = rawChildNodes(node);
        for (var j = 0; j < children.length; j++) body += serializeXml(children[j], defaultNs, scope, state);
        return body;
      }
      default: return '';
    }
  }
  function serializeWellFormed(nodes) {
    var state = { nextPrefix: 1, wellFormed: true };
    var scope = new Map([['xml', XML_NS]]);
    var out = '';
    for (var i = 0; i < nodes.length; i++) out += serializeXml(nodes[i], null, scope, state);
    return out;
  }
  function innerMarkup(node) {
    var host = node.nodeType === 11 ? hostIncludingParent(node) || node : node;
    if (isHtmlDocument(ownerDocumentOf(host))) return String(__getInnerHtml(node.__ref, markupView(node)));
    var contents = node.nodeType === 1 && node.namespaceURI === XHTML_NS && templateContentsOf(node);
    return serializeWellFormed(rawChildNodes(contents || node));
  }
  XMLSerializer.prototype.serializeToString = function(node) {
    if (!privateSetHas(domNodes, node)) {
      throw new TypeError('XMLSerializer.serializeToString requires a Node');
    }
    return serializeXml(node, null, new Map([['xml', XML_NS]]), { nextPrefix: 1 });
  };
  setClassString(XMLSerializer.prototype, 'XMLSerializer');

  function ShadowRoot() {
    throw new TypeError('Illegal constructor');
  }
  ShadowRoot.prototype = Object.create(DocumentFragment.prototype);
  ShadowRoot.prototype.constructor = ShadowRoot;
  setClassString(ShadowRoot.prototype, 'ShadowRoot');
  globalThis.ShadowRoot = ShadowRoot;

  function shadowInitOf(root) {
    var raw = __shadowInit(root.__ref);
    if (!raw) return null;
    var parts = String(raw).split(',');
    return {
      mode: parts[0],
      delegatesFocus: parts[1] === '1',
      clonable: parts[2] === '1',
      serializable: parts[3] === '1',
      slotAssignment: parts[4]
    };
  }

  function defineShadowRootField(name, read) {
    Object.defineProperty(ShadowRoot.prototype, name, {
      configurable: true,
      get: function() { var init = shadowInitOf(this); return init ? read(init) : undefined; }
    });
  }
  defineShadowRootField('mode', function(i) { return i.mode; });
  defineShadowRootField('delegatesFocus', function(i) { return i.delegatesFocus; });
  defineShadowRootField('clonable', function(i) { return i.clonable; });
  defineShadowRootField('serializable', function(i) { return i.serializable; });
  defineShadowRootField('slotAssignment', function(i) { return i.slotAssignment; });
  Object.defineProperty(ShadowRoot.prototype, 'host', {
    configurable: true,
    get: function() { return wrapNode(__shadowHost(this.__ref)); }
  });
  Object.defineProperty(ShadowRoot.prototype, 'innerHTML', {
    configurable: true,
    get: function() { return innerMarkup(this); },
    set: function(value) {
      moSetInnerHtml(this.__ref, value === null ? '' : `${value}`);
      if (ceShared.active && !nativeIsConnected(this.__ref)) upgradeWithin(this);
      flushSlotChanges();
    }
  });
  Object.defineProperty(ShadowRoot.prototype, 'customElementRegistry', Object.getOwnPropertyDescriptor({
    get customElementRegistry() {
      if (!privateSetHas(domNodes, this) || !isShadowRoot(this)) throw new TypeError('Illegal receiver');
      return registryObjectOf(this);
    }
  }, 'customElementRegistry'));
  Object.defineProperty(ShadowRoot.prototype, 'activeElement', {
    configurable: true, get: function() { return projectedFocus(privateGet(formRefs, this)); }
  });

  function isShadowRoot(node) {
    return node.nodeType === 11 && __shadowHost(node.__ref) !== null;
  }
  function shadowRootContaining(node) {
    var root = nodeTreeRoot(node);
    return root && isShadowRoot(root) ? root : null;
  }

  Element.prototype.attachShadow = function(init) {
    var def = ceShared.active ? definitionFor(this, privateGet(formRefs, this)) : null;
    if (def && def.disabledFeatures.indexOf('shadow') >= 0) {
      throw new DOMException('The definition of the element disables shadow roots.', 'NotSupportedError');
    }
    return attachShadowTo(this, init);
  };
  function attachShadowTo(host, init) {
    init = init || {};
    var mode = String(init.mode === undefined ? '' : init.mode);
    if (mode !== 'open' && mode !== 'closed') {
      throw new TypeError('attachShadow: mode must be open or closed');
    }
    var assignment = init.slotAssignment === undefined ? 'named' : String(init.slotAssignment);
    if (assignment !== 'named' && assignment !== 'manual') {
      throw new TypeError('attachShadow: slotAssignment must be named or manual');
    }
    var doc = ownerDocumentOf(host), given = init.customElementRegistry;
    var registry = given === undefined ? registryOfDocument(doc) : given === null ? null : givenRegistry(given, doc);
    var isReused = __shadowRoot(host.__ref) !== null;
    var result = __attachShadow(
      host.__ref, mode,
      init.delegatesFocus ? '1' : '0',
      init.clonable ? '1' : '0',
      init.serializable ? '1' : '0',
      assignment
    );
    if (typeof result === 'string') {
      if (result === 'TypeError') throw new TypeError('attachShadow: invalid init');
      throw new DOMException(
        'attachShadow: this element cannot host a shadow root', result);
    }
    var root = wrapNode(result);
    privateSet(ownerDocuments, root, doc);
    if (!isReused) setRegistry(root, doc, registry);
    flushSlotChanges();
    return root;
  }
  Object.defineProperty(Element.prototype, 'shadowRoot', {
    configurable: true,
    get: function() {
      var root = wrapNode(__shadowRoot(this.__ref));
      if (!root) return null;
      var init = shadowInitOf(root);
      return (init && init.mode === 'closed') ? null : root;
    }
  });

  Object.defineProperty(Node.prototype, 'assignedSlot', {
    configurable: true,
    get: function() {
      var slot = wrapNode(__assignedSlot(this.__ref));
      if (!slot) return null;
      var root = shadowRootContaining(slot);
      var init = root ? shadowInitOf(root) : null;
      return (init && init.mode === 'closed') ? null : slot;
    }
  });

  function slotAssignedNodes(slot) {
    var raw = String(__assignedNodes(slot.__ref));
    if (!raw) return [];
    var out = [];
    var parts = raw.split(',');
    for (var i = 0; i < parts.length; i++) {
      var node = nodeByRawId(parts[i]);
      if (node) out.push(node);
    }
    return out;
  }
  function installSlotInterface() {
    var Slot = globalThis.HTMLSlotElement;
    if (!Slot || !Slot.prototype) return;
    Slot.prototype.assignedNodes = function(options) {
      var nodes = slotAssignedNodes(this);
      if (!options || !options.flatten) return nodes;
      if (!nodes.length) nodes = rawChildNodes(this);
      var out = [];
      for (var i = 0; i < nodes.length; i++) {
        var node = nodes[i];
        if (node.nodeType === 1 && node.localName === 'slot') {
          var inner = node.assignedNodes({ flatten: true });
          for (var j = 0; j < inner.length; j++) out.push(inner[j]);
        } else {
          out.push(node);
        }
      }
      return out;
    };
    Slot.prototype.assignedElements = function(options) {
      return this.assignedNodes(options).filter(function(n) { return n.nodeType === 1; });
    };
    Slot.prototype.assign = function() {
      var refs = [];
      for (var i = 0; i < arguments.length; i++) {
        var node = arguments[i];
        if (node && node.__ref !== undefined) refs.push(String(__nodeRawId(node.__ref)));
      }
      __slotAssign(this.__ref, refs.join(','));
      flushSlotChanges();
    };
  }

  function flushSlotChanges() {
    var raw = String(__takeSlotChanges());
    if (!raw) return;
    var parts = raw.split(',');
    for (var i = 0; i < parts.length; i++) {
      var slot = nodeByRawId(parts[i]);
      if (slot) fireAt(slot, 'Event', 'slotchange', { __proto__: null, bubbles: true });
    }
  }
  globalThis.__flushSlotChanges = flushSlotChanges;

  function installTemplateInterface() {
    var Template = globalThis.HTMLTemplateElement;
    if (!Template || !Template.prototype) return;
    Object.defineProperty(Template.prototype, 'content', {
      configurable: true,
      get: function() {
        var fragment = templateContentsOf(this);
        if (fragment && !ownerDocuments.get(fragment)) {
          var inertDocument = wrapNode(__templateOwnerDocument(fragment.__ref));
          readDocumentFormat(inertDocument);
          ownerDocuments.set(fragment, inertDocument);
        }
        return fragment;
      }
    });
    Object.defineProperty(Template.prototype, 'innerHTML', {
      configurable: true,
      get: function() {
        var fragment = this.content;
        return fragment ? innerMarkup(fragment) : '';
      },
      set: function(html) {
        var fragment = this.content;
        if (fragment) moSetInnerHtml(fragment.__ref, html === null ? '' : `${html}`);
      }
    });
  }

  var markupIdl = globalThis.__webIdl, nativeGetHtml = globalThis.__getHTML;
  function getHTMLOf(node, options) {
    options = markupIdl.dictionary(options, 'getHTML') || {};
    var include = options.serializableShadowRoots ? '1' : '0', roots = options.shadowRoots;
    roots = roots === undefined ? [] : markupIdl.list(roots, function(root) {
      if (!privateSetHas(domNodes, root) || !isShadowRoot(root)) throw new TypeError('shadowRoots holds another object');
      return root.__ref;
    });
    return String(ceApply(nativeGetHtml, undefined, [node.__ref, include, markupView(node)].concat(roots)));
  }
  Element.prototype.getHTML = function(options) { return getHTMLOf(this, options); };
  ShadowRoot.prototype.getHTML = function(options) { return getHTMLOf(this, options); };
  Element.prototype.setHTMLUnsafe = function(html) {
    this.innerHTML = String(html);
    __realizeDeclarativeShadow(this.__ref);
    if (ceShared.active && !nativeIsConnected(this.__ref)) upgradeWithin(this);
    flushSlotChanges();
  };
  ShadowRoot.prototype.setHTMLUnsafe = Element.prototype.setHTMLUnsafe;

  globalThis.__cloneShadowRootInto = function(source, copy, copyDocument, how) {
    var root = wrapNode(__shadowRoot(source.__ref));
    if (!root) return;
    var init = shadowInitOf(root);
    if (!init || !init.clonable) return;
    var cloned = attachShadowTo(copy, {
      mode: init.mode,
      delegatesFocus: init.delegatesFocus,
      clonable: true,
      serializable: init.serializable,
      slotAssignment: init.slotAssignment
    });
    how = how.slice(0, 2);
    nativeCopyShadow(root.__ref, cloned.__ref, how);
    var kids = root.childNodes;
    for (var i = 0; i < kids.length; i++) {
      appendQuietly(cloned, globalThis.__cloneNodeInto(kids[i], copyDocument, true, how));
    }
  };

  function prepareScriptsAfterInsertion(parent, roots) {
    if (domAgentDispatch && parent && parent.__ref !== undefined) {
      return domAgentDispatch('prepareScripts', parent.__ref, parent, roots);
    }
    return prepareScriptsAfterInsertionLocal(parent, roots);
  }
  function prepareScriptsAfterInsertionLocal(parent, roots) {
    var found = '';
    function look(node, withDescendants) {
      var ids = node && node.__ref !== undefined ? scriptsToPrepare(node.__ref, withDescendants) : '';
      if (ids) found += found ? ',' + ids : ids;
    }
    look(parent, '');
    for (var i = 0; roots && i < roots.length; i++) look(roots[i], '1');
    if (!found) return;
    var ids = applyDOMBrand(formSplit, found, [',']);
    for (var j = 0; j < ids.length; j++) scriptPrepare(ids[j], '');
  }
  function refuseMarkup() {
    throw new DOMException('A custom element is being created', 'InvalidStateError');
  }
  function openMarkupStream(doc) {
    eraseDocumentListeners(doc);
    __docOpen(doc.__ref);
    __rebindDocument();
    __refreshFrameWindows();
  }
  function writeMarkup(doc, text) {
    var answer = __docMayWrite(doc.__ref);
    if (answer === 'refused') refuseMarkup();
    if (answer === '') return;
    if (answer === 'open') openMarkupStream(doc);
    __docWrite(text, doc.__ref);
    __rebindDocument();
    __refreshFrameWindows();
  }
  function requireMarkupStream(doc) {
    if (!isHtmlDocument(doc)) {
      throw new DOMException('An XML document has no markup stream to write to.', 'InvalidStateError');
    }
  }
  Document.prototype.open = function() {
    if (arguments.length >= 3) {
      throw new DOMException('document.open(url, name, features) is not supported',
                             'NotSupportedError');
    }
    requireMarkupStream(this);
    var answer = __docMayOpen(this.__ref);
    if (answer === 'refused') refuseMarkup();
    if (answer !== '') openMarkupStream(this);
    return this;
  };
  Document.prototype.close = function() {
    requireMarkupStream(this);
    if (__docMayOpen(this.__ref) === 'refused') refuseMarkup();
    __docClose(this.__ref);
    __rebindDocument();
    __refreshFrameWindows();
  };
  Document.prototype.write = function() {
    var text = '';
    for (var i = 0; i < arguments.length; i++) text += String(arguments[i]);
    requireMarkupStream(this);
    writeMarkup(this, text);
  };
  Document.prototype.writeln = function() {
    var text = '';
    for (var i = 0; i < arguments.length; i++) text += String(arguments[i]);
    requireMarkupStream(this);
    writeMarkup(this, text + '\n');
  };
  Object.defineProperty(Document.prototype, 'currentScript', {
    configurable: true,
    get: function() { return wrapNode(__currentScript()); }
  });

  globalThis.__ceDefinedNames = function() {
    var lines = '';
    [pageRegistry].concat(ceShared.registries).forEach(function(registry) {
      for (var name in registry.byName) {
        var def = registry.byName[name];
        var refuses = !def.isBuiltIn && def.disabledFeatures.indexOf('shadow') >= 0;
        lines += registry.code + '\t' + name + '\t' + (refuses ? '1' : '0') + '\n';
      }
    });
    return lines;
  };
  function buildParsed(id) {
    var handle = nativeReflectNode(id), local = __localName(handle), el;
    var registry = registryOfCode(nativeRegistry(handle), document);
    var def = lookUpDefinition(registry, local, nativeIsValue(handle));
    if (def && !def.isBuiltIn) {
      el = constructAutonomous(document, __prefix(handle) || null, local, def, registry);
    } else {
      el = wrapNode(handle);
      if (def) upgradeBuiltIn(el, def);
    }
    nativeFinishParsed(privateGet(formRefs, el));
  }
  globalThis.__ceBuildParsed = function(id) {
    drainHandlerChanges();
    ceRunScoped(buildParsed, null, [id]);
  };
  globalThis.__ceInsertParsed = function() {
    drainHandlerChanges();
    ceRunScoped(nativeFinishParsed, undefined, []);
  };

  installSlotInterface();
  installTemplateInterface();

  globalThis.XMLSerializer = XMLSerializer;

  function dispatchUserAgentEvent(target, type, bubbles) {
    var given = { __proto__: null, bubbles: !!bubbles };
    pressPointer(type, target);
    if (target !== globalThis) return fireAt(target, 'Event', type, given);
    return eventCore.fire(globalThis, 'Event', type, given, document);
  }

  function privateElementRef(node) {
    if (!applyDOMBrand(formNodeHas, domNodes, [node])) throw new formTypeError('Illegal HTMLElement receiver');
    var ref = applyDOMBrand(gcWeakMapGet, formRefs, [node]);
    if (formNamespace(ref) !== XHTML_NS || +formNodeType(ref) !== 1) throw new formTypeError('Expected HTMLElement');
    return ref;
  }
  var forcedFocus = false, focusedChild = null, toldFrame = false;
  globalThis.__flushAutofocus = function(raw) {
    if (!currentFocus()) changeFocus(nativeFormReflect(raw));
  };
  function currentFocus() {
    if (hostFocusedRef && !layers.keepsFocus && !nativeControlGet(hostFocusedRef, forcedFocus ? 'focus:available' : 'focus:current')) {
      if (focusedChild) focusFact(docRef, 'leave');
      setFocusRef(null);
      if (formBindings) formBindings.blur();
    }
    return hostFocusedRef;
  }
  function hostFocusCurrent(node) {
    var ref = privateGet(formRefs, node);
    return !!ref && currentFocus() === ref;
  }
  function fireFocus(ref, type, related, bubbles, source) {
    if (related && nativeOwnerDocumentOfRef(ref) !== nativeOwnerDocumentOfRef(related)) related = null;
    fireAt(wrapNode(ref), 'FocusEvent', type,
      { __proto__: null, bubbles: bubbles, composed: true, relatedTarget: wrapNode(related), view: globalThis }, source);
  }
  function focusPlatform(ref) {
    var owner = nativeOwnerDocumentOfRef(ref);
    return owner && privateGet(documentPlatforms, owner);
  }
  function blurElement(ref, element) {
    if (currentFocus() === ref || projectedFocus(docRef) === element) changeFocus(null, 'script');
  }
  function finishEdit(ref) {
    if (nativeControlGet(ref, 'edit:composing')) {
      formsDOM.hostComposition(wrapNode(ref), { __proto__: null, phase: 'compositionend', text: '' });
    }
    if (nativeControlGet(ref, 'edit:commit')) formsDOM.hostChange(wrapNode(ref));
  }
  function platformOfDocument(ref) {
    return ref && privateGet(documentPlatforms, wrapNode(ref));
  }
  function focusPath(here) {
    var path = [];
    while (here) {
      var frame = focusFact(here.focusDocument(), 'around');
      path[path.length] = { __proto__: null, place: here, frame: frame };
      here = frame && focusPlatform(frame);
    }
    return path;
  }
  function changeFocus(next, source, options) {
    var here = privateGet(documentPlatforms, document);
    if (!here) return false;
    if (next) {
      var owner = focusPlatform(next);
      if (owner && owner !== here) return owner.changeFocus(next, source, options);
    }
    var force = options && options.force, shows = options && options.shows;
    var outside = options && options.outside, windowOnly = options && options.windowOnly;
    var before = platformOfDocument(focusFact(docRef, 'holder'));
    var old = before && before.focused();
    if (windowOnly && before === here) return true;
    var from = focusPath(before), to = focusPath(outside ? null : here);
    var i, j, parent, outer, frame, notified = [];
    if (windowOnly) {
      for (i = 1; i < from.length; i++) {
        if (from[i].place === here) next = from[i - 1].frame;
      }
    }
    var shown = next && !windowOnly && platformOfDocument(focusFact(next, 'shown'));
    if (before === here && old === next && !outside && !shown) {
      if (next && shows !== undefined) setFocusRef(next, shows, null, false, force);
      return true;
    }
    var turn = ++focusSteps.focusGeneration;
    function current() { return turn === focusSteps.focusGeneration; }
    function pair(p, ref, entering, related) {
      p.tellFocus(ref, entering ? 'focus' : 'blur', related, false, source);
      if (!current() || entering && p.focused() !== ref) return false;
      p.tellFocus(ref, entering ? 'focusin' : 'focusout', related, true, source);
      return current();
    }
    var awake = !focusFact(docRef, 'sleeping');
    if (old) {
      before.endEdit(old);
      if (!current()) return false;
      before.clearFocus();
      if (awake && !pair(before, old, false, before === here ? next : null)) return false;
    }
    for (i = 1; i < from.length; ++i) {
      outer = from[i].place;
      frame = from[i - 1].frame;
      for (j = 1; j < to.length; ++j) if (to[j - 1].frame === frame) break;
      if (j < to.length) continue;
      if (outer.toldFrame() && frame !== next) {
        notified[notified.length] = {__proto__:null, place:outer, ref:frame};
      }
      outer.clearFocus();
    }
    if (windowOnly && next) {
      setFocusRef(next);
      if (awake && !pair(here, next, true, null)) return false;
    }
    if (before !== here || outside) {
      if (awake && before) before.tellWindow('blur');
      if (!current()) return false;
      focusFact(docRef, outside ? 'leave' : 'enter');
      for (i = to.length - 1; i > 0; --i) {
        parent = to[i].place;
        frame = to[i - 1].frame;
        if (parent.focused() !== frame) parent.setFocus(frame, undefined, to[i - 1].place, false, true);
      }
      if (awake && !outside) here.tellWindow('focus');
      if (!current()) return false;
    }
    for (i = 0; awake && i < notified.length; ++i) {
      if (!pair(notified[i].place, notified[i].ref, false, null)) return false;
    }
    if (!next || windowOnly || outside) return true;
    if (nativeOwnerDocumentOfRef(next) !== document ||
        !nativeControlGet(next, force ? 'focus:available' : 'focus:current')) return false;
    setFocusRef(next, shows, shown, !!shown, force);
    if (awake && shown) {
      here.tellWindow('blur');
      if (!current()) return false;
      shown.tellWindow('focus');
      if (!current()) return false;
    }
    return (!awake || pair(here, next, true, before === here ? old : null)) && currentFocus() === next;
  }
  function hostWindowFocus(gains) {
    var turn = ++focusSteps.focusGeneration, old = currentFocus();
    var here = privateGet(documentPlatforms, document);
    if (gains) here.tellWindow('focus');
    if (old && !gains) finishEdit(old);
    if (turn !== focusSteps.focusGeneration) return;
    if (old) {
      fireFocus(old, gains ? 'focus' : 'blur', null, false);
      if (turn !== focusSteps.focusGeneration || old !== currentFocus()) return;
      fireFocus(old, gains ? 'focusin' : 'focusout', null, true);
    }
    if (!gains && turn === focusSteps.focusGeneration) here.tellWindow('blur');
  }
  if (globalThis.window === globalThis) {
    globalThis.focus = function focus() { changeFocus(null, 'script', { __proto__: null, windowOnly: true }); };
  }
  function installFocus(focusPrototype, namespace) {
    function focusRef(node) {
      var ref = privateGet(formRefs, node);
      if (!ref || +formNodeType(ref) !== 1 || formNamespace(ref) !== namespace) throw new formTypeError('Illegal focus receiver');
      return ref;
    }
    focusPrototype.focus = function(options) {
      var ref = focusRef(this), shows, stays = false;
      if (options != null) {
        shows = options.focusVisible;
        if (shows !== undefined) shows = !!shows;
        stays = !!options.preventScroll;
      }
      var next = nativeControlGet(ref, 'focus:resolve');
      if (next && changeFocus(next, 'script', { __proto__: null, shows }) && !stays) nativeControlGet(next, 'focus:show');
    };
    focusPrototype.blur = function() {
      var ref = focusRef(this);
      var owner = focusPlatform(ref);
      if (owner) owner.blurElement(ref, this);
    };
    gcDefineProperty(focusPrototype, 'tabIndex', {
      configurable:true, enumerable:true,
      get:function() { return +nativeControlGet(focusRef(this), 'tabIndex'); },
      set:function(value) { moSetAttribute(focusRef(this), 'tabindex', userAgentString(value >> 0), true); }
    });
  }
  installFocus(htmlInterfaceConstructors.HTMLElement.prototype, XHTML_NS);
  installFocus(svgElementProto, SVG_NS);
  var keyNumbers = { __proto__:null, Enter:13, Tab:9, Escape:27, Backspace:8, Delete:46,
    Shift:16, Control:17, Alt:18, Meta:91, ArrowLeft:37, ArrowUp:38, ArrowRight:39, ArrowDown:40, Home:36, End:35 };
  var keyPoint = String.prototype.codePointAt, keyUpper = String.prototype.toUpperCase;
  function hostKey(target,d,press) {
    var type = press ? 'keypress' : d.down === false ? 'keyup' : 'keydown';
    var ch = d.key.length === 1;
    var code = ch ? applyDOMBrand(keyPoint, applyDOMBrand(keyUpper,d.key,[]), [0]) : keyNumbers[d.key] || 0;
    var character = press ? (ch ? applyDOMBrand(keyPoint,d.key,[0]) : 13) : 0;
    var physical = d.code || (d.key === 'Shift' ? 'ShiftLeft' : d.key === ' ' ? 'Space' : !ch ? d.key :
      code >= 65 && code <= 90 ? 'Key' + applyDOMBrand(keyUpper,d.key,[]) :
      code >= 48 && code <= 57 ? 'Digit' + d.key : '');
    return fireAt(target, 'KeyboardEvent', type, { __proto__: null, bubbles: true, cancelable: true, composed: true,
      view: globalThis, key: d.key, code: physical, keyCode: press ? character : code, charCode: character,
      repeat: !!d.repeat, altKey: !!d.alt, ctrlKey: !!d.ctrl, metaKey: !!d.meta, shiftKey: !!d.shift });
  }
  function hostInput(target, type, cancelable, details) {
    return fireAt(target, 'InputEvent', type, { __proto__: null, bubbles: true, cancelable: cancelable, composed: true,
      view: globalThis, data: details.operation === 'insert' ? details.text : null, inputType: details.inputType,
      isComposing: details.inputType === 'insertCompositionText' });
  }
  var placeNames = ['clientX', 'clientY', 'screenX', 'screenY', 'buttons', 'ctrlKey', 'shiftKey', 'altKey', 'metaKey'];
  var pointerNames = ['detail', 'pointerId', 'pointerType', 'isPrimary'];
  function takeOver(given, from, names) {
    for (var i = 0; i < names.length; i++) given[names[i]] = from[names[i]];
  }
  var formsDOM = globalThis.__formsDOM = {
    layers: layers,
    ref: formInterfaceRef, elementRef: privateElementRef,
    nodeRef: function(node) { if (!applyDOMBrand(formNodeHas, domNodes, [node])) throw new formTypeError('Illegal Node receiver'); return applyDOMBrand(gcWeakMapGet, formRefs, [node]); },
    focused: hostFocusCurrent,
    isElement: function(node) { return applyDOMBrand(formNodeHas, domNodes, [node]) && nativeControlGet(applyDOMBrand(gcWeakMapGet, formRefs, [node]), 'kind') != null; },
    wrap: wrapNode,
    formPrototype: elementSubclassProto.form, inputPrototype: elementSubclassProto.input,
    htmlPrototype: htmlInterfaceConstructors.HTMLElement.prototype,
    validate: function(form) { return privateValidateForm(form); },
    owner: function(node) { return wrapNode(nativeFormOwner(privateElementRef(node))); },
    dispatch: function(target,event,source) { return applyDOMBrand(dispatchNodeEvent,target,[event,source]); },
    fire: function(target, name, type, given) { return fireAt(target, name, type, given); },
    formEvent: function(form, kind, value) {
      formInterfaceRef(form, 'form');
      var creator = applyDOMBrand(gcWeakMapGet, formEventCreators, [form]);
      if (!creator) throw new formTypeError('Form creator unavailable');
      return applyDOMBrand(creator, undefined, [kind, value]);
    },
    pointer: function(trusted, cause) {
      var given = { __proto__: null, bubbles: true, cancelable: true, composed: true, view: globalThis, pointerId: -1 };
      var from = cause === undefined ? undefined : eventCore.find(cause);
      if (from !== undefined && from.MouseEvent) takeOver(given, from, placeNames);
      if (from !== undefined && from.PointerEvent) takeOver(given, from, pointerNames);
      return eventCore.make('PointerEvent', 'click', given, trusted);
    },
    focusControl: function(target, source) {
      var next = nativeControlGet(applyDOMBrand(gcWeakMapGet, formRefs, [target]), 'focus:label');
      if (next) changeFocus(next, source);
    },
    key: hostKey,
    hostEdit: function(target, details) {
      var ref = applyDOMBrand(gcWeakMapGet, formRefs, [target]);
      if (!hostFocusCurrent(target)) return 'rejected';
      var operation = details.operation, valueWrite = operation === 'insert' || operation === 'backward' || operation === 'forward';
      if (valueWrite) {
        if (!hostInput(target, 'beforeinput', true, details)) return 'rejected';
        if (!hostFocusCurrent(target)) return 'rejected';
      }
      var result = nativeHostFormEdit(ref,operation,details.text);
      if (result === 'edited') {
        hostInput(target, 'input', false, details);
      }
      return result;
    },
    hostChange: function(target) { return fireAt(target, 'Event', 'change', { __proto__: null, bubbles: true }); },
    hostComposition: function(target, details) {
      return fireAt(target, 'CompositionEvent', details.phase,
        { __proto__: null, bubbles: true, composed: true, view: globalThis, data: details.text });
    },
    task: queueTask,
    complete: function(operations) { if (formBindings) throw new TypeError('Form operations already installed'); nativeHostFormEdit=globalThis.__hostFormEdit; formBindings=operations; }
  };
  domRealmHooks = function(op, a, b, c, d) {
      switch (op) {
        case 'formPrivate': return formBindings.private(a,b,c);
        case 'formActivateRaw': {
          var place = applyDOMBrand(formSplit, b, [',']), clicked = wrapNode(nativeFormReflect(a));
          if (layers.press && !layers.sawPress) {
            layers.press(true, clicked);
            layers.press(false, clicked);
          }
          layers.sawPress = false;
          return formBindings.hostClick(clicked, +place[0], +place[1]);
        }
        case 'formFocusRaw': {
          var focusRef = nativeFormReflect(a);
          if (b === 'true') return changeFocus(focusRef, undefined, { __proto__: null, force: true });
          return currentFocus() !== focusRef || changeFocus(null);
        }
        case 'focusPointer': return changeFocus(nativeControlGet(nativeFormReflect(a),'focus:pointer'));
        case 'selectStart': return fireAt(wrapNode(nativeFormReflect(a)), 'Event', 'selectstart',
          {__proto__:null, bubbles:true, cancelable:true});
        case 'pressLayers': return pressPointer(b, wrapNode(nativeFormReflect(a)));
        case 'windowFocus': hostWindowFocus(b === 'yes'); return true;
        case 'viewEvent': {
          if (b === 'resize') return eventCore.fire(globalThis, 'Event', b, {__proto__:null});
          var scroller = wrapNode(nativeFormReflect(a));
          return fireAt(scroller, 'Event', b, {__proto__:null, bubbles:scroller === document});
        }
        case 'focusOutside': return changeFocus(null, undefined, { __proto__: null, outside: true });
        case 'focusTab': {
          var tabbed = nativeFormReflect(a);
          if (tabbed === docRef) return changeFocus(null);
          if (!changeFocus(tabbed)) return false;
          nativeControlGet(tabbed, 'focus:show');
          return true;
        }
        case 'focusKey': return pressKey(wrapNode(currentFocus() || focusBody(docRef) || docRef), b);
        case 'formKeyRaw':
        case 'hostKeyRaw': return pressKey(wrapNode(nativeFormReflect(a)), b);
        case 'hostTextRaw': return formsDOM.hostEdit(wrapNode(nativeFormReflect(a)),applyDOMBrand(formParse,undefined,[b]));
        case 'hostCompositionRaw': return formsDOM.hostComposition(wrapNode(nativeFormReflect(a)),applyDOMBrand(formParse,undefined,[b]));
        case 'uaEvent': return dispatchUserAgentEvent(a, b, c);
        case 'hashChange':
          if (a !== b) queueTask(function() {
            eventTask(function() {
              eventCore.fire(globalThis, 'HashChangeEvent', 'hashchange', { __proto__: null, oldURL: a, newURL: b });
            });
          });
          return toFragment(b.indexOf('#') < 0 ? '' : b.slice(b.indexOf('#') + 1));
        case 'leave':
          eventCore.fire(globalThis, 'PageTransitionEvent', 'pagehide', undefined, document);
          return eventCore.fire(globalThis, 'Event', 'unload', undefined, document);
        case 'wrap': return wrapNodeLocal(a);
        case 'owners': return setOwnerDocumentSnapshotLocal(a, b);
        case 'templateOwners': return rehomeTemplateOwnersLocal(a);
        case 'ceRecords': return ceRecords(a);
        case 'ceReport': return reportListenerException(a);
        case 'cePrototype': return htmlInterfaceConstructors[a].prototype;
        case 'rangeRemove': return rangeWillRemoveLocal(a);
        case 'rangeInsert': return rangeDidInsertLocal(a);
        case 'rangeReplace': return rangeWillReplaceAllLocal(a);
        case 'rangeData': return rangeDataLocal(a, b, c, d);
        case 'rangeSplit': return rangeDidSplitLocal(a, b, c);
        case 'rangeMerge': return rangeMergeLocal(a, b, c, d);
        case 'moRecords': return moRecords(a);
        case 'gcPolicy': return gcPolicy(a, b);
        case 'prepareScripts': return prepareScriptsAfterInsertionLocal(a, b);
      }
      throw new Error('Unknown private DOM hook operation: ' + String(op));
  };
  function toFragment(fragment) {
    if (layers.toFragment) layers.toFragment(fragment.split(':~:')[0]);
  }
  function detailsToggled(list) {
    if (!list || !layers.detailsToggled) return;
    list.split(',').forEach(function(entry) {
      var details = nodeByRawId(entry.slice(0, -1));
      if (details) layers.detailsToggled(details, entry.slice(-1) === '+');
    });
  }
  layers.drainDetails = function(ref) { detailsToggled(askLayers(ref, 'details')); };
  Object.defineProperty(globalThis, '__toFragment', { configurable: true, value: toFragment });
  Object.defineProperty(globalThis, '__detailsToggles', { configurable: true, value: detailsToggled });
  globalThis.__domKit = {
    __proto__: null,
    refs: formRefs, get: privateGet, set: privateSet, wrap: wrapNode, apply: applyDOMBrand,
    attribute: globalThis.__getAttributeNS, setAttribute: setContentAttribute,
    localName: globalThis.__localName, namespace: formNamespace,
    elementRef: privateElementRef, ownerDocument: function(node) {
      return node.nodeType === 9 ? node : ownerDocumentOf(node);
    },
    isHtmlDocument: isHtmlDocument, selectorResult: selectorResult, matches: matchesSelector,
    closest: globalThis.__closest, tableParts: globalThis.__tableParts,
    eachControl: nativeControlEach, inputNumber: globalThis.__inputNumber,
    listVersion: elementListVersion, byTagName: queryTagNameNS, isArrayIndex: isArrayIndex,
    liveByTagName: function(scope, name) { return liveElementsByTagNameNS(scope, XHTML_NS, name); },
    liveItems: liveItems, liveElements: liveElements, liveNodes: liveNodes, liveNodeList: liveNodeList,
    collection: makeHtmlCollection, namedCollection: makeNamedCollection,
    items: function(collection) { return htmlCollectionGetter(collection)(); },
    named: function(collection, name) {
      return privateGet(collectionFinders, collection)(htmlCollectionGetter(collection)(), name);
    },
    documentCollection: defineDocumentCollection,
    pageHidden: globalThis.__pageHidden, fire: fireAt, eventTask: globalThis.__agentTimers.eventTask,
    shapes: nodeShapes, resets: controlResets,
    layers: layers, askLayers: askLayers,
    layerStates: globalThis.__agentTimers.layerStates || (globalThis.__agentTimers.layerStates = new WeakMap()),
    platform: function(doc) { return doc ? privateGet(documentPlatforms, doc) : null; },
    embeddingFrame: function() {
      var platform = privateGet(documentPlatforms, document);
      return platform && platform.embeddingFrame ? platform.embeddingFrame() : null;
    },
    focus: function(ref, force) { return changeFocus(ref, 'script', { __proto__: null, force }); }, focused: currentFocus,
    removeAttribute: moRemoveAttribute, forget: privateDelete, attributeNames: globalThis.__attributeNames,
    scrollPage: globalThis.__scrollTo, scrollIntoView: scrollNodeIntoView,
    internals: nativeInternals, labelsOf: labelsOf, formOwner: formOwner,
    definition: function(element) {
      return privateGet(ceShared.definitions, element) || definitionFor(element, privateGet(formRefs, element));
    },
    isValue: nativeIsValue, customState: nativeState, validity: validityObject, validityOf: nativeValidityGet, validate: validateControl,
    ownValue: function(value) { return formBindings.ownValue(value); },
    finish: installCustomElementReactions
  };
  ['__closest', '__tableParts', '__formControlEach', '__inputNumber', '__pageHidden'].forEach(function(name) { delete globalThis[name]; });
  if (domRegisterHooks) domRegisterHooks(domRealmHooks);
})();
