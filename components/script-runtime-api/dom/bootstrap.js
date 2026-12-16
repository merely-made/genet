// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

(function() {
  // Captured during trusted bootstrap, before authored scripts can run. The
  // realm hooks and raw record lookup never become an authored-script API.
  var eventCore = globalThis.__eventCore;
  var domAgentDispatch = globalThis.__domAgentDispatch;
  var domRegisterHooks = globalThis.__domRegisterHooks;
  var makeHtmlDdaProxy = globalThis.__domMakeHtmlDdaProxy;
  delete globalThis.__domMakeHtmlDdaProxy;
  var makeNodeListLengthGetter = globalThis.__domMakeNodeListLengthGetter;
  delete globalThis.__domMakeNodeListLengthGetter;
  var domRealmHooks, formBindings, privateValidateForm;
  var hostFocusedRef = null, publishFocus = globalThis.__publishFocus;
  delete globalThis.__publishFocus;
  function setFocusRef(ref) {
    if (!ref) focusedChild = null;
    hostFocusedRef = ref;
    publishFocus(ref || docRef);
  }
  var focusParent = globalThis.__parentNode, focusType = globalThis.__nodeType;
  var focusBody = globalThis.__documentBody, focusRoot = globalThis.__documentElement;
  var focusShadowHost = globalThis.__shadowHost;
  var nativeFormOwner = globalThis.__formControlOwner, nativeFormReflect = globalThis.__reflectNode;
  var formNamespace = globalThis.__namespaceURI, formNodeType = globalThis.__nodeType;
  var formSplit = String.prototype.split, formParse = JSON.parse, formTypeError = TypeError;
  var nativeHostFormEdit;
  var pointerEventPrototype = globalThis.PointerEvent.prototype;
  var keyboardEventPrototype = globalThis.KeyboardEvent.prototype;
  var formRefs = globalThis.__agentTimers.domFormRefs;
  var documentCollectionGetters = globalThis.__agentTimers.domDocumentCollectionGetters;
  if (!documentCollectionGetters) {
    documentCollectionGetters = globalThis.__agentTimers.domDocumentCollectionGetters = new WeakMap();
  }
  var nodeDispatchers = globalThis.__agentTimers.domNodeDispatch;
  var mouseEvents = globalThis.__agentTimers.domMouseEvents;
  var reportListenerException = globalThis.__agentTimers.reportException;
  var formEventCreators = globalThis.__agentTimers.domFormEventCreators;
  var documentMetadata = globalThis.__agentTimers.domDocumentMetadata;
  var responseDocumentState = globalThis.__agentTimers.domResponseDocumentState;
  if (!responseDocumentState) {
    responseDocumentState = globalThis.__agentTimers.domResponseDocumentState = { hasParsed: false };
  }
  if (!formEventCreators) formEventCreators = globalThis.__agentTimers.domFormEventCreators = new WeakMap();
  var creatorFormKind = globalThis.__formControlGet;

  // Captured before authored code runs: parser lifecycle events cannot depend
  // on the page-deletable public Event global at dispatch time.
  var userAgentEventConstructor = globalThis.Event;
  // The WebGL bootstrap installs its context binder after DOM setup. Keep the
  // per-realm handoff private once the host removes __agentTimers.
  var webglEventPrototype = Object.create(userAgentEventConstructor.prototype);
  var webglStatusMessages = new WeakMap();
  function webglContextEvent(type, bubbles, cancelable, composed, trusted, message) {
    var event = privateEvent(type, webglEventPrototype, bubbles, cancelable, trusted,
      { __proto__: null, composed: composed });
    applyDOMBrand(gcWeakMapSet, webglStatusMessages, [event, message]);
    return event;
  }
  Object.defineProperty(webglEventPrototype, 'statusMessage', { configurable: true, enumerable: true,
    get: function() {
      var message = applyDOMBrand(gcWeakMapGet, webglStatusMessages, [this]);
      if (message === undefined) throw new TypeError('Illegal WebGLContextEvent receiver');
      return message;
    }
  });
  var webglCanvasBridge = globalThis.__agentTimers.webglCanvasBridge = {
    bind: null,
    update: function(canvas, key) {
      if (key) setContentAttribute(canvas, 'data-genet-external-texture-key', key);
      else moRemoveAttribute(canvas.__ref, 'data-genet-external-texture-key');
    },
    event: function(canvas, type, offscreen) {
      var ev = webglContextEvent(type, false, true, false, true, '');
      if (offscreen) return eventCore.dispatch(canvas, undefined, ev, '', false);
      return applyDOMBrand(dispatchNodeEvent, canvas, [ev]);
    }
  };
  function WebGLContextEvent(type, init) {
    if (!new.target) throw new TypeError('WebGLContextEvent requires new');
    init = init || {};
    return webglContextEvent(String(type), !!init.bubbles, !!init.cancelable, !!init.composed, false,
      init.statusMessage === undefined ? '' : String(init.statusMessage));
  }
  WebGLContextEvent.prototype = webglEventPrototype;
  WebGLContextEvent.prototype.constructor = WebGLContextEvent;
  globalThis.WebGLContextEvent = WebGLContextEvent;
  var userAgentEventPrototype = userAgentEventConstructor.prototype;
  var userAgentTouchEventConstructor = globalThis.TouchEvent;
  var userAgentWheelEventConstructor = globalThis.WheelEvent;
  var userAgentTouchConstructor = globalThis.Touch;
  var userAgentString = String, userAgentNumber = Number;
  var userAgentSetPrototypeOf = Object.setPrototypeOf;
  delete globalThis.__domAgentDispatch;
  delete globalThis.__domRegisterHooks;

  // Annex B compatibility used by the upstream WebGL helpers. Nova and some
  // Boa builds omit some legacy members from the base realm;
  // install the small ES-compatible surface at the browser-host boundary so
  // third-party web content sees the same descriptors on both engines.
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

  // Wrapper cache keyed by the canonical reflector (engine-side `reflector_for`
  // returns the same reflector object per node), so the same node yields the same
  // wrapper: document.getElementById('x') === document.getElementById('x').
  //
  // A WeakMap, not a Map: a strong Map would root every reflector (key) and wrapper
  // (value) for the realm's life, pinning the underlying node forever and defeating
  // the whole weak-reflector GC (G1-G3) — script could never drop a node. Weak-keyed
  // by the reflector, the wrapper dies when script's last reference does (the
  // reflector and wrapper form an ephemeron cycle the engine collects), the native
  // weak reflector cache then reports the death, and the node is reaped at the next
  // GC tick. (Found by the gc-arena soak: a strong Map peaked at ~12k live nodes
  // under churn; weak-keyed, it stays bounded.)
  // Shared by the agent so removing a realm's host registration cannot sever
  // the ephemeron linking a still-reachable reflector to its canonical wrapper.
  // Keys are native objects, never raw IDs; prototypes are chosen only at mint.
  var wrappers = globalThis.__agentTimers.domWrappers;
  // GC policy is host bookkeeping. Keep the exact operations it needs before
  // authored code can replace public prototypes or install indexed setters.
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
  var eventTrust = globalThis.__agentTimers.domEventTrust;
  var formValidityObjects = globalThis.__agentTimers.domValidityObjects;
  var formValidityOwners = globalThis.__agentTimers.domValidityOwners;
  var formValidityCreators = globalThis.__agentTimers.domValidityCreators;
  var formInvalidEventCreators = globalThis.__agentTimers.domInvalidEventCreators;
  var gcReflectNode = globalThis.__reflectNode;
  // Agent-private identity branding survives public property/prototype changes.
  var domNodes = globalThis.__agentTimers.domNodes;
  var addDOMNode = WeakSet.prototype.add, applyDOMBrand = Reflect.apply;
  // String#split checks an object separator's @@split before coercing it. These
  // private, null-prototype separators skip that author-controlled lookup; their
  // own coercions return only the fixed ASCII delimiter.
  var gcCommaSeparator = { __proto__: null, toString: function() { return ','; } };
  var gcSemicolonSeparator = { __proto__: null, toString: function() { return ';'; } };

  // Opaque-root groups for **detached** subtrees (the reflector-identity policy).
  //
  // A platform object has one canonical JS wrapper with a creation realm, so a
  // reachable node's wrapper identity has to survive a collection. A connected
  // node is handled by the host: it takes a strong engine root on the reflector,
  // because "connected" is decided by the arena and needs no liveness question.
  // A detached subtree cannot be decided that way — it must live exactly as long
  // as script holds *any one* of its wrappers, and no host-side query can answer
  // that without asking the collector.
  //
  // So it is asked with a cycle the collector already understands. Each detached
  // tree gets one array holding every member wrapper strongly, and each member is
  // a WeakMap key mapping to that array. A `WeakMap` entry is an ephemeron: the
  // value is reachable exactly while the key is. So any reachable member keeps the
  // array alive, the array keeps every sibling alive, and when the last member
  // goes the whole group is unreachable and is collected together — which is the
  // opaque-root rule, resolved by the GC rather than approximated by the host.
  // The host rebuilds the groups at each GC tick (the private `gcPolicy` hook), sending only what
  // changed since the last one.
  var nodeBaseReaders = globalThis.__agentTimers.domBaseReaders;
  if (!nodeBaseReaders) nodeBaseReaders = globalThis.__agentTimers.domBaseReaders = new WeakMap();
  function nativeNodeBaseURI(ref, selector, fallback) { return __nodeBaseURI(ref, selector, fallback ?? ''); }
  function registerBaseReader(node) {
    applyDOMBrand(gcWeakMapSet, formRefs, [node, node.__ref]);
    applyDOMBrand(gcWeakMapSet, nodeDispatchers, [node, dispatchNodeEvent]);
    nodeBaseReaders.set(node, nativeNodeBaseURI);
    // This private factory retains the wrapper's creation realm. A borrowed
    // getter must return the same validity object with that realm's prototype.
    applyDOMBrand(gcWeakMapSet, formValidityCreators, [node, validityObjectLocal]);
    // Invalid events must likewise be created in the target's relevant realm,
    // even when a borrowed validation method runs in another realm.
    applyDOMBrand(gcWeakMapSet, formInvalidEventCreators, [node, fireInvalidLocal]);
    // Actual canonical form wrappers keep their first creator factory across
    // adoption, collections and creator-host retirement. The weak key bounds it.
    if (creatorFormKind(node.__ref, 'kind') === 'form' && !applyDOMBrand(gcWeakMapGet, formEventCreators, [node])) {
      applyDOMBrand(gcWeakMapSet, formEventCreators, [node, createFormEventLocal]);
    }
  }
  function createFormEventLocal(kind, value) {
    if (!formBindings) throw new formTypeError('Form operations unavailable');
    return formBindings.event(kind, value);
  }
  var wrapperGroups = globalThis.__agentTimers.domWrapperGroups;
  // A template retains its contents, but contents do not retain the template.
  // Keep this directed ephemeron separate from the bidirectional tree groups.
  var templateContentHolds = globalThis.__agentTimers.domTemplateContents;

  // Name validation (DOM "validate" / XML Name + QName productions), used by
  // createElement(NS) / setAttribute(NS) to throw the spec exceptions. The ranges
  // are the XML NameStartChar / NameChar sets; a colon is allowed in a plain Name
  // (createElement does not split on it).
  var NAME_START = ":A-Z_a-z\\u00C0-\\u00D6\\u00D8-\\u00F6\\u00F8-\\u02FF\\u0370-\\u037D\\u037F-\\u1FFF\\u200C-\\u200D\\u2070-\\u218F\\u2C00-\\u2FEF\\u3001-\\uD7FF\\uF900-\\uFDCF\\uFDF0-\\uFFFD";
  var NAME_CHAR = NAME_START + "\\-.0-9\\u00B7\\u0300-\\u036F\\u203F-\\u2040";
  var NAME_RE = new RegExp("^[" + NAME_START + "][" + NAME_CHAR + "]*$");
  function validateName(name) {
    if (!NAME_RE.test(name)) {
      throw new DOMException("The string '" + name + "' is not a valid name.", "InvalidCharacterError");
    }
  }
  // DOM's valid element local name admits arbitrary non-ASCII code units.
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
  // QName: a Name with at most one colon, neither side empty (DOM validate-and-extract,
  // throwing InvalidCharacterError for a malformed qualified name).
  function validateQName(qname) {
    validateName(qname);
    var parts = qname.split(':');
    if (parts.length > 2 || (parts.length === 2 && (parts[0] === '' || parts[1] === ''))) {
      throw new DOMException("The qualified name '" + qname + "' is not valid.", "InvalidCharacterError");
    }
  }
  // validate-and-extract namespace constraints (DOM): a prefix requires a namespace;
  // the `xml`/`xmlns` prefixes are bound to their canonical namespaces.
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

  // wrapNode is hoisted (function declaration), so the prototype methods defined
  // below may reference it before this point — they only run when called. The
  // prototype is chosen by nodeType, giving the Element / Text split (`instanceof
  // Element`, `node.nodeType`). Within Element (nodeType 1), elements with a tag
  // name in the per-tag table get a more specific prototype (HTMLCanvasElement
  // for CANVAS, etc.) — the rest fall back to HTMLElement. The tag lookup is one
  // native call per element wrap.
  var XHTML_NS = "http://www.w3.org/1999/xhtml";
  var SVG_NS = "http://www.w3.org/2000/svg";

  // ASCII-only case folding. The DOM's "ASCII lowercase/uppercase" leave every
  // non-ASCII code point alone, which is exactly what separates a valid custom
  // element name (a-with-ring + "-bar") from what `toLowerCase` would make of it.
  function asciiLower(s) {
    return String(s).replace(/[A-Z]/g, function(c) { return String.fromCharCode(c.charCodeAt(0) + 32); });
  }
  function asciiUpper(s) {
    return String(s).replace(/[a-z]/g, function(c) { return String.fromCharCode(c.charCodeAt(0) - 32); });
  }
  // Document kind and MIME type are independent, for example on inert template
  // documents. Keep those and any response metadata with the canonical wrapper.
  function setDocumentMetadata(doc, isHtml, contentType, response) {
    privateSet(documentMetadata, doc, { isHtml: isHtml, contentType: contentType, response: response });
    if (response) responseDocumentState.hasParsed = true;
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
  // A borrowed accessor must invoke the native callbacks from the document's realm.
  var documentPlatforms = globalThis.__agentTimers.domDocumentPlatforms;
  if (!documentPlatforms) documentPlatforms = globalThis.__agentTimers.domDocumentPlatforms = new WeakMap();
  var documentHostname;
  var nativeReadCookie = __cookieGet, nativeWriteCookie = __cookieSet, nativeReadReadyState = __readyState;
  var nativeBodyLoadState = globalThis.__bodyLoadState;
  var bodyLoadWindow = globalThis;
  var nativeBodyLoadLocalName = globalThis.__localName;
  var nativeReadContentAttribute = globalThis.__getAttributeNS;
  delete globalThis.__bodyLoadState;
  if (globalThis.window === globalThis) {
    globalThis.__domBindDocumentPlatform = function(platform, hostname) {
      documentHostname = hostname;
      platform.view = bodyLoadWindow;
      platform.readFocus = function() { return projectedFocus(docRef); };
      platform.changeFocus = changeFocus;
      platform.blurElement = blurElement;
      platform.readCookie = function() { return nativeReadCookie(); };
      platform.writeCookie = function(value) { nativeWriteCookie(value); };
      platform.readReadyState = function() { return nativeReadReadyState(); };
      platform.bodyLoadState = function(mode, ref) { return nativeBodyLoadState(docRef, mode, ref); };
      platform.drainHandlerChanges = drainHandlerChanges;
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
  // `tagName` / `nodeName` for an element: the qualified name, ASCII-uppercased
  // only for an HTML-namespaced element whose *current* node document is an HTML
  // document. Adoption therefore changes the answer, which is why this is folded
  // per read rather than stored.
  function elementQualifiedName(el) {
    var q = __qualifiedName(el.__ref);
    if (q === null || q === undefined) return q;
    if (__namespaceURI(el.__ref) !== XHTML_NS) return q;
    return isHtmlDocument(ownerDocumentOf(el)) ? asciiUpper(q) : q;
  }

  var svgElementProto, svgScriptProto;
  function wrapNode(ref) {
    if (ref === undefined || ref === null) return null;
    if (wrappers.has(ref)) return wrappers.get(ref);
    if (domAgentDispatch) {
      var canonical = domAgentDispatch('wrap', ref);
      if (canonical !== undefined) return canonical;
    }
    return wrapNodeLocal(ref);
  }
  function wrapNodeLocal(ref) {
    if (ref === undefined || ref === null) return null;
    if (wrappers.has(ref)) return wrappers.get(ref);
    var nt = +__nodeType(ref);
    var proto;
    var customDef = null;
    if (nt === 1) {
      if (__namespaceURI(ref) === XHTML_NS) {
        // The element interface is chosen from the **local name**, case-sensitively
        // and once, at wrap time: `createElementNS(html, 'DIV')` is not a `div`.
        var local = __localName(ref);
        customDef = customElementDefinitionForRef(ref, local);
        // An HTML-namespaced name the table does not list is HTMLUnknownElement,
        // unless it is a valid custom element name, which is HTMLElement.
        proto = (customDef && customDef.ctor.prototype) ||
                (local && elementSubclassProto[local]) ||
                unknownElementProto(local);
      } else if (__namespaceURI(ref) === SVG_NS && __localName(ref) === 'script') {
        // SVG's script element reflects `type`, and re-preparation depends on
        // it: `svg/scripted/script-invalid-script-type.html` assigns
        // `svgScript.type` and expects the *attribute* to change. A foreign
        // element otherwise gets the bare `Element` interface here, so the
        // assignment would land on an expando and the attribute would keep the
        // invalid type. This is one reflected member on an internal prototype,
        // not a declared `SVGScriptElement` global — the SVG interfaces are not
        // in the generated table and adding one there is its own lane.
        proto = svgScriptProto;
      } else if (__namespaceURI(ref) === SVG_NS) {
        proto = svgElementProto;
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
    applyDOMBrand(addDOMNode, domNodes, [node]);
    node.__ref = ref;
    node.nodeType = nt;
    wrappers.set(ref, node);
    registerBaseReader(node);
    if (nt === 9) {
      registerDocumentCollections(node);
      installDocumentLocation(node);
    }
    if (customDef) upgradeCustomElement(node, customDef);
    return node;
  }

  // Per-tag prototype table populated below as HTML* subclasses come online.
  // Each entry's key is the table's own (lowercase) local name, matched
  // case-sensitively. A null prototype, so a local name like `constructor`
  // cannot reach `Object.prototype`.
  var elementSubclassProto = Object.create(null);
  var htmlUnknownElementPrototype;
  function unknownElementProto(local) {
    var HTMLEl = globalThis.HTMLElement;
    var base = HTMLEl ? HTMLEl.prototype : Element.prototype;
    var Unknown = globalThis.HTMLUnknownElement;
    if (!Unknown || !local) return base;
    // Custom element names are case-sensitive, so `foo-BAR` is not one and
    // neither is a name that does not start with an ASCII lowercase letter.
    return isValidCustomElementName(local) ? base : Unknown.prototype;
  }
  var htmlInterfaceConstructors = {};
  var htmlInterfaceDefinitions = Object.create(null);
  var customElementDefinitions = Object.create(null);
  var autonomousCustomElementDefinitions = Object.create(null);
  var customizedBuiltInDefinitions = Object.create(null);
  var customElementDefinitionsByCtor = new Map();
  var reservedCustomElementNames = {
    'annotation-xml': true,
    'color-profile': true,
    'font-face': true,
    'font-face-src': true,
    'font-face-uri': true,
    'font-face-format': true,
    'font-face-name': true,
    'missing-glyph': true
  };
  var upgradedCustomElements = new WeakMap();
  var ownerDocuments = globalThis.__agentTimers.domOwners;


  var htmlElementConstructionStack = [];

  // Node: the base every node shares (tree + events + textContent). Methods live
  // on the prototype (shared, instanceof-able), not per-object. `this.__ref` is
  // the node's reflector.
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
  // Pre-insertion validity (DOM): the inserted node must not be an inclusive
  // ancestor of the parent (would form a cycle) → HierarchyRequestError.
  var nodeRealmState = __nodeRealmState;
  function ensureLocalNode(node) {
    if (node && nodeRealmState(node.__ref) === 'foreign') {
      throw new DOMException("Cross-arena node adoption is unsupported.", "WrongDocumentError");
    }
  }
  // One step of DOM's **host-including inclusive ancestor** walk: an ordinary
  // parent, else the fragment's host. A shadow root's host is its element; a
  // `<template>`'s contents fragment's host is the template. Without the second
  // the cycle `tmpl.content.appendChild(tmplsAncestor)` is admitted and the tree
  // it makes has no top.
  function hostIncludingParent(node) {
    if (!node) return null;
    if (node.parentNode) return node.parentNode;
    if (node.nodeType !== 11) return null;
    return wrapNode(__shadowHost(node.__ref)) || wrapNode(__templateHost(node.__ref)) || null;
  }
  function ensureInsertionNodes(parent, nodes, ref, replaced, replaceAll) {
    // WebIDL argument conversion precedes the DOM hierarchy algorithm, even
    // when the receiver cannot have children. Check every supplied node before
    // any hierarchy/adoption work; retain the later check after authored getters.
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
    // DOM pre-insertion step 2 precedes reference membership and node-kind
    // checks. Keep the later ancestor recheck after authored getters, too.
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
      // Include shadow hosts in the ancestor check. A shadow root itself is
      // not an insertable DocumentFragment despite sharing its nodeType.
      if (type === 11 && __shadowHost(node.__ref) !== null) {
        throw new DOMException("A shadow root cannot be inserted.", "HierarchyRequestError");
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
      // Validate the resulting sequence before removing either source or
      // destination nodes. This covers fragments and replacement together.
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
    // All shape checks precede the adoption checks, and all checks precede
    // conversion/removal so a later unsupported argument cannot detach one.
    if (domAgentDispatch) {
      for (var n = 0; n < nodes.length; n++) domAgentDispatch('prepareAdoption', parent.__ref, nodes[n].__ref);
    }
  }
  function ensureInsertable(parent, node, ref, replaced, replaceAll) {
    ensureInsertionNodes(parent, [node], ref, replaced, replaceAll);
  }
  // The node tree root of `node`: parents only, so a shadow-tree node stops at
  // its shadow root. `getRootNode()` without `composed`.
  function nodeTreeRoot(node) {
    var n = node;
    while (n && n.parentNode) n = n.parentNode;
    return n;
  }
  // The shadow-including root: a shadow root continues through its host. This is
  // the composed root, and it is also the tree whose document owns the node.
  function composedTreeRoot(node) {
    var n = nodeTreeRoot(node);
    for (;;) {
      var host = n && n.nodeType === 11 ? wrapNode(__shadowHost(n.__ref)) : null;
      if (!host) return n;
      n = nodeTreeRoot(host);
    }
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
    // Recorded ownership is agent-shared, including for borrowed methods and
    // wrappers whose creation context has since been discarded.
    var root = rootDocument(node);
    if (root) return root;
    // Detached: the node's own recorded owner, else its tree root's — which is
    // how everything inside a `<template>`'s contents reports the shared inert
    // template document rather than the page's.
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
  // The shadow root of `node` whatever its mode. `Element.shadowRoot` hides a
  // closed root from script; adoption is not script reading the tree, and DOM's
  // adopt steps move a node's **shadow-including** inclusive descendants, so a
  // closed root travels with its host exactly like an open one.
  function shadowRootOfAny(node) {
    if (!node || node.nodeType !== 1) return null;
    return wrapNode(__shadowRoot(node.__ref)) || null;
  }
  // The contents fragment of a `<template>`, without going through `.content`
  // (which would record an ownerDocument we are about to invalidate).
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
  // Template contents do **not** join the ordinary snapshot: HTML's "adopt the
  // template's contents" re-homes the fragment into the *destination's* own
  // inert template-contents owner document, not into the adopting document. Run
  // after the nodes have moved, so asking the fragment for its owner resolves in
  // the arena that now holds it. Nested templates recursively, and templates
  // inside a shadow tree that travelled with its host.
  // The shared weak ownership map lets a surviving realm update metadata even
  // when a wrapper's original realm no longer participates in the dispatch.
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
      setDocumentMetadata(inertDocument, true, 'application/xml');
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
    if (!ceShared.active || !move || move.oldDoc === move.newDoc) return;
    if (!move.oldDoc || !move.newDoc) return;
    for (var i = 0; i < move.roots.length; i++) {
      __ceAdopted(move.roots[i].__ref, move.oldDoc.__ref, move.newDoc.__ref);
    }
  }
  function prepareNodeMove(parent, node) {
    ensureLocalNode(parent);
    ensureLocalNode(node);
    var oldDoc = ownerDocumentOf(node);
    var newDoc = documentForInsertionTarget(parent);
    return {
      crossArena: domAgentDispatch ? domAgentDispatch('prepareAdoption', parent.__ref, node.__ref) : false,
      roots: movedRoots(node),
      // The snapshot exists only to re-record `ownerDocument` on the far side of
      // a *cross-document* move, and it is shadow-including, so taking it costs
      // one reflector walk per node of every shadow tree in the subtree. A move
      // inside one document has no use for it: `document.body.appendChild` of a
      // detached 999-deep nest of shadow hosts must not pay for it.
      snapshot: oldDoc !== newDoc ? snapshotMovedNodes(node) : null,
      oldDoc: oldDoc,
      newDoc: newDoc,
      oldParent: node.parentNode
    };
  }
  // HTML's adopt, before insertion: remove the node from its old parent, then
  // record adopted, so each custom element sees disconnected, adopted and
  // connected in that order.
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
  // DOM "insert a node into a parent before a child": a DocumentFragment
  // contributes its **children**, not itself. The children leave the fragment
  // first (one childList record naming all of them) and land under the parent as
  // one group (one record there), which is the record shape the spec's insertion
  // steps produce. `ref === undefined` means append.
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
    if (!kids.length) return; // spec: count 0, return before any record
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
  Node.prototype.appendChild = function(child) {
    ensureInsertable(this, child);
    var move = prepareNodeMove(this, child);
    adoptMovedRoots(move, child);
    insertNodeInto(this, child, undefined);
    finalizeNodeMove(move);
    prepareScriptsAfterInsertion(this, move.roots);
    return child;
  };
  Object.defineProperty(Node.prototype, 'textContent', {
    configurable: true,
    get: function() { return __getTextContent(this.__ref); },
    set: function(v) { moSetTextContent(this.__ref, String(v)); }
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
      // An element's node name is its `tagName`, folded by the same rule.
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

  // Node identity / connectivity. ownerDocument resolves from the current root
  // document when connected, otherwise from the last adopting/creating document.
  Object.defineProperty(Node.prototype, 'ownerDocument', {
    configurable: true, get: function() { return ownerDocumentOf(this); }
  });
  Object.defineProperty(Node.prototype, 'isConnected', {
    configurable: true,
    get: function() {
      // Connected iff the root reached via parentNode is the live document.
      var n = this;
      while (n.parentNode) n = n.parentNode;
      return n.nodeType === 9;
    }
  });
  // `baseURI` is the node document's base URL: its fallback URL, overridden by
  // the first `<base href>` in the tree (HTML "document base URL"). It is the
  // same value for every node in a document, attributes included.
  function nodeDocumentForBase(node, reader) {
    if (privateHas(documentMetadata, node)) return node;
    // The native reader already follows primary-tree nodes across realms and
    // can read a retained host after the realm's DOM registration is retired.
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
  // DOCUMENT_POSITION_* bit constants (on both constructor and prototype).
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
    // Ancestor chains, root -> node.
    function chain(n) { var c = []; while (n) { c.unshift(n); n = n.parentNode; } return c; }
    var a = chain(left), b = chain(right);
    if (!left || !right || a[0] !== b[0]) {
      // Different trees: disconnected (+ stable implementation-specific order).
      // Full-width node IDs are decimal strings. Compare their lengths first
      // to retain all identity bits instead of narrowing through Number.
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
    // Find the divergence point; compare child order there.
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
      case 1: // Element: localName/namespace/prefix + attributes + children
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
      case 3: case 8: // Text / Comment: same data
        if (this.data !== other.data) return false;
        break;
    }
    var ac = this.childNodes, bc = other.childNodes;
    if (ac.length !== bc.length) return false;
    for (var c = 0; c < ac.length; c++) { if (!ac[c].isEqualNode(bc[c])) return false; }
    return true;
  };
  // Normalize each run of exclusive Text. Transfer boundaries while the
  // original sibling indices are still intact, before any merged node is removed.
  Node.prototype.normalize = function() {
    // Walked live, not over a snapshot: the merge removes siblings as it goes.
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
        if (domAgentDispatch) domAgentDispatch('rangeMerge', siblings[i], node, length, index + i);
        else rangeMergeLocal(siblings[i], node, length, index + i);
        length += data[i].length;
      }
      for (var j = 0; j < siblings.length; j++) this.removeChild(siblings[j]);
      node = after;
    }
  };
  // Shallow copy of `node` by type into `copyDocument`, then (deep) recurse over
  // children. Pure JS over the existing create* / setAttribute primitives. The
  // destination document is a parameter because `importNode` clones into another
  // document, which is what makes an imported element's `tagName` re-fold.
  function cloneNodeInto(node, copyDocument, deep) {
    var copy;
    switch (node.nodeType) {
      case 1: // Element: clone with namespace + every attribute, case preserved.
        copy = copyDocument.createElementNS(node.namespaceURI,
          node.prefix ? node.prefix + ':' + node.localName : node.localName);
        var recs = node.__ref !== undefined ? attributeRecords(node) : [];
        for (var i = 0; i < recs.length; i++) {
          var record = recs[i];
          var value = __getAttributeNS(node.__ref, record.ns || '', record.local);
          if (record.ns === null) moSetAttribute(copy.__ref, record.local, value, true);
          else moSetAttributeNS(copy.__ref, record.ns, record.qname, value);
        }
        // HTML's cloning steps for a script element: the copy inherits the
        // already-started flag, so cloning a script that has run does not run
        // it again when the clone is inserted.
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
        // A Document clone begins empty, even when deep. createHTMLDocument()
        // would prepopulate html/head/body and make copied children duplicates.
        copy = wrapNode(__createDocument());
        privateSet(documentMetadata, copy, privateGet(documentMetadata, node));
        __copyDocumentEncoding(node.__ref, copy.__ref);
        copyDocument = copy;
        break;
      default: copy = copyDocument.createTextNode('');
    }
    // The create* paths above already record the owner; the two raw-native cases
    // (CDATA section, doctype) do not, and would otherwise fall back to the
    // primary document.
    if (copy && copy.nodeType !== 9) ownerDocuments.set(copy, copyDocument);
    // A **clonable** shadow root travels with its host, and it is always cloned
    // *deeply* even for a shallow `cloneNode(false)` — the shadow tree is the
    // element's own construction, not its children (DOM "clone a node").
    if (node.nodeType === 1 && globalThis.__cloneShadowRootInto) {
      globalThis.__cloneShadowRootInto(node, copy, copyDocument);
    }
    // A `<template>`'s contents are not its children, so the child loop below
    // never reaches them; HTML's template cloning steps copy the contents
    // fragment deeply, whatever `deep` says.
    if (node.nodeType === 1 && node.localName === 'template' && node.content && copy.content) {
      var tk = node.content.childNodes;
      for (var t = 0; t < tk.length; t++) {
        copy.content.appendChild(cloneNodeInto(tk[t], copyDocument, true));
      }
    }
    if (deep) {
      var kids = node.childNodes;
      for (var k = 0; k < kids.length; k++) { copy.appendChild(cloneNodeInto(kids[k], copyDocument, true)); }
    }
    // Copy HTML live value/dirty flags after child insertion, which itself can
    // initialize a clean textarea. The native hook reads trusted arena state.
    if (node.nodeType === 1 && node.namespaceURI === XHTML_NS &&
        (node.localName === 'input' || node.localName === 'textarea')) {
      __copyFormControlState(node.__ref, copy.__ref);
    }
    return copy;
  }
  // Set by the shadow section below, once `attachShadow` exists. Hoisting the
  // hook rather than the logic keeps the clone walker unaware of shadow trees
  // on a build where that section has not run yet.
  globalThis.__cloneNodeInto = cloneNodeInto;
  Node.prototype.cloneNode = function(deep) {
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
    var move = prepareNodeMove(this, node);
    adoptMovedRoots(move, node);
    insertNodeInto(this, node, ref ? ref.__ref : undefined);
    finalizeNodeMove(move);
    prepareScriptsAfterInsertion(this, move.roots);
    return node;
  };
  // The tree top a node hangs from: its document when connected, else the root
  // of its detached tree. moveBefore's same-root gate compares these.
  function treeTopOf(node) {
    var t = node;
    while (t.parentNode) t = t.parentNode;
    return t;
  }
  // DOM `Node.moveBefore(node, child)`: an atomic, state-preserving move — the
  // subtree never disconnects, so retained per-node state survives where
  // insertBefore's remove+insert resets it. Stricter than insertBefore by
  // design: a move never adopts, so both nodes must share one root (both under
  // this document, or both inside the same detached tree), and only
  // element/text/comment nodes move. (moveBefore plan S3.)
  Node.prototype.moveBefore = function(node, ref) {
    // Unlike insertion, moveBefore never adopts. Preserve its specified
    // hierarchy error when the source belongs to another realm's arena.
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
    // The arena currently records the disconnected + connected fallback pair
    // for a connected move. Dispatch of connectedMoveCallback belongs to move reactions.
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
    // DOM `replace`: the reference is resolved first, the replaced child is
    // removed and the new one inserted under one mutation record, and the new
    // node's own removal from wherever it was is a record of its own before it.
    var reference = oldChild.nextSibling;
    if (reference === newChild) reference = newChild.nextSibling;
    var move = prepareNodeMove(this, newChild);
    if (newChild.parentNode) newChild.parentNode.removeChild(newChild);
    recordAdoptedRoots(move);
    // Transfer before grouping: the store refuses cross-arena moves while an
    // observer transaction is active. Keep the original document snapshot.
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

  // Node-level EventTarget over the Rust listener registry (genet-events): the
  // shared binding lives in EVENT_TARGET_BOOTSTRAP. A node dispatches through the
  // registry's shadow-including path (slots, closed trees, and the window of a
  // connected node's own document); no walk happens here.
  Node.prototype.addEventListener = function(type, cb, opts) {
    eventCore.add(this, this.__ref, type, cb, opts);
  };
  Node.prototype.removeEventListener = function(type, cb, opts) {
    eventCore.remove(this, this.__ref, type, cb, opts);
  };
  // The window that terminates the path of a node connected to its document:
  // each realm's document names its own window.
  var documentWindows = globalThis.__agentTimers.eventDocumentWindows;
  if (!documentWindows) documentWindows = globalThis.__agentTimers.eventDocumentWindows = new WeakMap();
  function windowKeyOf(node) {
    var doc = node.nodeType === 9 ? node : node.ownerDocument;
    var key = doc ? applyDOMBrand(gcWeakMapGet, documentWindows, [doc]) : undefined;
    return key === undefined ? '' : key;
  }
  function dispatchNodeEvent(event, source, related) {
    if (event.__initialized === false || event.__dispatch) {
      throw new DOMException("The event is not initialized or is being dispatched.", "InvalidStateError");
    }
    var activation = event.type === 'click' && applyDOMBrand(gcWeakMapGet, mouseEvents, [event]);
    return eventCore.dispatch(this, this.__ref, event, windowKeyOf(this), !!activation, null, source, related);
  }
  // [Replaceable] Window.event. Worker realms share EventTarget but not Window.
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
    complete: function(op, node, event) {
      formBindings.complete(op, node, event, privateGet(eventTrust, event) === true);
    }
  });
  Node.prototype.dispatchEvent = function(event) {
    if (event.__initialized === false || event.__dispatch) {
      throw new DOMException("The event is not initialized or is being dispatched.", "InvalidStateError");
    }
    // A script redispatch is untrusted, including a retained UA invalid event.
    if (applyDOMBrand(gcWeakMapGet, eventTrust, [event]) !== undefined) {
      applyDOMBrand(gcWeakMapSet, eventTrust, [event, false]);
    } else {
      gcDefineProperty(event, 'isTrusted', { configurable: true, enumerable: true, value: false });
    }
    return applyDOMBrand(dispatchNodeEvent, this, [event, 'script']);
  };
  // stopPropagation halts further nodes (the current node's other listeners still
  // run). stopImmediatePropagation also halts the rest of the current node's
  // listeners — and implies stopPropagation (sets both flags), per the DOM spec.
  // Extends the shell's Event, installed before this bootstrap.
  if (globalThis.Event && globalThis.Event.prototype) {
    globalThis.Event.prototype.stopPropagation = function() { this.__stop = true; };
    globalThis.Event.prototype.stopImmediatePropagation = function() {
      this.__stop = true; this.__stopImmediate = true;
    };
    // Legacy initEvent (DOM §dom-event-initevent): (re)initialize a createEvent'd
    // event's type/bubbles/cancelable and set the initialized flag. No-op while
    // mid-dispatch, per spec.
    globalThis.Event.prototype.initEvent = function(type, bubbles, cancelable) {
      if (this.__dispatch) { return; }
      if (applyDOMBrand(gcWeakMapGet, eventTrust, [this]) !== undefined) {
        applyDOMBrand(gcWeakMapSet, eventTrust, [this, false]);
      }
      this.__initialized = true;
      this.type = String(type);
      this.bubbles = !!bubbles;
      this.cancelable = !!cancelable;
      this.defaultPrevented = false;
      this.__canceled = false;
    };
    // Legacy cancelBubble: an alias for stopPropagation (set), reflecting the
    // stop flag (get). (DOM keeps it for compat.)
    Object.defineProperty(globalThis.Event.prototype, 'cancelBubble', {
      configurable: true,
      get: function() { return !!this.__stop; },
      set: function(v) { if (v) { this.__stop = true; } },
    });
    // composedPath(): the dispatch's path as the registry computed it, trimmed
    // to what the node currently firing may see. [] outside a dispatch.
    globalThis.Event.prototype.composedPath = function() { return eventCore.composedPath(this); };
    // eventPhase constants (DOM). Instances carry a live `eventPhase` number set
    // during dispatch; these are the named values, on the constructor + proto.
    var E = globalThis.Event;
    E.NONE = 0; E.CAPTURING_PHASE = 1; E.AT_TARGET = 2; E.BUBBLING_PHASE = 3;
    E.prototype.NONE = 0; E.prototype.CAPTURING_PHASE = 1;
    E.prototype.AT_TARGET = 2; E.prototype.BUBBLING_PHASE = 3;
  }

  // CharacterData : Node — the shared text-bearing base for Text and Comment.
  // `data` / `nodeValue` read/write the node's character data; the substring
  // mutators use UTF-16 offsets and throw IndexSizeError out of range (DOM
  // "CharacterData" interface). length is the UTF-16 code-unit count.
  function CharacterData() {}
  CharacterData.prototype = Object.create(Node.prototype);
  Object.defineProperty(CharacterData.prototype, 'data', {
    configurable: true,
    get: function() { var v = __getTextContent(this.__ref); return v === null ? '' : v; },
    // Every write is DOM "replace data", so the live-range steps see a real
    // (offset, count, data) rather than a whole new string.
    set: function(v) { cdReplaceData(this, 0, this.data.length, v === null ? '' : String(v)); }
  });
  Object.defineProperty(CharacterData.prototype, 'length', {
    configurable: true, get: function() { return this.data.length; }
  });
  CharacterData.prototype.substringData = function(offset, count) {
    var d = this.data; offset = offset >>> 0;
    if (offset > d.length) throw new DOMException("offset out of range", "IndexSizeError");
    // slice (core ES), not substr (Annex B — not implemented on all backends).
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

  // Text : CharacterData. `new Text(data)` mints a detached text node;
  // splitText / wholeText round out the interface.
  function Text(data) {
    if (!(this instanceof Text)) return new Text(data);
    return wrapNode(__createTextNode(data === undefined ? '' : String(data)));
  }
  Text.prototype = Object.create(CharacterData.prototype);
  // DOM "split a Text node": the new node is placed and the live ranges moved
  // onto it *before* the original's data is truncated, which is the spec's
  // order and the only order under which a boundary past the split survives.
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
      // Concatenate this node's contiguous Text siblings (both directions).
      var start = this;
      while (start.previousSibling && start.previousSibling.nodeType === 3) start = start.previousSibling;
      var out = ''; var n = start;
      while (n && n.nodeType === 3) { out += n.data; n = n.nextSibling; }
      return out;
    }
  });
  globalThis.Text = Text;

  // Comment : CharacterData. `new Comment(data)` mints a detached comment node.
  function Comment(data) {
    if (!(this instanceof Comment)) return new Comment(data);
    return wrapNode(__createComment(data === undefined ? '' : String(data)));
  }
  Comment.prototype = Object.create(CharacterData.prototype);
  globalThis.Comment = Comment;

  // CDATASection : Text (nodeType 4). XML-only; `createCDATASection` mints it.
  function CDATASection() { throw new TypeError('Illegal constructor'); }
  CDATASection.prototype = Object.create(Text.prototype);
  Object.defineProperty(CDATASection.prototype, 'constructor', {
    configurable: true, writable: true, value: CDATASection
  });
  globalThis.CDATASection = CDATASection;

  // DocumentType : Node (nodeType 10). A real arena node now, so
  // `document.doctype`, `createDocumentType` and cloning all name the same thing.
  // Its three strings live host-side; `nodeValue` / `textContent` are null.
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

  // ProcessingInstruction : CharacterData (nodeType 7). Its `target` is the
  // node name; `data` is the shared character-data slot. Not constructible —
  // `document.createProcessingInstruction` mints it.
  function ProcessingInstruction() { throw new TypeError('Illegal constructor'); }
  ProcessingInstruction.prototype = Object.create(CharacterData.prototype);
  Object.defineProperty(ProcessingInstruction.prototype, 'constructor', {
    configurable: true, writable: true, value: ProcessingInstruction
  });
  Object.defineProperty(ProcessingInstruction.prototype, 'target', {
    configurable: true, get: function() { return __nodeName(this.__ref); }
  });
  globalThis.ProcessingInstruction = ProcessingInstruction;

  // DocumentFragment : Node. `new DocumentFragment()` mints a detached fragment;
  // querySelector(All)/getElementById scope to it (assigned after Element defines
  // the shared query functions, below).
  function DocumentFragment() {
    if (!(this instanceof DocumentFragment)) return new DocumentFragment();
    return wrapNode(__createFragment());
  }
  DocumentFragment.prototype = Object.create(Node.prototype);
  globalThis.DocumentFragment = DocumentFragment;

  // Element : Node — attributes, reflection, selectors.
  function Element() {}
  Element.prototype = Object.create(Node.prototype);
  // Filled by canvas/canvas2d.js, which owns the 2D context.
  var canvas2dBridge = globalThis.__agentTimers.canvas2dBridge = { getContext: null, has: null, resized: null,
    imageAttributeChanged: null };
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
    // Style, canvas and resource hooks react to null-namespace attributes.
    if (moSetAttribute(this.__ref, name, newValue) !== null) return;
    afterSetContentAttribute(this, name, oldValue, newValue);
  };
  function setContentAttribute(element, name, value) {
    validateName(name);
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
    // The third re-preparation trigger: a connected script element gains a
    // `src` it did not have.
    if (name === 'src' && oldValue === null && element.localName === 'script') {
      prepareScriptsAfterInsertion(element, null);
    }
  }
  Element.prototype.getAttribute = function(name) { return __getAttribute(this.__ref, attributeName(this, String(name))); };
  Object.defineProperty(Element.prototype, 'innerHTML', {
    configurable: true,
    get: function() { return String(__getInnerHtml(this.__ref)); },
    set: function(value) {
      moSetInnerHtml(this.__ref, String(value));
      var newChildren = this.childNodes;
      for (var j = 0; j < newChildren.length; j++) upgradeCustomElementTree(newChildren[j]);
      __refreshNamedProperties();
    }
  });
  Object.defineProperty(Element.prototype, 'outerHTML', {
    configurable: true,
    get: function() { return String(__getOuterHtml(this.__ref)); },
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
      var doc = ownerDocumentOf(this);
      var mode = 'xml';
      if (isHtmlDocument(doc)) mode = documentPlatformFor(doc) ? 'html-scripting' : 'html';
      var fragment = wrapNode(__parseOuterHtmlFragment(parent.__ref, doc.__ref, source, mode));
      if (!fragment) throw new DOMException('The markup is not well-formed XML.', 'SyntaxError');
      setOwnerDocumentSnapshot(snapshotMovedNodes(fragment), doc);
      upgradeCustomElementTree(fragment);
      parent.replaceChild(fragment, this);
    }
  });
  // scrollIntoView: record this element as the host's pending scroll-into-view
  // target (the host resolves it to a viewport scroll after the run). Options
  // (alignToTop / { block, inline, behavior }) are ignored for now: block-start.
  Element.prototype.scrollIntoView = function() { __scrollIntoView(this.__ref); };
  // Namespaced attributes are stored with a real (namespace, prefix, local)
  // name, so `setAttributeNS(XLINK, 'xlink:href')` and `getAttribute('xlink:href')`
  // name the same attribute from opposite directions and a MutationRecord's
  // `attributeNamespace` is the namespace rather than null.
  function nsArg(ns) { return (ns === null || ns === undefined || ns === '') ? '' : String(ns); }
  Element.prototype.setAttributeNS = function(ns, qname, value) {
    ns = nsArg(ns) || null;
    qname = String(qname); validateNS(ns, qname, true);
    var local = qname.indexOf(':') !== -1 ? qname.split(':')[1] : qname;
    var oldValue = __getAttributeNS(this.__ref, nsArg(ns), local);
    var newValue = String(value);
    moSetAttributeNS(this.__ref, nsArg(ns), qname, newValue);
    if (qname === 'style') inlineStyleStates.delete(this);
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
  Element.prototype.matches = function(sel) {
    return selectorResult(__matches(this.__ref, String(sel), String(isHtmlDocument(ownerDocumentOf(this))))) === 'true';
  };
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
  // See `wrapNode`: the one reflected member an SVG `<script>` needs.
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
  Object.defineProperty(Element.prototype, 'dataset', {
    configurable: true, get: function() { return makeDataset(this); }
  });

  // element.style: a CSSStyleDeclaration over the inline `style` content
  // attribute. Livery parses complete declaration lists before JS receives
  // ordered name/value/priority records.
  // Surface: getPropertyValue / setProperty / removeProperty / item / length /
  // cssText, plus camelCase (`style.fontSize`) and numeric-index access via a
  // Proxy. A fresh declaration is returned each access; all of them read/write
  // the same live attribute, so it stays correct (identity `el.style === el.style`
  // is not preserved — a later refinement).
  function cssKebab(s) { return s.slice(0, 2) === '--' ? s : s.replace(/[A-Z]/g, function(m) { return '-' + m.toLowerCase(); }); }
  function cssName(s) { return s.slice(0, 2) === '--' ? s : s.toLowerCase(); }
  function cssParse(text) {
    var rows = cssDecodeRows(String(__inlineStyleDeclarations(text || '')), 3);
    if (rows === null) throw new TypeError('Malformed native CSS declaration record');
    for (var i = 0; i < rows.length; i++) {
      if (!rows[i][0] || (rows[i][2] !== '' && rows[i][2] !== 'important'))
        throw new TypeError('Malformed native CSS declaration record');
    }
    return rows;
  }
  // Record grammar: LF separates rows, TAB separates fields, and each field
  // escapes backslash/LF/CR/TAB as \\, \n, \r, \t. Empty record means no rows.
  // Decode the full record before changing a declaration map.
  function cssDecodeField(field) {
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
  function cssEncodeField(field) {
    return String(field).replace(/\\/g, '\\\\').replace(/\n/g, '\\n').replace(/\r/g, '\\r').replace(/\t/g, '\\t');
  }
  function cssDecodeRows(record, width) {
    if (record === '') return [];
    var raw = record.split('\n');
    var rows = [];
    for (var i = 0; i < raw.length; i++) {
      var fields = raw[i].split('\t');
      if (fields.length !== width) return null;
      var row = [];
      for (var j = 0; j < fields.length; j++) {
        var field = cssDecodeField(fields[j]);
        if (field === null) return null;
        row.push(field);
      }
      rows.push(row);
    }
    return rows;
  }
  function cssEncodeRows(rows) {
    var lines = [];
    for (var i = 0; i < rows.length; i++) {
      var fields = [];
      for (var j = 0; j < rows[i].length; j++) fields.push(cssEncodeField(rows[i][j]));
      lines.push(fields.join('\t'));
    }
    return lines.join('\n');
  }
  function cssShorthandComponents(name) {
    var rows = cssDecodeRows(String(__inlineStyleShorthandComponents(name)), 1);
    if (rows === null || rows.some(function(row) { return !row[0]; }))
      throw new TypeError('Malformed native CSS shorthand metadata');
    return rows.map(function(row) { return row[0]; });
  }
  function cssShorthands() {
    var rows = cssDecodeRows(String(__inlineStyleShorthands()), 1);
    if (rows === null || rows.some(function(row) { return !row[0]; }))
      throw new TypeError('Malformed native CSS shorthand metadata');
    return rows.map(function(row) { return row[0]; });
  }
  function cssPendingShorthand(map, shorthand, components) {
    var pending = null;
    var priority = null;
    for (var i = 0; i < components.length; i++) {
      var index = cssIdx(map, components[i]);
      if (index < 0 || !map[index][2]) return null;
      if (priority === null) priority = map[index][3] || '';
      else if (priority !== (map[index][3] || '')) return null;
      var origin = map[index][2];
      if (origin[0] !== shorthand) return null;
      if (pending === null) pending = origin;
      else if (pending[1] !== origin[1]) return null;
    }
    return pending;
  }
  function cssShorthandSerialization(map, shorthand, components) {
    if (components.length === 0) return null;
    var rows = [];
    var first = map.length;
    var hasPending = false;
    var priority = null;
    for (var i = 0; i < components.length; i++) {
      var index = cssIdx(map, components[i]);
      if (index < 0) return null;
      if (priority === null) priority = map[index][3] || '';
      else if (priority !== (map[index][3] || '')) return null;
      first = Math.min(first, index);
      if (map[index][2]) hasPending = true;
      rows.push([components[i], map[index][1]]);
    }
    var pending = cssPendingShorthand(map, shorthand, components);
    if (pending !== null) return { first: first, value: pending[1], components: components, priority: priority };
    if (hasPending) return null;
    var value = cssDecodeField(String(__inlineStyleShorthandValue(shorthand, cssEncodeRows(rows))));
    if (value === null) throw new TypeError('Malformed native CSS shorthand value');
    return value === '' ? null : { first: first, value: value, components: components, priority: priority };
  }
  function cssSerialize(map) {
    var shorthands = cssShorthands();
    var serializations = [];
    for (var i = 0; i < shorthands.length; i++) {
      var components = cssShorthandComponents(shorthands[i]);
      var serialization = cssShorthandSerialization(map, shorthands[i], components);
      if (serialization !== null) {
        serialization.name = shorthands[i];
        serializations.push(serialization);
      }
    }
    var parts = [];
    var consumed = [];
    for (var j = 0; j < map.length; j++) consumed.push(false);
    for (var index = 0; index < map.length; index++) {
      if (consumed[index]) continue;
      var emitted = false;
      for (var k = 0; k < serializations.length; k++) {
        var candidate = serializations[k];
        if (candidate.first !== index) continue;
        parts.push(candidate.name + ': ' + candidate.value + (candidate.priority ? ' !important' : '') + ';');
        for (var c = 0; c < candidate.components.length; c++) {
          var component = cssIdx(map, candidate.components[c]);
          if (component >= 0) consumed[component] = true;
        }
        emitted = true;
        break;
      }
      if (!emitted && !consumed[index]) {
        // A pending-substitution longhand is unobservable on its own. This
        // matters after a later longhand mutation breaks an authored shorthand.
        parts.push(map[index][0] + ': ' + (map[index][2] ? '' : map[index][1]) + (map[index][3] ? ' !important' : '') + ';');
      }
    }
    return parts.join(' ');
  }
  function cssStyleValue(name, value) {
    var record = String(__inlineStyleValue(name, value));
    var split = record.indexOf('\n');
    if (split < 0) throw new TypeError('Malformed native CSS value record');
    var kind = record.slice(0, split);
    var payload = record.slice(split + 1);
    if (kind === 'invalid' && payload === '') return null;
    if (kind === 'canonical') {
      var canonical = cssDecodeField(payload);
      if (canonical === null) throw new TypeError('Malformed native CSS value record');
      return { kind: kind, entries: [[name, canonical]] };
    }
    if (kind === 'expanded') {
      var entries = cssDecodeRows(payload, 2);
      if (entries === null || entries.length === 0 || entries.some(function(row) { return !row[0]; }))
        throw new TypeError('Malformed native CSS value record');
      return { kind: kind, entries: entries };
    }
    if ((kind === 'pass' || kind === 'deferred') && payload === '')
      return { kind: kind, entries: [[name, value]] };
    throw new TypeError('Malformed native CSS value record');
  }
  function cssIdx(map, name) {
    for (var i = 0; i < map.length; i++) { if (map[i][0] === name) return i; }
    return -1;
  }
  function cssRemoveNames(map, names, preserveImportant) {
    var removed = false;
    for (var i = map.length - 1; i >= 0; i--) {
      if (names.indexOf(map[i][0]) >= 0 && !(preserveImportant && map[i][3] === 'important')) {
        map.splice(i, 1); removed = true;
      }
    }
    return removed;
  }
  function cssPut(map, name, value, pending, priority, preserveImportant) {
    var i = cssIdx(map, name);
    if (i >= 0) {
      if (preserveImportant && map[i][3] === 'important') return;
      map[i][1] = value;
      map[i][2] = pending;
      map[i][3] = priority || '';
    } else {
      map.push([name, value, pending || null, priority || '']);
    }
  }
  function cssMatchesComponents(entries, components) {
    if (entries.length !== components.length) return false;
    for (var i = 0; i < components.length; i++) {
      if (entries[i][0] !== components[i]) return false;
    }
    return true;
  }
  function cssApplyDeclaration(map, name, value, priority, fromParse) {
    var normalized = cssStyleValue(name, value);
    if (normalized === null) return false;
    var components = cssShorthandComponents(name);
    if (normalized.kind === 'expanded' &&
        (components.length === 0 || !cssMatchesComponents(normalized.entries, components)))
      throw new TypeError('Malformed native CSS shorthand expansion');
    if (normalized.kind === 'deferred' && components.length === 0)
      throw new TypeError('Malformed native CSS shorthand metadata');
    var preserveImportant = fromParse && priority !== 'important';
    if (components.length > 0) cssRemoveNames(map, [name].concat(components), preserveImportant);
    if (normalized.kind === 'expanded') {
      for (var i = 0; i < normalized.entries.length; i++) {
        cssPut(map, normalized.entries[i][0], normalized.entries[i][1], null, priority, preserveImportant);
      }
    } else if (normalized.kind === 'deferred') {
      for (var j = 0; j < components.length; j++) {
        cssPut(map, components[j], value, [name, value], priority, preserveImportant);
      }
    } else {
      cssPut(map, name, normalized.entries[0][1], null, priority, preserveImportant);
    }
    return true;
  }
  function cssCanonicalMap(map) {
    var out = [];
    for (var i = 0; i < map.length; i++) {
      cssApplyDeclaration(out, map[i][0], map[i][1], map[i][2], true);
    }
    return out;
  }
  function cssPropertyValue(map, name) {
    var direct = cssIdx(map, name);
    if (direct >= 0) return map[direct][2] ? '' : map[direct][1];
    var components = cssShorthandComponents(name);
    if (components.length === 0) return '';
    var pending = cssPendingShorthand(map, name, components);
    if (pending !== null) return pending[1];
    var rows = [];
    var priority = null;
    for (var i = 0; i < components.length; i++) {
      var component = cssIdx(map, components[i]);
      if (component < 0 || map[component][2]) return '';
      if (priority === null) priority = map[component][3] || '';
      else if (priority !== (map[component][3] || '')) return '';
      rows.push([components[i], map[component][1]]);
    }
    var shorthand = cssDecodeField(String(__inlineStyleShorthandValue(name, cssEncodeRows(rows))));
    if (shorthand === null) throw new TypeError('Malformed native CSS shorthand value');
    return shorthand;
  }
  function cssPropertyPriority(map, name) {
    var direct = cssIdx(map, name);
    if (direct >= 0) return map[direct][3] || '';
    var components = cssShorthandComponents(name);
    var shorthand = cssShorthandSerialization(map, name, components);
    return shorthand === null ? '' : shorthand.priority;
  }
  function cssRemoveProperty(map, name) {
    return cssRemoveNames(map, [name].concat(cssShorthandComponents(name)));
  }
  // The content attribute cannot retain the internal pending-substitution
  // marker. Keep that unobservable state beside the element while its serialized
  // attribute is unchanged, and invalidate it if the attribute is edited by a
  // different DOM path.
  var inlineStyleStates = new WeakMap();
  function cssCloneMap(map) {
    var cloned = [];
    for (var i = 0; i < map.length; i++) {
      cloned.push([map[i][0], map[i][1], map[i][2] ? [map[i][2][0], map[i][2][1]] : null, map[i][3] || '']);
    }
    return cloned;
  }
  function makeStyleDecl(el) {
    function read() {
      var text = el.getAttribute('style');
      var state = inlineStyleStates.get(el);
      if (state && state.text === text) return cssCloneMap(state.map);
      return cssCanonicalMap(cssParse(text));
    }
    function write(map) {
      var text = map.length === 0 ? null : cssSerialize(map);
      if (text === null) el.removeAttribute('style'); else el.setAttributeNS(null, 'style', text);
      inlineStyleStates.set(el, { text: text, map: cssCloneMap(map) });
    }
    var api = {
      getPropertyValue: function(name) { return cssPropertyValue(read(), cssName(String(name))); },
      getPropertyPriority: function(name) { return cssPropertyPriority(read(), cssName(String(name))); },
      setProperty: function(name, value, priority) {
        name = cssName(String(name));
        value = (value === undefined || value === null) ? '' : String(value);
        priority = priority === undefined ? '' : String(priority).trim().toLowerCase();
        if (priority !== '' && priority !== 'important') return;
        var m = read();
        if (value === '') { if (cssRemoveProperty(m, name)) write(m); return; }
        if (cssApplyDeclaration(m, name, value, priority)) write(m);
      },
      removeProperty: function(name) {
        name = cssName(String(name));
        var m = read(); var old = cssPropertyValue(m, name);
        if (cssRemoveProperty(m, name)) write(m);
        return old;
      },
      item: function(i) { var m = read(); i = i >>> 0; return i < m.length ? m[i][0] : ''; },
    };
    Object.defineProperty(api, 'length', { configurable: true, get: function() { return read().length; } });
    Object.defineProperty(api, 'cssText', {
      configurable: true,
      get: function() { return cssSerialize(read()); },
      set: function(v) { write(cssCanonicalMap(cssParse(v))); },
    });
    var reserved = { getPropertyValue: 1, getPropertyPriority: 1, setProperty: 1, removeProperty: 1, item: 1, length: 1, cssText: 1 };
    return new Proxy(api, {
      get: function(target, prop) {
        if (typeof prop !== 'string' || reserved[prop]) { return target[prop]; }
        if (/^[0-9]+$/.test(prop)) { return target.item(Number(prop)); }
        return target.getPropertyValue(cssKebab(prop));
      },
      set: function(target, prop, value) {
        if (typeof prop === 'string' && !reserved[prop] && !/^[0-9]+$/.test(prop)) {
          target.setProperty(cssKebab(prop), value);
        } else {
          // reserved (e.g. `cssText`) / numeric: run the target's own setter.
          target[prop] = value;
        }
        return true;
      },
      has: function(target, prop) {
        if (typeof prop === 'string' && reserved[prop]) { return true; }
        return typeof prop === 'string' && target.getPropertyValue(cssKebab(prop)) !== '';
      },
    });
  }
  Object.defineProperty(Element.prototype, 'style', {
    configurable: true,
    get: function() { return makeStyleDecl(this); },
    // CSSOM's [PutForwards=cssText]: assigning a string to `element.style`
    // replaces the declaration block rather than the declaration object.
    set: function(value) { makeStyleDecl(this).cssText = String(value); },
  });

  // window.getComputedStyle(el): a read-only CSSStyleDeclaration whose property
  // reads go through the host computed-style seam (`__computedStyleValue`, which
  // calls the host's ComputedStyleHandler over its layout). No handler / unstyled
  // / unsupported property -> "". Enumeration (length / item / iteration over all
  // computed longhands) is not supported in this first cut.
  function makeComputedStyle(el, context) {
    var ref = el ? el.__ref : 0;
    function val(name) {
      var v = context
        ? __computedStyleValueInContext(context.__ref, ref, name)
        : __computedStyleValue(ref, name);
      return v === null ? '' : v;
    }
    var api = {
      getPropertyValue: function(name) { return val(String(name).toLowerCase()); },
      setProperty: function() {},          // read-only
      removeProperty: function() { return ''; }, // read-only
      item: function() { return ''; },     // enumeration unsupported (first cut)
    };
    Object.defineProperty(api, 'length', { configurable: true, get: function() { return 0; } });
    Object.defineProperty(api, 'cssText', { configurable: true, get: function() { return ''; }, set: function() {} });
    var reserved = { getPropertyValue: 1, setProperty: 1, removeProperty: 1, item: 1, length: 1, cssText: 1 };
    return new Proxy(api, {
      get: function(target, prop) {
        if (typeof prop !== 'string' || reserved[prop]) { return target[prop]; }
        if (/^[0-9]+$/.test(prop)) { return ''; }
        return val(cssKebab(prop));
      },
      set: function() { return true; }, // read-only: ignore writes
      has: function(target, prop) {
        if (typeof prop === 'string' && reserved[prop]) { return true; }
        return typeof prop === 'string' && !/^[0-9]+$/.test(prop) && val(cssKebab(prop)) !== '';
      },
    });
  }
  globalThis.getComputedStyle = function(el) { return makeComputedStyle(el); };
  if (globalThis.window) { globalThis.window.getComputedStyle = globalThis.getComputedStyle; }

  // The selected style engine classifies two-argument CSS.supports queries.
  // One-string declarations use the same CSS-owner parser as inline style;
  // condition grammar is a later surface.
  var cssApi = globalThis.CSS || {};
  cssApi.supports = function(property, value) {
    if (arguments.length < 2) {
      var declarations = cssParse(String(property));
      if (declarations.length !== 1 || declarations[0][2]) return false;
      property = declarations[0][0];
      value = declarations[0][1];
    }
    return String(__supportsStyleValue(cssName(String(property)), String(value))) === 'true';
  };
  globalThis.CSS = cssApi;
  if (globalThis.window) { globalThis.window.CSS = cssApi; }

  // Retained author stylesheets. The selected CSS engine owns the actual rule
  // objects; these live wrappers ask it for counts and route CSSOM mutation into
  // its parser. Keys come from the host rather than list indices, so a wrapper
  // remains attached to the same `<style>` / `<link>` while the live list changes.
  function cssomMutationResult(record) {
    var text = String(record);
    var cut = text.indexOf('\n');
    var kind = cut < 0 ? text : text.slice(0, cut);
    var detail = cut < 0 ? '' : text.slice(cut + 1);
    if (kind === 'index') throw new DOMException(detail, 'IndexSizeError');
    if (kind === 'syntax') throw new DOMException(detail, 'SyntaxError');
    return Number(detail);
  }
  function CSSRule() {}
  CSSRule.STYLE_RULE = 1; CSSRule.IMPORT_RULE = 3; CSSRule.MEDIA_RULE = 4; CSSRule.FONT_FACE_RULE = 5;
  CSSRule.KEYFRAMES_RULE = 7; CSSRule.KEYFRAME_RULE = 8; CSSRule.CONTAINER_RULE = 17;
  function MediaList(text) { this.__text = text || ''; }
  Object.defineProperty(MediaList.prototype, 'mediaText', {
    configurable: true,
    get: function() { return this.__text; },
  });
  MediaList.prototype.toString = function() { return this.__text; };

  function cssomPath(path) { return path.length ? path.join('/') : ''; }
  function cssomRuleType(kind) {
    if (kind === 'style') return CSSRule.STYLE_RULE;
    if (kind === 'import') return CSSRule.IMPORT_RULE;
    if (kind === 'font-face') return CSSRule.FONT_FACE_RULE;
    if (kind === 'media') return CSSRule.MEDIA_RULE;
    if (kind === 'keyframes') return CSSRule.KEYFRAMES_RULE;
    if (kind === 'keyframe') return CSSRule.KEYFRAME_RULE;
    if (kind === 'container') return CSSRule.CONTAINER_RULE;
    return 0;
  }
  // Author-rule declarations are intentionally read-only: nested-rule mutation
  // needs a parser/resource transaction, while CSSStyleSheet root mutation is
  // already routed through the retained engine. The surface still supplies the
  // standard reads needed for CSSStyleRule and CSSKeyframeRule inspection.
  function makeRuleStyleDecl(text) {
    function read() { return cssCanonicalMap(cssParse(text)); }
    var api = {
      getPropertyValue: function(name) {
        return cssPropertyValue(read(), cssName(String(name)));
      },
      getPropertyPriority: function(name) {
        return cssPropertyPriority(read(), cssName(String(name)));
      },
      setProperty: function() {}, removeProperty: function() { return ''; },
      item: function(i) { var m = read(); i = i >>> 0; return i < m.length ? m[i][0] : ''; },
    };
    Object.defineProperty(api, 'length', { configurable: true, get: function() { return read().length; } });
    Object.defineProperty(api, 'cssText', { configurable: true, get: function() { return text || ''; }, set: function() {} });
    return new Proxy(api, {
      get: function(target, prop) {
        if (typeof prop !== 'string' || prop === 'getPropertyValue' || prop === 'getPropertyPriority' || prop === 'setProperty' || prop === 'removeProperty' || prop === 'item' || prop === 'length' || prop === 'cssText') return target[prop];
        if (/^[0-9]+$/.test(prop)) return target.item(Number(prop));
        return target.getPropertyValue(cssKebab(prop));
      },
      set: function() { return true; },
    });
  }
  function CSSRuleList(sheetKey, path, parentRule) {
    this.__sheetKey = String(sheetKey); this.__path = path || []; this.__parentRule = parentRule || null;
  }
  Object.defineProperty(CSSRuleList.prototype, 'length', {
    configurable: true,
    get: function() { var n = Number(__styleSheetRuleCount(this.__sheetKey, cssomPath(this.__path))); return n < 0 ? 0 : n; }
  });
  CSSRuleList.prototype.item = function(index) {
    index = Number(index) >>> 0;
    return index >= this.length ? null : cssomRule(this.__sheetKey, this.__path.concat([index]), this.__parentRule);
  };
  function makeRuleList(sheetKey, path, parentRule) {
    var list = new CSSRuleList(sheetKey, path, parentRule);
    return new Proxy(list, { get: function(target, prop) {
      if (typeof prop === 'string' && /^[0-9]+$/.test(prop)) return target.item(Number(prop));
      return target[prop];
    }});
  }
  function CSSRuleBase(sheetKey, path, parentRule) {
    this.__sheetKey = String(sheetKey); this.__path = path; this.__parentRule = parentRule || null;
  }
  CSSRuleBase.prototype = Object.create(CSSRule.prototype); CSSRuleBase.prototype.constructor = CSSRuleBase;
  Object.defineProperty(CSSRuleBase.prototype, 'cssText', { configurable: true, get: function() {
    var text = __styleSheetRuleText(this.__sheetKey, cssomPath(this.__path)); return text === null ? '' : String(text);
  }});
  Object.defineProperty(CSSRuleBase.prototype, 'type', { configurable: true, get: function() {
    var kind = __styleSheetRuleKind(this.__sheetKey, cssomPath(this.__path)); return cssomRuleType(kind === null ? '' : String(kind));
  }});
  Object.defineProperty(CSSRuleBase.prototype, 'parentStyleSheet', { configurable: true, get: function() { return cssomSheet(this.__sheetKey); }});
  Object.defineProperty(CSSRuleBase.prototype, 'parentRule', { configurable: true, get: function() { return this.__parentRule; }});
  function CSSStyleRule(sheetKey, path, parentRule) { CSSRuleBase.call(this, sheetKey, path, parentRule); }
  CSSStyleRule.prototype = Object.create(CSSRuleBase.prototype); CSSStyleRule.prototype.constructor = CSSStyleRule;
  Object.defineProperty(CSSStyleRule.prototype, 'selectorText', { configurable: true, get: function() {
    var value = __styleSheetRuleSelectorText(this.__sheetKey, cssomPath(this.__path)); return value === null ? '' : String(value);
  }});
  Object.defineProperty(CSSStyleRule.prototype, 'style', { configurable: true, get: function() {
    var value = __styleSheetRuleStyleText(this.__sheetKey, cssomPath(this.__path)); return makeRuleStyleDecl(value === null ? '' : String(value));
  }});
  function CSSFontFaceRule(sheetKey, path, parentRule) { CSSRuleBase.call(this, sheetKey, path, parentRule); }
  CSSFontFaceRule.prototype = Object.create(CSSRuleBase.prototype); CSSFontFaceRule.prototype.constructor = CSSFontFaceRule;
  Object.defineProperty(CSSFontFaceRule.prototype, 'style', { configurable: true, get: function() {
    var value = __styleSheetRuleStyleText(this.__sheetKey, cssomPath(this.__path)); return makeRuleStyleDecl(value === null ? '' : String(value));
  }});
  function CSSGroupingRule(sheetKey, path, parentRule) {
    CSSRuleBase.call(this, sheetKey, path, parentRule); this.__rules = makeRuleList(sheetKey, path, this);
  }
  CSSGroupingRule.prototype = Object.create(CSSRuleBase.prototype); CSSGroupingRule.prototype.constructor = CSSGroupingRule;
  Object.defineProperty(CSSGroupingRule.prototype, 'cssRules', { configurable: true, get: function() { return this.__rules; }});
  function CSSMediaRule(sheetKey, path, parentRule) { CSSGroupingRule.call(this, sheetKey, path, parentRule); }
  CSSMediaRule.prototype = Object.create(CSSGroupingRule.prototype); CSSMediaRule.prototype.constructor = CSSMediaRule;
  Object.defineProperty(CSSMediaRule.prototype, 'media', { configurable: true, get: function() {
    var value = __styleSheetRuleConditionText(this.__sheetKey, cssomPath(this.__path)); return new MediaList(value === null ? '' : String(value));
  }});
  function CSSContainerRule(sheetKey, path, parentRule) { CSSGroupingRule.call(this, sheetKey, path, parentRule); }
  CSSContainerRule.prototype = Object.create(CSSGroupingRule.prototype); CSSContainerRule.prototype.constructor = CSSContainerRule;
  Object.defineProperty(CSSContainerRule.prototype, 'conditionText', { configurable: true, get: function() {
    var value = __styleSheetRuleConditionText(this.__sheetKey, cssomPath(this.__path)); return value === null ? '' : String(value);
  }});
  Object.defineProperty(CSSContainerRule.prototype, 'containerName', { configurable: true, get: function() {
    var value = __styleSheetRuleName(this.__sheetKey, cssomPath(this.__path)); return value === null ? '' : String(value);
  }});
  function CSSKeyframesRule(sheetKey, path, parentRule) { CSSGroupingRule.call(this, sheetKey, path, parentRule); }
  CSSKeyframesRule.prototype = Object.create(CSSGroupingRule.prototype); CSSKeyframesRule.prototype.constructor = CSSKeyframesRule;
  Object.defineProperty(CSSKeyframesRule.prototype, 'name', { configurable: true, get: function() {
    var value = __styleSheetRuleName(this.__sheetKey, cssomPath(this.__path)); return value === null ? '' : String(value);
  }});
  function CSSKeyframeRule(sheetKey, path, parentRule) { CSSRuleBase.call(this, sheetKey, path, parentRule); }
  CSSKeyframeRule.prototype = Object.create(CSSRuleBase.prototype); CSSKeyframeRule.prototype.constructor = CSSKeyframeRule;
  Object.defineProperty(CSSKeyframeRule.prototype, 'keyText', { configurable: true, get: function() {
    var value = __styleSheetRuleKeyText(this.__sheetKey, cssomPath(this.__path)); return value === null ? '' : String(value);
  }});
  Object.defineProperty(CSSKeyframeRule.prototype, 'style', { configurable: true, get: function() {
    var value = __styleSheetRuleStyleText(this.__sheetKey, cssomPath(this.__path)); return makeRuleStyleDecl(value === null ? '' : String(value));
  }});
  function CSSImportRule(sheetKey, index) { CSSRuleBase.call(this, sheetKey, [index], null); this.__index = index; }
  CSSImportRule.prototype = Object.create(CSSRuleBase.prototype); CSSImportRule.prototype.constructor = CSSImportRule;
  Object.defineProperty(CSSImportRule.prototype, 'href', { configurable: true, get: function() {
    var href = __styleSheetImportHref(this.__sheetKey, String(this.__index)); return href === null ? '' : String(href);
  }});
  Object.defineProperty(CSSImportRule.prototype, 'media', { configurable: true, get: function() {
    var media = __styleSheetImportMedia(this.__sheetKey, String(this.__index)); return new MediaList(media === null ? '' : String(media));
  }});
  Object.defineProperty(CSSImportRule.prototype, 'styleSheet', { configurable: true, get: function() {
    var child = __styleSheetImportChildKey(this.__sheetKey, String(this.__index)); return child === null ? null : cssomSheet(String(child));
  }});
  function CSSStyleSheet(sheetKey) {
    if (!(this instanceof CSSStyleSheet) || sheetKey === undefined) throw new TypeError('Illegal constructor');
    this.__sheetKey = String(sheetKey); this.__rules = makeRuleList(this.__sheetKey, [], null);
  }
  Object.defineProperty(CSSStyleSheet.prototype, 'cssRules', { configurable: true, get: function() { return this.__rules; }});
  Object.defineProperty(CSSStyleSheet.prototype, 'ownerNode', { configurable: true, get: function() { return wrapNode(__styleSheetOwnerNode(this.__sheetKey)); }});
  Object.defineProperty(CSSStyleSheet.prototype, 'ownerRule', { configurable: true, get: function() {
    var parent = __styleSheetOwnerImportParentKey(this.__sheetKey); if (parent === null) return null;
    var index = Number(__styleSheetOwnerImportIndex(this.__sheetKey)); return index < 0 ? null : cssomImportRule(String(parent), index);
  }});
  CSSStyleSheet.prototype.insertRule = function(rule, index) {
    index = index === undefined ? 0 : (Number(index) >>> 0);
    var result = cssomMutationResult(__insertRule(this.__sheetKey, String(rule), String(index)));
    invalidateCssomRuleCache(this.__sheetKey); return result;
  };
  CSSStyleSheet.prototype.deleteRule = function(index) {
    cssomMutationResult(__deleteRule(this.__sheetKey, String(Number(index) >>> 0)));
    invalidateCssomRuleCache(this.__sheetKey);
  };
  var cssomSheetCache = {}; var cssomRuleCache = {}; var cssomImportCache = {};
  function invalidateCssomRuleCache(sheetKey) {
    var prefix = String(sheetKey) + '\u0000';
    for (var key in cssomRuleCache) if (key.indexOf(prefix) === 0) delete cssomRuleCache[key];
  }
  function cssomSheet(sheetKey) { sheetKey = String(sheetKey); if (!cssomSheetCache[sheetKey]) cssomSheetCache[sheetKey] = new CSSStyleSheet(sheetKey); return cssomSheetCache[sheetKey]; }
  function cssomImportRule(sheetKey, index) {
    var key = String(sheetKey) + '\u0000' + String(index); if (!cssomImportCache[key]) cssomImportCache[key] = new CSSImportRule(String(sheetKey), index); return cssomImportCache[key];
  }
  function cssomRule(sheetKey, path, parentRule) {
    var encoded = cssomPath(path), kind = __styleSheetRuleKind(String(sheetKey), encoded);
    if (kind === null) return null; kind = String(kind);
    if (kind === 'import') return path.length === 1 ? cssomImportRule(sheetKey, path[0]) : null;
    var cacheKey = String(sheetKey) + '\u0000' + encoded, rule = cssomRuleCache[cacheKey];
    if (rule) return rule;
    if (kind === 'style') rule = new CSSStyleRule(sheetKey, path, parentRule);
    else if (kind === 'font-face') rule = new CSSFontFaceRule(sheetKey, path, parentRule);
    else if (kind === 'media') rule = new CSSMediaRule(sheetKey, path, parentRule);
    else if (kind === 'container') rule = new CSSContainerRule(sheetKey, path, parentRule);
    else if (kind === 'keyframes') rule = new CSSKeyframesRule(sheetKey, path, parentRule);
    else if (kind === 'keyframe') rule = new CSSKeyframeRule(sheetKey, path, parentRule);
    else return null;
    cssomRuleCache[cacheKey] = rule; return rule;
  }
  function StyleSheetList() {}
  function styleSheetListLength(list) {
    // The host supplies author sheets for the browsing context's document.
    return list === documentStyleSheets ? Number(__styleSheetCount()) : 0;
  }
  Object.defineProperty(StyleSheetList.prototype, 'length', {
    configurable: true, get: function() { return styleSheetListLength(this); }
  });
  StyleSheetList.prototype.item = function(index) {
    index = Number(index) >>> 0;
    if (index >= styleSheetListLength(this)) return null;
    var key = String(__styleSheetKey(String(index)));
    if (key === '-1') return null;
    return cssomSheet(key);
  };
  var documentStyleSheets = new Proxy(new StyleSheetList(), {
    get: function(target, prop, receiver) {
      if (typeof prop === 'string' && /^[0-9]+$/.test(prop)) return receiver.item(Number(prop));
      return Reflect.get(target, prop, receiver);
    }
  });
  globalThis.CSSRuleList = CSSRuleList;
  globalThis.CSSRule = CSSRule;
  globalThis.CSSImportRule = CSSImportRule;
  globalThis.CSSFontFaceRule = CSSFontFaceRule;
  globalThis.CSSStyleRule = CSSStyleRule;
  globalThis.CSSGroupingRule = CSSGroupingRule;
  globalThis.CSSMediaRule = CSSMediaRule;
  globalThis.CSSContainerRule = CSSContainerRule;
  globalThis.CSSKeyframesRule = CSSKeyframesRule;
  globalThis.CSSKeyframeRule = CSSKeyframeRule;
  globalThis.CSSStyleSheet = CSSStyleSheet;
  globalThis.MediaList = MediaList;
  globalThis.StyleSheetList = StyleSheetList;

  // querySelector / querySelectorAll, shared by Element, Document and fragment.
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

  // Element and Document descendant queries return live HTMLCollections.
  function getElementsByTagName(tag) {
    var scope = this, ref = this.__ref; tag = String(tag);
    var html = String(isHtmlDocument(scope.nodeType === 9 ? scope : ownerDocumentOf(scope)));
    return makeHtmlCollection(function() {
      var n = +__elementsByTagNameCount(ref, tag, html);
      var out = [];
      for (var i = 0; i < n; i++) { out.push(wrapNode(__elementsByTagNameItem(ref, tag, String(i), html))); }
      return out;
    });
  }
  var queryTagNameNS = globalThis.__elementsByTagNameNS;
  delete globalThis.__elementsByTagNameNS;
  function liveElementsByTagNameNS(scope, namespace, localName, matches) {
    return makeHtmlCollection(function() {
      var out = [];
      queryTagNameNS(privateGet(formRefs, scope), namespace, localName, function(nodeRef) {
        if (!matches || matches(nodeRef)) out.push(wrapNode(nodeRef));
      });
      return out;
    });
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
  function getElementsByClassName(cls) {
    var ref = this.__ref;
    var want = String(cls).trim().split(/\s+/).filter(function(s) { return s.length; });
    return makeHtmlCollection(function() {
      var n = +__elementsByTagNameCount(ref, '*');
      var out = [];
      for (var i = 0; i < n; i++) {
        var el = wrapNode(__elementsByTagNameItem(ref, '*', String(i)));
        var have = (el.getAttribute('class') || '').trim().split(/\s+/);
        var ok = true;
        for (var j = 0; j < want.length; j++) { if (have.indexOf(want[j]) === -1) { ok = false; break; } }
        if (ok && want.length) out.push(el);
      }
      return out;
    });
  }
  Element.prototype.getElementsByTagName = getElementsByTagName;
  Element.prototype.getElementsByTagNameNS = makeGetElementsByTagNameNS(1);
  Element.prototype.getElementsByClassName = getElementsByClassName;

  // Element-only tree views: children (a live HTMLCollection of element children),
  // the element siblings, count.
  Object.defineProperty(Element.prototype, 'children', {
    configurable: true,
    get: function() {
      var self = this;
      return makeHtmlCollection(function() {
        return rawChildNodes(self).filter(function(n) { return n.nodeType === 1; });
      });
    }
  });
  Object.defineProperty(Element.prototype, 'firstElementChild', {
    configurable: true, get: function() { var c = this.children; return c.length ? c[0] : null; }
  });
  Object.defineProperty(Element.prototype, 'lastElementChild', {
    configurable: true, get: function() { var c = this.children; return c.length ? c[c.length - 1] : null; }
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

  // ChildNode / ParentNode mixins (DOM §4.2.6-7). Every entry point runs the
  // spec's "convert nodes into a node": a lone node stays itself, a string
  // becomes a text node, and two or more become one DocumentFragment — which is
  // why these can be one insert each rather than a loop, now that inserting a
  // fragment moves its children.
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
  // The spec's "viable previous/next sibling": the nearest sibling that is not
  // itself one of the nodes being inserted, so `after(this)` and friends behave.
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
      // Create string nodes without moving existing nodes, then validate the
      // complete final document shape before conversion into a fragment.
      var inputs = [];
      for (var a = 0; a < arguments.length; a++) inputs.push(toNode(arguments[a], doc));
      ensureInsertionNodes(this, inputs, undefined, undefined, true);
      var node = inputs.length ? convertNodes(inputs, doc) : null;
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
  // -- Attr and NamedNodeMap -------------------------------------------------
  // Native Attr nodes use an owner link outside the DOM tree.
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
    var ownerRef = __attributeOwner(ref);
    __setAttributeNodeValue(ref, value);
    if (ownerRef) {
      if (!formNamespace(ref)) handlerAttributeMutated(nativeBodyLoadLocalName(ref));
      if (__nodeName(ref) === 'style') inlineStyleStates.delete(wrapNode(ownerRef));
      moAfterMutation(ownerRef);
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

  // NamedNodeMap is a live view of the element's ordered attribute list.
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
    var old = wrapNode(__setAttributeNode(elementRef, ref));
    ownerDocuments.set(attr, doc);
    if (old) ownerDocuments.set(old, doc);
    if (!formNamespace(ref)) handlerAttributeMutated(nativeBodyLoadLocalName(ref));
    if (__nodeName(ref) === 'style') inlineStyleStates.delete(el);
    moAfterMutation(elementRef);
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
  // `ParentNode`'s element views belong to every parent node, not only to
  // elements: a `DocumentFragment` — and therefore a `ShadowRoot`, which is one
  // — answers `children` / `firstElementChild` the same way. They were defined
  // on `Element.prototype` alone, so a shadow root reported `undefined` for all
  // four. (`Document`'s own copy is left alone: that is a separate gap, and
  // this lane measures what it changes.)
  for (var pnI = 0; pnI < 4; pnI++) {
    var pnName = ['children', 'firstElementChild', 'lastElementChild', 'childElementCount'][pnI];
    var pnDesc = Object.getOwnPropertyDescriptor(Element.prototype, pnName);
    if (pnDesc) Object.defineProperty(DocumentFragment.prototype, pnName, pnDesc);
  }

  // Keyed by the **local name**, case-sensitively: a valid custom element name
  // contains no ASCII uppercase, so folding the key would let `foo-BAR` match a
  // `foo-bar` definition.
  function customElementKey(local, isValue) {
    return String(local) + '\n' + String(isValue);
  }

  function customElementSyntaxError(name) {
    return new (globalThis.DOMException || TypeError)('invalid custom element name', 'SyntaxError');
  }

  function isValidCustomElementName(name) {
    name = String(name);
    if (reservedCustomElementNames[name]) return false;
    if (name.indexOf('-') === -1) return false;
    // PotentialCustomElementName is `[a-z] PCENChar* '-' PCENChar*`: the first
    // code point must be ASCII lowercase, and no ASCII uppercase may appear.
    var first = name.charCodeAt(0);
    if (!(first >= 97 && first <= 122)) return false;
    if (/[A-Z]/.test(name)) return false;
    try {
      validateName(name);
    } catch (_) {
      return false;
    }
    return true;
  }

  function customElementCallback(holder, name) {
    var value = holder[name];
    if (value !== undefined && typeof value !== 'function') {
      throw new TypeError(name + ' must be a function');
    }
    return value || null;
  }

  function toDomStringSequence(value) {
    if (value === undefined || value === null) return [];
    var iter = value[Symbol.iterator];
    if (typeof iter !== 'function') throw new TypeError('value is not iterable');
    var iterator = iter.call(value);
    var out = [];
    while (true) {
      var step = iterator.next();
      if (step.done) return out;
      out.push(String(step.value));
    }
  }

  function setElementPrototype(el, proto) {
    if (Object.setPrototypeOf) Object.setPrototypeOf(el, proto);
    else el.__proto__ = proto;
  }

  function isClassConstructor(ctor) {
    try { return /^class\b/.test(Function.prototype.toString.call(ctor)); }
    catch (_) { return false; }
  }

  function customElementDefinitionForRef(ref, local) {
    var isValue = __getAttribute(ref, 'is');
    if (isValue !== null) {
      return customizedBuiltInDefinitions[customElementKey(local, isValue)] || null;
    }
    return autonomousCustomElementDefinitions[String(local)] || null;
  }

  function customElementDefinitionForElement(el) {
    if (!el || el.nodeType !== 1 || el.namespaceURI !== XHTML_NS) return null;
    var isValue = el.getAttribute('is');
    if (isValue !== null) {
      return customizedBuiltInDefinitions[customElementKey(el.localName, isValue)] || null;
    }
    return autonomousCustomElementDefinitions[el.localName] || null;
  }

  // ---- HTML custom element reactions (§4.13.6) ----
  //
  // The arena records, at each mutation, which custom elements were connected,
  // disconnected, adopted or had an attribute changed. Every member the IDL
  // marks [CEReactions] runs inside `ceReactionsScope`: it pushes an element
  // queue, and on the way out drains the arena's candidates into reactions and
  // invokes that queue before returning to its caller. Candidates recorded
  // with no scope open (the parser, a native host edit) go to the backup
  // element queue, processed in a microtask.
  var ceApply = Reflect.apply;
  var ceShared = globalThis.__agentTimers.ceReactions ||
      (globalThis.__agentTimers.ceReactions = { active: false });
  var ceReactionsStack = [];
  var ceBackupQueue = [];
  var ceBackupScheduled = false;
  var ceElementReactions = new WeakMap();
  var ceResolved = Promise.resolve();
  var ceThen = Promise.prototype.then;

  function ceEnqueueElement(el) {
    if (ceReactionsStack.length) {
      ceReactionsStack[ceReactionsStack.length - 1].push(el);
      return;
    }
    ceBackupQueue.push(el);
    if (ceBackupScheduled) return;
    ceBackupScheduled = true;
    ceApply(ceThen, ceResolved, [ceProcessBackupQueue]);
  }

  function ceProcessBackupQueue() {
    ceBackupScheduled = false;
    ceDrainCandidates();
    var queue = ceBackupQueue;
    ceBackupQueue = [];
    ceInvokeReactions(queue);
  }

  function ceReactionList(el) {
    var list = ceElementReactions.get(el);
    if (!list) {
      list = [];
      ceElementReactions.set(el, list);
    }
    return list;
  }

  // HTML's "enqueue a custom element callback reaction". Callbacks come from
  // the definition, captured at define time, not from the element's prototype.
  function ceEnqueueCallback(el, name, args) {
    var def = upgradedCustomElements.get(el);
    if (!def) return;
    var callback = def.callbacks[name];
    if (!callback) return;
    if (name === 'attributeChangedCallback' && !observesAttribute(def, args[0])) return;
    ceReactionList(el).push({ callback: callback, args: args });
    ceEnqueueElement(el);
  }

  function ceInvokeReactions(queue) {
    for (var i = 0; i < queue.length; i++) {
      var el = queue[i];
      var list = ceElementReactions.get(el);
      while (list && list.length) {
        var reaction = list.shift();
        try {
          ceApply(reaction.callback, el, reaction.args);
        } catch (err) {
          reportListenerException(err);
        }
      }
    }
  }

  // Move the arena's candidates into reactions. Enqueueing only: nothing is
  // invoked here, so this is safe at any point a scope is open.
  function ceDrainCandidates() {
    if (!ceShared.active) return;
    if (domAgentDispatch) return domAgentDispatch('ceFlush');
    ceRecords(__ceTake());
  }

  function ceUnescape(text) {
    return text.replace(/\\(.)/g, function(_, c) {
      return c === 'n' ? '\n' : c === 'r' ? '\r' : c === 't' ? '\t' : c;
    });
  }

  function ceRecords(blob) {
    if (!blob) return;
    var lines = String(blob).split('\n');
    for (var i = 0; i < lines.length; i++) {
      var f = lines[i].split('\t');
      var el = nodeByRawId(f[1]);
      if (!el || !upgradedCustomElements.get(el)) continue;
      if (f[0] === 'C') ceEnqueueCallback(el, 'connectedCallback', []);
      else if (f[0] === 'D') ceEnqueueCallback(el, 'disconnectedCallback', []);
      else if (f[0] === 'J') {
        ceEnqueueCallback(el, 'adoptedCallback', [nodeByRawId(f[2]), nodeByRawId(f[3])]);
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

  // HTML's [CEReactions]: push an element queue, run the member, then drain
  // and invoke that queue before returning.
  function ceRunScoped(fn, self, args) {
    ceReactionsStack.push([]);
    try {
      return ceApply(fn, self, args);
    } finally {
      ceDrainCandidates();
      ceInvokeReactions(ceReactionsStack.pop());
    }
  }

  function ceReactionsScope(fn) {
    var scoped = function() {
      if (!ceShared.active) return ceApply(fn, this, arguments);
      return ceRunScoped(fn, this, arguments);
    };
    Object.defineProperty(scoped, 'name', { configurable: true, value: fn.name });
    Object.defineProperty(scoped, 'length', { configurable: true, value: fn.length });
    return scoped;
  }

  // The first definition in any realm of the agent turns recording on in
  // every arena of the agent.
  function ceActivate() {
    if (ceShared.active) return;
    ceShared.active = true;
    if (domAgentDispatch) domAgentDispatch('ceActive', true);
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
    if (!ceBackupScheduled && ceBackupQueue.length) {
      ceBackupScheduled = true;
      ceApply(ceThen, ceResolved, [ceProcessBackupQueue]);
    }
  };

  function observesAttribute(def, attr) {
    var observed = def && def.observedAttributes;
    if (!observed) return false;
    for (var i = 0; i < observed.length; i++) {
      if (observed[i] === attr) return true;
    }
    return false;
  }

  // Upgrade step 3: an attributeChangedCallback for each attribute the element
  // already has, in its attribute list order, with its namespace.
  function enqueueInitialAttributeReactions(el, def) {
    if (!def || !def.observedAttributes || !def.observedAttributes.length) return;
    var attrs = el.attributes;
    for (var i = 0; i < attrs.length; i++) {
      var attr = attrs[i];
      ceEnqueueCallback(el, 'attributeChangedCallback',
        [attr.localName, null, attr.value, attr.namespaceURI]);
    }
  }

  function constructCustomElementWithStack(el, def) {
    htmlElementConstructionStack.push(el);
    try {
      Reflect.construct(def.ctor, [], def.ctor);
    } finally {
      if (htmlElementConstructionStack[htmlElementConstructionStack.length - 1] === el) {
        htmlElementConstructionStack.pop();
      }
    }
  }

  function constructCustomElement(el, def) {
    if (isClassConstructor(def.ctor)) {
      constructCustomElementWithStack(el, def);
    } else {
      try {
        def.ctor.call(el);
      } catch (err) {
        var msg = String((err && err.message) || err).toLowerCase();
        if (typeof Reflect === 'object' && Reflect.construct && msg.indexOf('class constructor') !== -1) {
          constructCustomElementWithStack(el, def);
          return;
        }
        throw err;
      }
    }
  }

  function upgradeCustomElement(el, def) {
    if (!el || upgradedCustomElements.get(el) === def) return el;
    // HTML upgrades only an undefined or uncustomized element; a failed one
    // stays failed rather than rerunning its constructor at the next define.
    var state = String(__ceState(el.__ref));
    if (state === 'failed' || state === 'custom') return el;
    setElementPrototype(el, def.ctor.prototype);
    upgradedCustomElements.set(el, def);
    enqueueInitialAttributeReactions(el, def);
    if (el.isConnected) ceEnqueueCallback(el, 'connectedCallback', []);
    __ceSetState(el.__ref, 'failed');
    try {
      constructCustomElement(el, def);
    } catch (err) {
      upgradedCustomElements.delete(el);
      ceElementReactions.delete(el);
      throw err;
    }
    __ceSetState(el.__ref, 'custom');
    return el;
  }

  function customElementConstructibleWithHtmlInterface(htmlName, htmlDef, def) {
    if (!def) return false;
    if (htmlName === 'HTMLElement') return !def.customizedBuiltIn;
    if (!def.customizedBuiltIn) return false;
    var tags = (htmlDef && htmlDef.tags) || [];
    for (var i = 0; i < tags.length; i++) {
      if (tags[i] === def.localName) return true;
    }
    return false;
  }

  function createElementForHtmlConstructor(Ctor, htmlName, newTarget) {
    var def = customElementDefinitionsByCtor.get(newTarget);
    var htmlDef = htmlInterfaceDefinitions[htmlName];
    if (!customElementConstructibleWithHtmlInterface(htmlName, htmlDef, def)) {
      throw new TypeError('Invalid custom element constructor');
    }
    var proto = newTarget.prototype;
    if ((!proto || typeof proto !== 'object') && typeof proto !== 'function') {
      proto = Ctor.prototype;
    }
    var el = wrapNode(__createElement(def.localName));
    ownerDocuments.set(el, document);
    if (def.customizedBuiltIn) setContentAttribute(el, 'is', def.name);
    setElementPrototype(el, proto);
    upgradedCustomElements.set(el, def);
    __ceSetState(el.__ref, 'custom');
    return el;
  }

  function upgradeCustomElementTree(root) {
    if (!root) return;
    if (root.nodeType === 1) {
      var def = customElementDefinitionForElement(root);
      if (def) upgradeCustomElement(root, def);
    }
    var kids = root.childNodes;
    for (var i = 0; i < kids.length; i++) {
      upgradeCustomElementTree(kids[i]);
    }
  }



  function customElementIsOption(options) {
    if (options === undefined || options === null) return null;
    if (typeof options === 'string') return String(options);
    if (typeof options === 'object' && options.is !== undefined) return String(options.is);
    return null;
  }

  // Document : Node, with the construction/lookup methods.
  // `new Document()` mints an XML document (DOM: the constructor's document is
  // "XML", which is what makes `createCDATASection` legal on it).
  function Document() {
    if (!(this instanceof Document)) {
      throw new TypeError("Constructor Document requires 'new'");
    }
    var doc = wrapNode(__createDocument());
    setDocumentMetadata(doc, false, 'application/xml');
    return doc;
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
      requireDocumentMetadata(this);
      return '';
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
  Document.prototype.hasFocus = function() { return this === document; };
  Object.defineProperty(Document.prototype, 'defaultView', {
    get: function() {
      var platform = documentPlatformFor(this);
      return platform ? platform.view : null;
    },
    configurable: true
  });
  var documentCollectionFactories = Object.create(null);
  function registerDocumentCollections(doc) {
    // Even a borrowed getter creates each collection in its document's realm.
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
  defineDocumentCollection('styleSheets', function(doc) {
    return doc === document ? documentStyleSheets : new StyleSheetList();
  });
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
    return liveElementsByTagNameNS(doc, XHTML_NS, '*', function(nodeRef) {
      var name = __localName(nodeRef);
      return (name === 'a' || name === 'area') && __getAttributeNS(nodeRef, '', 'href') !== null;
    });
  });
  // Only the browsing-context document uses the session's script-visible cookies.
  // A detached document reads an empty string and ignores writes.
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
  Document.prototype.createElement = function(tag, options) {
    tag = String(tag); validateElementName(tag);
    // Only an HTML document folds the name, and only over ASCII: an XML document
    // keeps the case it was given.
    var metadata = privateGet(documentMetadata, this);
    var isHtml = !!(metadata && metadata.isHtml);
    if (isHtml) tag = asciiLower(tag);
    var htmlNamespace = isHtml || !!(metadata && metadata.contentType === 'application/xhtml+xml');
    var el = wrapNode(__createElement(tag, String(htmlNamespace)));
    ownerDocuments.set(el, this);
    var isValue = customElementIsOption(options);
    if (isValue !== null) {
      setContentAttribute(el, 'is', isValue);
    }
    var def = customElementDefinitionForElement(el);
    if (def) upgradeCustomElement(el, def);
    return el;
  };
  Document.prototype.createElementNS = function(ns, qname) {
    ns = (ns === null || ns === undefined) ? null : String(ns);
    qname = String(qname);
    validateNS(ns, qname);
    var el = wrapNode(__createElementNS(ns === null ? '' : ns, qname));
    ownerDocuments.set(el, this);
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
  // XML only: the DOM throws NotSupportedError for an HTML document, and
  // InvalidCharacterError when the data would close the section.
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
  // Range and Selection entry points. `createRange` mints a live range already
  // collapsed at (document, 0); `getSelection` hands back the one Selection.
  Document.prototype.createRange = function() {
    var range = new Range();
    setBothBP(range, this, 0, this, 0);
    return range;
  };
  Document.prototype.getSelection = function() { return getSelection(); };
  // `importNode` is a clone whose node document is *this* one, so an element that
  // came from an XML document uppercases its `tagName` the moment it lands here.
  Document.prototype.importNode = function(node, deep) {
    if (!node || node.nodeType === undefined) {
      throw new TypeError('importNode requires a node');
    }
    if (node.nodeType === 9) {
      throw new DOMException("Cannot import a document node.", "NotSupportedError");
    }
    return cloneNodeInto(node, this, !!deep);
  };
  Document.prototype.adoptNode = function(node) {
    ensureLocalNode(this);
    ensureLocalNode(node);
    if (!node) return node;
    if (node.nodeType === 9) {
      throw new DOMException("Cannot adopt a document node.", "NotSupportedError");
    }
    var move = prepareNodeMove(this, node);
    move.newDoc = this;
    // `prepareNodeMove` only snapshots for a move it already sees as crossing
    // documents; overriding the destination here can make it one.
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
  // Legacy event construction (DOM §dom-document-createevent). Every accepted
  // interface alias ("Event"/"Events"/"HTMLEvents"/"UIEvent"/"MouseEvent"/…)
  // yields a base Event with the **initialized flag unset** — dispatchEvent
  // throws InvalidStateError until initEvent() runs. An unrecognized interface
  // is a NotSupportedError. (We don't model per-interface event subclasses yet;
  // the base Event satisfies the harness's createEvent+initEvent pattern.)
  Document.prototype.createEvent = function(iface) {
    var name = String(iface).toLowerCase();
    var known = {
      'event': 1, 'events': 1, 'htmlevents': 1, 'svgevents': 1,
      'uievent': 1, 'uievents': 1, 'mouseevent': 1, 'mouseevents': 1,
      'keyboardevent': 1, 'customevent': 1, 'messageevent': 1, 'focusevent': 1,
      'compositionevent': 1, 'textevent': 1, 'dragevent': 1, 'hashchangeevent': 1,
      'storageevent': 1, 'beforeunloadevent': 1, 'devicemotionevent': 1,
      'deviceorientationevent': 1,
    };
    if (!known[name]) {
      throw new DOMException("createEvent: unsupported interface '" + iface + "'.", "NotSupportedError");
    }
    var e = new Event('');
    e.__initialized = false; // must call initEvent() before dispatch
    return e;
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
  // Document takes the ParentNode mixin here, once its prototype exists.
  installMixin(Document.prototype, parentNodeMixin);
  // ...and ParentNode's element views, which `document.children[0]` reads.
  for (var docPnI = 0; docPnI < 4; docPnI++) {
    var docPnName = ['children', 'firstElementChild', 'lastElementChild', 'childElementCount'][docPnI];
    var docPnDesc = Object.getOwnPropertyDescriptor(Element.prototype, docPnName);
    if (docPnDesc && !Object.getOwnPropertyDescriptor(Document.prototype, docPnName))
      Object.defineProperty(Document.prototype, docPnName, docPnDesc);
  }
  // DocumentFragment is a query scope too (ParentNode mixin).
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
  // DOMImplementation: hasFeature (always true, per spec), plus createDocument /
  // createHTMLDocument / createDocumentType building fresh detached documents.
  Object.defineProperty(Document.prototype, 'implementation', {
    configurable: true,
    get: function() {
      var self = this;
      return {
        hasFeature: function() { return true; },
        createDocumentType: function(name, pub, sys) {
          name = String(name);
          validateQName(name);
          var d = wrapNode(__createDoctype(name, pub === undefined ? '' : String(pub),
                                           sys === undefined ? '' : String(sys)));
          ownerDocuments.set(d, self);
          return d;
        },
        createHTMLDocument: function(title) {
          var doc = wrapNode(__createDocument());
          setDocumentMetadata(doc, true, 'text/html');
          var html = doc.createElement('html'); doc.appendChild(html);
          var head = doc.createElement('head'); html.appendChild(head);
          if (title !== undefined) { var t = doc.createElement('title'); t.textContent = String(title); head.appendChild(t); }
          html.appendChild(doc.createElement('body'));
          return doc;
        },
        createDocument: function(ns, qname, doctype) {
          ns = nsArg(ns);
          var doc = wrapNode(__createDocument());
          var type = ns === XHTML_NS ? 'application/xhtml+xml' : ns === SVG_NS ? 'image/svg+xml' : 'application/xml';
          setDocumentMetadata(doc, false, type);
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
  // The live parser drives the active document. Detached documents start complete.
  Object.defineProperty(Document.prototype, 'readyState', {
    configurable: true, get: function() {
      var platform = documentPlatformFor(this);
      return platform ? platform.readReadyState() : 'complete';
    }
  });

  globalThis.Node = Node;
  globalThis.Element = Element;
  globalThis.Document = Document;
  // `htmlConstructor` is the IDL's [HTMLConstructor]. Without it (e.g.
  // HTMLUnknownElement) the interface object is never constructible.
  function makeHtmlInterfaceConstructor(name, htmlConstructor) {
    var Ctor = function() {
      if (htmlElementConstructionStack.length) {
        return htmlElementConstructionStack.pop();
      }
      var newTarget = new.target || Ctor;
      if (newTarget === Ctor || !htmlConstructor) throw new TypeError('Illegal constructor');
      return createElementForHtmlConstructor(Ctor, name, newTarget);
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
      setTimeout(function() { control.dispatchEvent(new Event('select', { bubbles: true })); }, 0);
    }
  }
  // All native validation entry points and branding operations are captured
  // before authors run. Public RegExp and validity objects are never authority.
  var nativeValidityGet = globalThis.__formControlValidityGet;
  var nativeQueueValidationReport = globalThis.__queueValidationReport;
  var nativeControlGet = globalThis.__formControlGet;
  var nativeSetCustomValidity = globalThis.__setCustomValidity;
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
    // UA construction bypasses page constructors and inherited property setters.
    var event = domObjectCreate(userAgentEventPrototype);
    var fields = { __proto__: null, type: 'invalid', bubbles: false,
      cancelable: true, composed: false, defaultPrevented: false, __canceled: false,
      eventPhase: 0, target: null, currentTarget: null, srcElement: null,
      __initialized: true, __dispatch: false, __stop: false, __stopImmediate: false,
      __inPassive: false, __eid: 0 };
    for (var key in fields) {
      gcDefineProperty(event, key, { configurable: true, enumerable: true, writable: true, value: fields[key] });
    }
    eventCore.initializeEventState(event, true);
    return applyDOMBrand(dispatchNodeEvent, control, [event]);
  }
  function nativeControlList(control, kind) {
    var ref = applyDOMBrand(gcWeakMapGet, formRefs, [control]), count = +nativeControlListCount(ref, kind), result = [];
    for (var i = 0; i < count; i++) {
      var item = wrapNode(nativeControlListItem(ref, kind, formToString(i)));
      if (item) result.push(item);
    }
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
        // Snapshot all invalid candidates before listeners can mutate the form.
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
          if (!formsDOM.fire(this, 'reset', true, true, false)) return;
          var controls = nativeControlList(this, 'form');
          for (var i = 0; i < controls.length; i++) resetControl(privateElementRef(controls[i]));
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
      // `experimental-webgl` is the legacy alias retained by most browsers for
      // the WebGL 1.0 context; the conformance tests use both spellings.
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
      // WebGL helpers use the standard back-reference for drawing-buffer
      // dimensions and context classification. Keep it on the context rather
      // than making the runtime API know about DOM wrapper identity.
      if (webglCanvasBridge.bind) webglCanvasBridge.bind(context, this);
      // Tell the host this canvas now owns a drawing context. The context's
      // registry index is meaningful only in this host, so the adoption
      // boundary must be able to refuse this element specifically rather than
      // refusing every canvas by name.
      __noteCanvasContext(this.__ref);
      if (this.__webglContext._externalTextureKey) {
        setContentAttribute(this, 'data-genet-external-texture-key', this.__webglContext._externalTextureKey);
      }
      return this.__webglContext;
    };
  }


  function exposedOnWindow(def) {
    var e = def.exposed || [];
    // An interface with no [Exposed] in the source IDL is treated as exposed;
    // the generator only emits Window-side definitions.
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

  // [LegacyFactoryFunction]: `new Image(w, h)` and kin build the element the
  // interface's tag names select, then apply the documented argument mapping.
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
      var Ctor = makeHtmlInterfaceConstructor(def.name, def.htmlConstructor !== false);
      Ctor.prototype = Object.create(parent.prototype);
      Object.defineProperty(Ctor.prototype, 'constructor', {
        configurable: true,
        writable: true,
        value: Ctor
      });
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

  // DOM / CSSOM interfaces the generator read from dom.idl and cssom.idl. Only
  // the shape is installed, and only where the bootstrap has not already
  // defined the name: an interface object with the right prototype chain and
  // class string, no members. Never replaces a working implementation.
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
  // (Text / Comment / CharacterData exposed above, with their prototype chain.)


  // ── MutationObserver ───────────────────────────────────────────────────────
  //
  // The second consumer of the arena's mutation point. The registry, the option
  // validation, the interested-observer walk and the "notify mutation
  // observers" microtask live here; the arena records only what JS cannot
  // re-derive after the fact — the siblings either side of a removal, an
  // attribute's or a character-data node's old value, and the target's ancestor
  // chain at mutation time — and `__moTake` drains that record. Livery's
  // `DomMutation` stream is never touched by any of this.
  var moLocalRegistrations = new WeakSet();
  var moRegisteredIds = Object.create(null);   // raw node id -> registration count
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

  // Drop this node's registrations matching `pred`, keeping the id census and
  // the active switch in step.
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

  // A raw arena id to its canonical wrapper, in whichever same-origin arena
  // actually holds the node. The bare `__reflectNode` resolves only in the
  // calling realm's own store.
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

  // DOM "queue a mutation record", walking the target's inclusive ancestors as
  // they stood when the mutation happened.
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

  // A removed subtree keeps its ancestors' subtree observers until the next
  // delivery ("transient registered observer").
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

  // Drain the arena's record and attribute it to the observers registered now.
  // Called at the head of each microtask checkpoint and at every entry point
  // that can change the registry (`observe`, `takeRecords`, `disconnect`), so
  // "now" is always the registry as it stood when the mutation happened.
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

  // HTML "notify mutation observers": one compound microtask, observers in the
  // order their first record was queued.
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
    // A callback that mutated the DOM queues its own delivery, still inside
    // this checkpoint's microtask drain.
    moFlush();
  }

  // Drop this observer's transient registrations — all of them, or only those
  // sourced from one registration when `source` is given.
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
    // Spec defaulting: an attribute/character-data qualifier implies its flag
    // unless the caller stated the flag itself.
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
    // Mutations from before this registration are not ours.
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

  // Every DOM mutation the bootstrap performs goes through one of these, so
  // this is where the arena's record is attributed: at mutation time, which is
  // when the spec queues a mutation record and schedules the notify microtask.
  // Neither backend allows interposing on the natives themselves (Nova's
  // globals are non-writable), so the funnel is these twelve call sites.
  var moGroupDepth = 0;
  // Every DOM mutation funnels through here, so it is also where `slotchange`
  // is delivered: the arena has already decided which slots moved, and this
  // drains that list. Guarded on there being any shadow root at all, so a
  // document with none pays one native call that returns the empty string
  // — and only outside a coalescing group, so `replaceChild` fires once.
  function moAfterMutation(target) {
    if (hostFocusedRef) currentFocus();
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
  // The same call sites carry the DOM's live-range steps: `rangeWillRemove`
  // before the tree moves (it needs the child index and the pre-mutation
  // boundaries), `rangeDidInsert` after (the index the node lands at is the
  // reference child's old index).
  function moAppendChild(p, c) {
    rangeWillRemove(wrapNode(c)); discardFrameSubtree(wrapNode(c), true); __appendChild(p, c);
    rangeDidInsert(wrapNode(c)); moAfterMutation(p); syncFrameSubtree(wrapNode(c));
  }
  function moInsertBefore(p, n, r) {
    rangeWillRemove(wrapNode(n)); discardFrameSubtree(wrapNode(n), true); __insertBefore(p, n, r);
    rangeDidInsert(wrapNode(n)); moAfterMutation(p); syncFrameSubtree(wrapNode(n));
  }
  // `moveBefore` is the one mutation that does not destroy a nested browsing
  // context, which is the whole point of the method -- so no discard here.
  function moMoveBefore(p, n, r) {
    rangeWillRemove(wrapNode(n)); __moveBefore(p, n, r);
    rangeDidInsert(wrapNode(n)); moAfterMutation(p);
  }
  // Parsed response nodes have no owner record from Document.createElement.
  // Keep their response document when a parsed subtree leaves the document.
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
    var namespace = content ? __setContentAttribute(e, n, v) : __setAttribute(e, n, v);
    if (namespace === null) handlerAttributeMutated(n);
    moAfterMutation(e);
    return namespace;
  }
  function moRemoveAttribute(e, n) {
    __removeAttribute(e, n);
    handlerAttributeMutated(n);
    moAfterMutation(e);
  }
  function moSetAttributeNS(e, ns, q, v) {
    __setAttributeNS(e, ns, q, v);
    if (!ns) handlerAttributeMutated(q);
    moAfterMutation(e);
  }
  function moRemoveAttributeNS(e, ns, l) {
    __removeAttributeNS(e, ns, l);
    if (!ns) handlerAttributeMutated(l);
    moAfterMutation(e);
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
    var doc = ownerDocumentOf(context);
    var mode = isHtmlDocument(doc) ? (documentPlatformFor(doc) ? 'html-scripting' : 'html') : 'xml';
    var fragment = wrapNode(__parseOuterHtmlFragment(context.__ref, doc.__ref, h, mode));
    if (!fragment) throw new DOMException('The markup is not well-formed XML.', 'SyntaxError');
    setOwnerDocumentSnapshot(snapshotMovedNodes(fragment), ownerDocumentOf(node));
    if (responseDocumentState.hasParsed) rememberResponseOwner(node);
    rangeWillReplaceAll(node); discardFrameSubtree(node, false);
    __setInnerHtml(n, fragment.__ref); moAfterMutation(n);
    syncFrameSubtree(wrapNode(n)); refreshFramesAfterRemoval();
  }

  // HTML's iframe removing steps: a nested browsing context is destroyed when
  // its element leaves a connected tree, and a *fresh* one is created when the
  // element is inserted again -- including when the two happen back to back, as
  // in `appendChild` of a frame that is already in a document. `includeSelf` is
  // false for the replace-all mutations, where the node keeps its own context
  // and only its descendants' contexts go.
  var framesWereDiscarded = false;
  function discardFrameSubtree(node, includeSelf) {
    framesWereDiscarded = false;
    if (!node || typeof __discardFrame !== 'function' || !node.isConnected) return;
    var type = node.nodeType;
    if (type !== 1 && type !== 9 && type !== 11) return;
    // Cheap guard first: a document with no nested contexts at all must not pay
    // a subtree query, nor a named-property refresh, on every removal.
    if (typeof __liveFrameCount !== 'function' || __liveFrameCount() === 0) return;
    if (includeSelf && node.localName === 'iframe') {
      __discardFrame(node.__ref); framesWereDiscarded = true; return;
    }
    var frames;
    try { frames = node.querySelectorAll('iframe'); } catch (_) { return; }
    for (var i = 0; i < frames.length; i++) __discardFrame(frames[i].__ref);
    framesWereDiscarded = frames.length > 0;
  }
  // A destroyed context must stop answering at its old `window[i]` index and
  // stop being counted by `window.length`; the named-property refresh is what
  // takes those accessors back out. Only a removal that actually destroyed one
  // pays for it.
  function refreshFramesAfterRemoval() {
    if (framesWereDiscarded) { framesWereDiscarded = false; __refreshNamedProperties(); }
  }

  // HTML's iframe `src` attribute-change steps: a connected `<iframe>` that
  // already holds a nested browsing context *navigates* it rather than getting
  // a fresh one, which is what keeps `contentWindow` the same object across a
  // `src` assignment. A frame that has no context yet is handled by insertion.
  function frameSourceChanged(el, name, oldValue, newValue) {
    if (name !== 'src' || oldValue === newValue) return;
    if (el.localName !== 'iframe' || !el.isConnected) return;
    if (__getAttributeNS(el.__ref, '', 'srcdoc') !== null) return;
    if (typeof __navigateFrame !== 'function') return;
    __navigateFrame(el.__ref, newValue === null || newValue === '' ? 'about:blank' : String(newValue));
  }

  function syncFrameSubtree(node) {
    if (!node || typeof __frameWindow !== 'function' || !node.isConnected) return;
    if (node.localName === 'iframe') { __frameWindow(node.__ref); __refreshNamedProperties(); return; }
    var children = node.childNodes;
    for (var i = 0; i < children.length; i++) syncFrameSubtree(children[i]);
  }
  globalThis.__frameElementById = function(raw) { return wrapNode(__reflectNode(String(raw))); };

  // The runtime calls this at the head of every microtask checkpoint while any
  // observer is registered, which is what turns the arena's pending record into
  // queued records and schedules the notify microtask the checkpoint then runs.
  globalThis.__moPump = function() { moFlush(); };

  // ── Range, StaticRange and Selection ───────────────────────────────────────
  //
  // DOM §5 boundary points over the scripted arena, plus the Selection API's
  // single live range. Every live range registers here, and the bootstrap's own
  // mutation funnel (the `mo*` wrappers above) runs the spec's removing,
  // inserting, replace-data and split steps against the registry. The arena's
  // observer record is deliberately not the driver: those steps need the child
  // index and the boundary offsets as they stood *before* the mutation, which
  // only the call site still holds.
  //
  // A registration is a WeakRef where the backend has one, so a test that mints
  // thousands of ranges does not make every later mutation linear in all of
  // them for the realm's life; `eachLiveRange` compacts as it walks.
  // Boundaries are indexed by the node they sit in, not held in one flat list:
  // an editing test mints thousands of ranges, and a per-mutation walk over all
  // of them is quadratic (the first measurement of this lane hung eight
  // `editing/run/*` files that had merely failed before). Each boundary owns one
  // index entry `[ref, which, resolved]` — `which` 0 for the start, 1 for the
  // end — and the range keeps a handle to its own entries, so retiring one is
  // O(1). A removal still walks the removed subtree, but that cost is the
  // tree's, not the range population's.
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

  // The live boundaries in `node`, with dead entries swept out. Resolve into
  // temporary copies only: storing the Range back in the persistent index
  // would turn its weak registration into a permanent strong root.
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
      // Preserve the original entry identity for __se/__ee retirement.
      kept.push(entry);
      live.push([entry[0], entry[1], range]);
    }
    if (!live.length) { delete rangeIndex[key]; return null; }
    rangeIndex[key] = kept;
    return live;
  }

  // DOM "length of a node".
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

  // DOM "position of boundary point A relative to boundary point B":
  // -1 before, 0 equal, 1 after. Callers compare roots first; a disconnected
  // pair reports 0 rather than recursing.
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

  // ---- live range updating, run from the bootstrap's mutation funnel --------

  // Move every boundary inside `root`'s subtree onto (parent, index).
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

  // DOM "removing steps", run before `node` leaves its parent.
  function rangeWillRemove(node) {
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

  // DOM "insertion steps", run after `node` has taken its place. The index the
  // node now occupies is the reference child's index before the insertion,
  // which is what the spec compares offsets against.
  function rangeDidInsert(node) {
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

  // DOM "replace all", which removes every child in tree order. Sequentially
  // that leaves any boundary inside the parent at offset 0, and any boundary
  // inside a removed subtree at (parent, 0).
  function rangeWillReplaceAll(parent) {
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

  // CharacterData "replace data" (DOM §4.10) with its live-range steps. Every
  // character-data mutator funnels here so the range steps see a real
  // (offset, count, data) rather than a whole new string.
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
    if (domAgentDispatch) domAgentDispatch('rangeData', node, offset, count, data.length);
    else rangeDataLocal(node, offset, count, data.length);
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

  // DOM "split a Text node" range steps, run after the new node is in place and
  // before the original's data is truncated.
  function rangeDidSplit(node, newNode, offset) {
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

  // ---- AbstractRange / StaticRange ------------------------------------------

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
    // Web IDL reads and converts the required dictionary members in name order.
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

  // ---- Range ----------------------------------------------------------------

  function Range() {
    if (!(this instanceof Range)) {
      throw new TypeError("Constructor Range requires 'new'");
    }
    this.__sc = null; this.__so = 0; this.__ec = null; this.__eo = 0;
    this.__se = null; this.__ee = null;
    liveRangeCount++;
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

  // DOM "set the start" / "set the end": the other boundary collapses onto the
  // new one when they end up in different trees or out of order.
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

  // A node is *contained* in a range when both its boundaries lie strictly
  // inside it; *partially contained* when it is an inclusive ancestor of
  // exactly one of the range's two nodes.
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

  // Appending a fragment now moves its children (the DOM's insertion steps), so
  // the Range algorithms that "append a fragment" are one `appendChild`.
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

  // DOM "extract" (extractContents) and "clone the contents" share their shape;
  // `extract` additionally removes what it took.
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

  // Every Text node the range covers, in tree order.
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

  // The fragment parser, borrowed from the element the range starts in: the
  // context element's `innerHTML` runs the same parser, and the children move
  // into a fragment afterwards.
  Range.prototype.createContextualFragment = function(html) {
    var context = this.__sc;
    if (context.nodeType !== 1) context = context.parentNode || document.body || document.documentElement;
    var host = (context && context.nodeType === 1)
      ? context.cloneNode(false)
      : document.createElement('body');
    host.innerHTML = String(html);
    var fragment = document.createDocumentFragment();
    while (host.firstChild) fragment.appendChild(host.firstChild);
    return fragment;
  };

  // ---- geometry --------------------------------------------------------------
  //
  // `__rangeRects` asks the host's selection seam for viewport rectangles over
  // the laid-out document. No layout bound (or a range that resolves to no
  // shaped text) yields an empty list, which is what the spec asks of a range
  // in a document with no box tree.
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

  // ---- element geometry (CSSOM View) -----------------------------------------
  //
  // The host's geometry seam answers; this is only marshalling and the
  // attribute shapes the spec asks for. No layout bound means no box: empty
  // rect lists and zero metrics, which is also what a `display: none` element
  // reads in a real engine.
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

  // ---- Selection -------------------------------------------------------------
  //
  // One source of truth: the Selection's single live `Range` is it. The visual
  // selection Livery paints is a *projection* pushed through `__selectionVisual`
  // whenever that range changes, never a second authority; a host-side pointer
  // gesture reaches script through the same seam in the other direction.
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

  // Called by every boundary mutator. A range that is not the selection's own
  // is not a selection change; the check is one identity comparison.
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
        document.dispatchEvent(new Event('selectionchange', { bubbles: false, cancelable: false }));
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
  // `modify` needs shaped-text granularity the script tier does not own; it is
  // a no-op rather than a throw so a caller's feature test still succeeds.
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

  // The host's pointer gesture, arriving as the same boundary points the script
  // side would have set. This is the projection running the other way, and it
  // is the only writer of the selection that is not script.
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

  // Snapshot indices are ordinary data properties. Only mutations need the
  // indexed platform-object rules; reads and property lookup go straight through.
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

  // Collection proxies re-read their backing query on each access.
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
  function makeIndexedNamedCollection(prototype, getItems, itemValue, findNamedItem, visitNames, htmlAllTarget) {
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
        if (isArrayIndex(key) && +key < getItems().length) return false;
        return Reflect.set(target, key, value, receiver);
      },
      defineProperty: function(target, key, descriptor) {
        if (isArrayIndex(key)) return false;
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
    var collection = makeIndexedNamedCollection(HTMLCollection.prototype, getItems,
      function(element) { return element; }, namedMatch,
      function(element, appendName) {
        appendName(collectionId(element));
        appendName(collectionName(element));
      });
    privateSet(htmlCollectionItems, collection, getItems);
    return collection;
  }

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
    // The arrow target supplies [[Call]] without [[Construct]].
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
        if (nativeControlGet(ref, 'labelable') !== 'true') return null;
        return liveNodeList(this, labelLists, function(index) {
          if (index === undefined) return +nativeControlListCount(ref, 'labels');
          return wrapNode(nativeControlListItem(ref, 'labels', formToString(index)));
        });
      }
    });
  });
  function liveChildNodeList(node) { return liveNodeList(node, childNodeLists, node); }
  function liveNodeList(owner, lists, node) {
    var list = privateGet(lists, owner);
    if (list) return list;
    function supported(key) { return isArrayIndex(key) && +key < liveNodeListLength(node); }
    list = new nodeListProxy(domObjectCreate(NodeList.prototype), {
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
  // Raw (real Array) child nodes — internal, for collection backing and filtering.
  function rawChildNodes(node) {
    var n = +__childNodesCount(node.__ref);
    var out = [];
    for (var i = 0; i < n; i++) { out.push(wrapNode(__childNodesItem(node.__ref, String(i)))); }
    return out;
  }

  // DOMTokenList: a real iterable, branded object over a whitespace-separated
  // attribute (class, rel). Prototype carries the methods; a Proxy adds indexed
  // access + ownKeys (the exotic index machinery, same Proxy route as collections).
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
  // Every token is validated before anything is written, so a bad token in a
  // multi-token call leaves the attribute — and the mutation record — untouched.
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

  // dataset: a DOMStringMap named-property exotic. IDL key `fooBar` maps to the
  // content attribute `data-foo-bar` and back. A Proxy intercepts get/set/has/
  // delete/ownKeys over the element's data-* attributes.
  function datasetToContent(k) {
    // camelCase -> data-kebab; an uppercase becomes -lowercase.
    return 'data-' + k.replace(/[A-Z]/g, function(c) { return '-' + c.toLowerCase(); });
  }
  function datasetToIdl(name) {
    // data-foo-bar -> fooBar; -x becomes X.
    return name.slice(5).replace(/-([a-z])/g, function(_, c) { return c.toUpperCase(); });
  }
  function makeDataset(el) {
    return new Proxy({ __el: el }, {
      get: function(t, k) {
        if (typeof k !== 'string') return t[k];
        var v = t.__el.getAttribute(datasetToContent(k));
        return v === null ? undefined : v;
      },
      set: function(t, k, v) {
        if (typeof k === 'string') setContentAttribute(t.__el, datasetToContent(k), String(v));
        return true;
      },
      has: function(t, k) {
        if (typeof k !== 'string') return k in t;
        return t.__el.getAttribute(datasetToContent(k)) !== null;
      },
      deleteProperty: function(t, k) {
        if (typeof k === 'string') t.__el.removeAttribute(datasetToContent(k));
        return true;
      },
      ownKeys: function(t) {
        var names = __attributeNames(t.__el.__ref);
        var out = [];
        if (names) {
          var parts = names.split(' ');
          for (var i = 0; i < parts.length; i++) { if (parts[i].indexOf('data-') === 0) out.push(datasetToIdl(parts[i])); }
        }
        return out;
      },
      getOwnPropertyDescriptor: function(t, k) {
        if (typeof k === 'string') {
          var v = t.__el.getAttribute(datasetToContent(k));
          if (v !== null) return { value: v, writable: true, enumerable: true, configurable: true };
        }
        return undefined;
      }
    });
  }

  // Reflected IDL attribute accessors on Element.prototype (Lever 1). Driven by a
  // table of [idlName, attr, kind]; kinds: s=DOMString, tc=textContent, b=boolean, e=enumerated
  // (approximate: lowercased pass-through, '' default — keyword canonicalization
  // deferred), l=long, t=tokenlist (a DOMTokenList over the attribute), u=url
  // (resolved against the document base URL via `__resolve_url`). All over the
  // existing get/set/has/toggle/removeAttribute.
  function installReflectedAttributes(proto, attrs) {
    function parseHtmlLong(s) {
      if (s === null || s === undefined) return null;
      var m = /^[ \t\n\f\r]*([+-]?[0-9]+)/.exec(String(s));
      if (!m) return null;
      var value = parseInt(m[1], 10);
      // An HTML integer has a single zero, even if its source has a minus sign.
      return value === 0 ? 0 : value;
    }
    function parseHtmlUnsignedLong(s) {
      if (s === null || s === undefined) return null;
      var m = /^[ \t\n\f\r]*([0-9]+)/.exec(String(s));
      return m ? parseInt(m[1], 10) : null;
    }
    function parseHtmlDouble(s) {
      if (s === null || s === undefined) return null;
      // HTML permits a numeric prefix, including a trailing decimal point and
      // an incomplete exponent (which is ignored), and only ASCII whitespace.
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
      // Reflected HTML content-attribute names are lowercase (tabIndex ->
      // tabindex); this also keeps get/set consistent with HTML setAttribute,
      // which lowercases. Explicit names passed in are already lowercase.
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
        // Enumerated: canonicalize the stored token (ASCII case-insensitive) against
        // the allowed keyword set; unknown/absent returns the missing-value default
        // (`miss`, default ""). This is the limited-enum-with-"" case, which covers
        // most reflected enums. An explicit invalid default selects the HTML
        // enum path with ASCII matching and DOMString conversion.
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
          // Web IDL double conversion rejects BigInt, Symbol, and non-finite values.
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
          // Unary plus performs Web IDL ToNumber, including rejecting BigInt.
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
          // Web IDL unsigned long conversion precedes HTML's setter fallback.
          var n = v >>> 0;
          if (kind === 'ul-positive' && n === 0) throw new DOMException('Value must be positive', 'IndexSizeError');
          setContentAttribute(this, attr, String(n > 2147483647 || (kind === 'ul-positive-fallback' && n === 0) ? unsignedMissing : n));
        };
      } else if (kind === 't') {
        // tokenlist: a DOMTokenList over the content attribute (e.g. relList -> rel).
        // Every one of these is [SameObject, PutForwards=value] in IDL, so
        // assigning to the IDL attribute writes the content attribute.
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
        // url: reflect the content attribute resolved against the document base URL
        // (absent -> ""); the raw string is stored on set. `__resolve_url` returns the
        // input unchanged when it is already absolute or no base URL is set.
        desc.get = function() {
          // Base href resolves against the current node document's fallback.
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
      // A readonly IDL attribute keeps only its getter, except the
      // PutForwards token lists above, whose setter is the forwarded write.
      if (readonly && kind !== 't') delete desc.set;
      if (desc.get || desc.set) Object.defineProperty(proto, idl, desc);
    }
    for (var i = 0; i < attrs.length; i++) {
      var a = attrs[i];
      def(a.idl, a.kind, a.attr, a.keywords || [], a.missing, a.invalid, a.range, !!a.readonly);
    }
  }

  // NodeFilter + createTreeWalker / createNodeIterator (Lever 3), pure JS over the
  // wrapNode tree (firstChild/nextSibling/parentNode). Implements the DOM filter
  // semantics (whatToShow bitmask + ACCEPT/REJECT/SKIP) and the spec traversal.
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

    // NodeIterator over document order within root's subtree.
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

  // The document is a Document instance over the root reflector, registered in the
  // wrapper cache so wrapNode(rootRef) returns this same object.
  var docRef = __documentRoot();
  var document = Object.create(Document.prototype);
  applyDOMBrand(addDOMNode, domNodes, [document]);
  document.__ref = docRef;
  document.nodeType = 9;
  setDocumentMetadata(document, true, 'text/html');
  wrappers.set(docRef, document);
  applyDOMBrand(gcWeakMapSet, documentWindows, [document, eventCore.windowKey()]);
  registerBaseReader(document);
  registerDocumentCollections(document);
  installDocumentLocation(document);
  // On a Window, `document` is `[LegacyUnforgeable]`: a getter with no setter,
  // non-configurable and non-deletable. A worker global keeps it a plain property,
  // which is what lets the worker scope delete it — testharness.js selects its
  // environment on `'document' in global_scope`, a presence test.
  if (globalThis.window === globalThis) {
    // Deliberately *not* cleared when the browsing context is destroyed:
    // `html/browsers/the-window-object/document-attribute.window.js` asserts a
    // removed frame's window keeps answering with the same document, then
    // asserts it again a hundred milliseconds later. A Window's `document` is
    // its document; it is the WindowProxy's [[Window]] that a discard replaces.
    // [LegacyUnforgeable], so defined on the Window rather than through the
    // browsing context's WindowProxy. See the note in SELF_WINDOW_BOOTSTRAP.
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

  // A snapshot-cloned runtime keeps this JS heap but swaps the Rust host, so
  // the retained `document` still points at the donor document's root -- any
  // DOM access through it would hand a foreign NodeId to the fresh host. The
  // host calls this after a swap; reflectors are canonical per host, so on an
  // unswapped runtime the root compares identical and this is a no-op.
  globalThis.__rebindDocument = function() {
    // Snapshot cloning replaces Rust host state but clones these lexical
    // functions into the new heap. Re-register that heap's private dispatcher,
    // never a donor E::Value or a publicly exposed hook object.
    if (domRegisterHooks && domRealmHooks) {
      domRegisterHooks(domRealmHooks);
      if (domAgentDispatch) domAgentDispatch('moActive', moRegistrationCount > 0);
    }
    var freshRef = __documentRoot();
    if (freshRef === docRef || freshRef === undefined || freshRef === null) {
      return;
    }
    wrappers.delete(docRef);
    docRef = freshRef;
    document.__ref = docRef;
    wrappers.set(docRef, document);
    registerBaseReader(document);
  };

  // Refresh the parse-time named-element properties after the host clones a
  // source document into this live tree. The getter keeps later replacement
  // of an element with the same id observable without pinning its wrapper.
  // HTML's complete WindowNamedProperties rules are broader; this retained
  // lane intentionally covers non-colliding element ids.
  // Each entry is `{ name, get }`: the accessor this function installed. A
  // refresh may only remove a name that is *still* that accessor. The setter
  // below lets script replace a named property with a data property (which is
  // how HTML's prototype-chain shadowing reads from here); deleting it blindly
  // on the next refresh would take the script's value back out again — and
  // since `setHTMLUnsafe` and every `innerHTML` write trigger a refresh, an
  // `id="test"` element in the document would delete testharness's own `test()`
  // mid-file and the next `test(...)` call would throw "not a callable
  // function".
  var installedNamedProperties = [];
  // How many `window[i]` child-context accessors the last refresh installed.
  // Indexed access is refreshed alongside the named properties because both
  // are reads of the document tree and both must be taken back before they are
  // reinstalled -- a frame removed from the document must stop answering at its
  // old index, and the count is the only thing that says which indices were
  // ours to remove.
  var installedFrameIndices = 0;
  globalThis.__refreshNamedProperties = function() {
    drainHandlerChanges();
    // Creating an initial blank context can synchronously run an iframe load
    // callback. Discover contexts first, then rebuild indices from the live
    // tree: the callback may have removed a frame or recursively refreshed us.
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
    for (var oldIndex = 0; oldIndex < installedNamedProperties.length; oldIndex++) {
      var entry = installedNamedProperties[oldIndex];
      var current = Object.getOwnPropertyDescriptor(globalThis, entry.name);
      if (current && current.get === entry.get) {
        delete globalThis[entry.name];
      }
    }
    installedNamedProperties = [];
    var elements = document.querySelectorAll('*');
    for (var index = 0; index < elements.length; index++) {
      var name = elements[index].getAttribute('id');
      if (!name || Object.prototype.hasOwnProperty.call(globalThis, name)) {
        continue;
      }
      (function(namedId) {
        var getter = function() { return document.getElementById(namedId); };
        Object.defineProperty(globalThis, namedId, {
          configurable: true,
          enumerable: true,
          get: getter,
          // HTML puts named properties on Window's prototype chain, so a
          // script assigning the same name shadows them. Here they are own
          // accessors, and a getter-only accessor would make that assignment
          // fail silently -- an `id="test"` element would then shadow
          // testharness's own `test()`. Replacing self with a data property
          // reproduces the shadowing.
          set: function(value) {
            Object.defineProperty(globalThis, namedId, {
              configurable: true,
              enumerable: true,
              writable: true,
              value: value
            });
          }
        });
        installedNamedProperties.push({ name: namedId, get: getter });
      })(name);
    }
  };

  // Host-facing synthetic-event entry (the input -> event bridge). `wrapNode` is
  // IIFE-local, so a host eval can't reach it directly; this exposes a minimal
  // global the host calls with a raw NodeId (e.g. from a hit-test) and an event
  // type. Returns dispatchEvent's value: false iff preventDefault was called, so
  // the host knows whether to run the default action (follow the link, etc.).
  // The GC tick's half of the opaque-root policy, called by
  // `Runtime::collect_garbage` before it forces a collection.
  //
  // `clear` is a comma-separated list of raw node ids that are now **connected**:
  // the host holds a strong engine root on each, so they must leave whatever
  // detached group they were in — otherwise an immortal connected wrapper would
  // hold its old group's array and keep a removed subtree alive forever.
  //
  // `spec` is `root=id,id,id;root=id,id`: one clause per detached tree whose
  // membership changed, listing every member that has a wrapper. Both arguments
  // are empty in the steady state, so a frame that moves nothing costs one call
  // and two empty-string tests.
  function gcPolicy(clear, spec) {
    // Only wrappers that already exist in the canonical cache participate.
    // Calling wrapNode here could run a custom-element constructor while the
    // collector is rebuilding private ephemeron bookkeeping.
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

    // These are private Rust-generated primitive strings. Split them with the
    // captured builtin and null-prototype separators, so separator lookup and
    // delimiter coercion cannot reach author code.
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

  // Host input dispatch: build the event; the registry does the walk.
  globalThis.__dispatchHostEvent = function(rawId, type) {
    var node = wrapNode(__reflectNode(userAgentString(rawId)));
    if (!node) { return false; }
    var ev = new userAgentEventConstructor(userAgentString(type), { bubbles: true, cancelable: true });
    return applyDOMBrand(dispatchNodeEvent, node, [ev]);
  };
  // Parser-owned external script load failure. Keep the node wrapper and event
  // constructor in this closure so author globals cannot replace the host path.
  globalThis.__dispatchScriptLoadError = function(rawId) {
    var node = wrapNode(__reflectNode(userAgentString(rawId)));
    if (!node) return false;
    return applyDOMBrand(dispatchNodeEvent, node, [new userAgentEventConstructor('error', { bubbles: false, cancelable: false })]);
  };
  globalThis.__dispatchFrameLoad = function(rawId) {
    var node = wrapNode(__reflectNode(userAgentString(rawId)));
    if (!node) return false;
    return applyDOMBrand(dispatchNodeEvent, node, [new userAgentEventConstructor('load', { bubbles: false })]);
  };

  // TransitionEvent (css-transitions): an Event carrying `propertyName`,
  // `elapsedTime`, and `pseudoElement`. Bubbles, not cancelable. Minimal:
  // backed by the shell Event with the extra fields attached and the instance
  // reparented onto TransitionEvent.prototype, so `instanceof TransitionEvent`
  // (what the WPT event tests assert first) and `instanceof Event` both hold.
  globalThis.TransitionEvent = function(type, init) {
    init = init || {};
    var ev = new userAgentEventConstructor(userAgentString(type), {
      bubbles: init.bubbles !== undefined ? !!init.bubbles : true,
      cancelable: !!init.cancelable,
    });
    ev.propertyName = init.propertyName !== undefined ? userAgentString(init.propertyName) : '';
    ev.elapsedTime = init.elapsedTime !== undefined ? userAgentNumber(init.elapsedTime) : 0;
    ev.pseudoElement = init.pseudoElement !== undefined ? userAgentString(init.pseudoElement) : '';
    userAgentSetPrototypeOf(ev, userAgentTransitionEventConstructor.prototype);
    return ev;
  };
  globalThis.TransitionEvent.prototype = Object.create(Event.prototype, {
    constructor: { value: globalThis.TransitionEvent, writable: true, configurable: true },
  });
  var userAgentTransitionEventConstructor = globalThis.TransitionEvent;

  // Host bridge: dispatch a transition* event at a node (from the layout tick's
  // harvested lifecycle events). `type` is one of transitionrun /
  // transitionstart / transitionend / transitioncancel.
  globalThis.__dispatchTransition = function(rawId, type, propertyName, elapsedTime) {
    var node = wrapNode(__reflectNode(userAgentString(rawId)));
    if (!node) { return false; }
    var ev = new userAgentTransitionEventConstructor(userAgentString(type), {
      propertyName: propertyName,
      elapsedTime: elapsedTime,
    });
    return applyDOMBrand(dispatchNodeEvent, node, [ev]);
  };

  // ---- UA-generated input events (touch / wheel) ----
  //
  // The passive-listener optimization, and the rule WPT's
  // `dom/events/non-cancelable-when-passive` pins: a UA-generated touch or wheel
  // event is cancelable **only if some non-passive listener for its type exists
  // on the propagation path**. If every listener is passive, nothing can call
  // preventDefault, so the UA marks the event non-cancelable (and is free to
  // scroll without consulting script). Only the DOM knows the listener set, so
  // the decision lives here rather than in the host.
  //
  // This applies to the UA input path only. A *script*-dispatched event keeps
  // whatever `cancelable` its constructor was given, passive listeners or not
  // (`generic-events-stay-cancelable`).
  function hasNonPassiveListener(node, type) {
    return eventCore.hasNonPassive(node.__ref, type, windowKeyOf(node));
  }

  // Host bridge: dispatch a touch event carrying one touch point. Per Touch
  // Events, `touches`/`targetTouches` list the points currently on the surface
  // (empty once the finger lifts), while `changedTouches` always carries the
  // point this event is about.
  globalThis.__dispatchTouch = function(rawId, type, x, y, identifier) {
    var node = wrapNode(__reflectNode(userAgentString(rawId)));
    if (!node) { return false; }
    type = userAgentString(type);
    var touch = new userAgentTouchConstructor({
      identifier: userAgentNumber(identifier), target: node,
      clientX: userAgentNumber(x), clientY: userAgentNumber(y),
      pageX: userAgentNumber(x), pageY: userAgentNumber(y),
      screenX: userAgentNumber(x), screenY: userAgentNumber(y),
      force: (type === 'touchend' || type === 'touchcancel') ? 0 : 1,
    });
    var lifted = (type === 'touchend' || type === 'touchcancel');
    var active = lifted ? [] : [touch];
    var ev = new userAgentTouchEventConstructor(type, {
      bubbles: true,
      cancelable: hasNonPassiveListener(node, type),
      touches: active,
      targetTouches: active,
      changedTouches: [touch],
    });
    return applyDOMBrand(dispatchNodeEvent, node, [ev]);
  };

  // Host bridge: dispatch a wheel input as both the standard `wheel` event and
  // the legacy `mousewheel` (WPT covers both). Each gets its own cancelable
  // decision, since the rule is per event type.
  globalThis.__dispatchWheel = function(rawId, x, y, deltaX, deltaY, deltaMode) {
    var node = wrapNode(__reflectNode(userAgentString(rawId)));
    if (!node) { return false; }
    var proceed = true;
    for (var i = 0; i < 2; i++) {
      var type = (i === 0) ? 'wheel' : 'mousewheel';
      var ev = new userAgentWheelEventConstructor(type, {
        bubbles: true,
        cancelable: hasNonPassiveListener(node, type),
        clientX: userAgentNumber(x), clientY: userAgentNumber(y),
        screenX: userAgentNumber(x), screenY: userAgentNumber(y),
        deltaX: userAgentNumber(deltaX), deltaY: userAgentNumber(deltaY), deltaZ: 0,
        deltaMode: userAgentNumber(deltaMode),
      });
      if (type === 'mousewheel') {
        // Legacy: wheelDelta is the inverse of deltaY, scaled by 120 per notch.
        ev.wheelDelta = -userAgentNumber(deltaY) * 120;
        ev.wheelDeltaX = -userAgentNumber(deltaX) * 120;
        ev.wheelDeltaY = -userAgentNumber(deltaY) * 120;
      }
      if (!applyDOMBrand(dispatchNodeEvent, node, [ev])) { proceed = false; }
    }
    return proceed;
  };

  // AnimationEvent (css-animations): the `@keyframes` twin of TransitionEvent.
  // Carries `animationName` (the @keyframes rule's name) rather than a property
  // name, plus `elapsedTime` and `pseudoElement`. Bubbles, not cancelable.
  // Prototype-chained exactly like TransitionEvent, for `instanceof`.
  globalThis.AnimationEvent = function(type, init) {
    init = init || {};
    var ev = new userAgentEventConstructor(userAgentString(type), {
      bubbles: init.bubbles !== undefined ? !!init.bubbles : true,
      cancelable: !!init.cancelable,
    });
    ev.animationName = init.animationName !== undefined ? userAgentString(init.animationName) : '';
    ev.elapsedTime = init.elapsedTime !== undefined ? userAgentNumber(init.elapsedTime) : 0;
    ev.pseudoElement = init.pseudoElement !== undefined ? userAgentString(init.pseudoElement) : '';
    userAgentSetPrototypeOf(ev, userAgentAnimationEventConstructor.prototype);
    return ev;
  };
  globalThis.AnimationEvent.prototype = Object.create(Event.prototype, {
    constructor: { value: globalThis.AnimationEvent, writable: true, configurable: true },
  });
  var userAgentAnimationEventConstructor = globalThis.AnimationEvent;

  // Host bridge: dispatch an animation* event at a node (from the layout tick's
  // harvested lifecycle events). `type` is one of animationstart /
  // animationiteration / animationend / animationcancel.
  globalThis.__dispatchAnimation = function(rawId, type, animationName, elapsedTime) {
    var node = wrapNode(__reflectNode(userAgentString(rawId)));
    if (!node) { return false; }
    var ev = new userAgentAnimationEventConstructor(userAgentString(type), {
      animationName: animationName,
      elapsedTime: elapsedTime,
    });
    return applyDOMBrand(dispatchNodeEvent, node, [ev]);
  };

  // window.matchMedia (css-mediaqueries): a MediaQueryList over the host's
  // media-query evaluation. `.matches` / `.media` are LIVE (re-evaluated against
  // the current device on each access). `change` fires (addEventListener /
  // addListener / onchange) when the host calls
  // `Runtime::notify_media_features_changed` and the query's result flipped.
  // Note: a MQL with a change listener is retained for re-evaluation (a small
  // leak vs a real weak-ref registry); MQLs never listened to are not retained.
  (function() {
    var live = []; // `fire` closures for MQLs with a change listener / onchange
    function evalq(q) { return __matchMedia(q); }
    globalThis.matchMedia = function(query) {
      var q = String(query);
      var listeners = [];
      var last = evalq(q).charAt(0) === '1';
      var registered = false;
      var onchange = null;
      var mql = {
        get matches() { return evalq(q).charAt(0) === '1'; },
        get media() { var r = evalq(q); var nl = r.indexOf('\n'); return nl >= 0 ? r.slice(nl + 1) : ''; },
        addEventListener: function(type, cb) {
          if (type === 'change' && typeof cb === 'function') { listeners.push(cb); register(); }
        },
        removeEventListener: function(type, cb) {
          if (type === 'change') { var i = listeners.indexOf(cb); if (i >= 0) listeners.splice(i, 1); }
        },
        addListener: function(cb) { this.addEventListener('change', cb); },
        removeListener: function(cb) { this.removeEventListener('change', cb); },
        dispatchEvent: function() { return false; },
      };
      Object.defineProperty(mql, 'onchange', {
        configurable: true, enumerable: true,
        get: function() { return onchange; },
        set: function(v) { onchange = v; if (typeof v === 'function') register(); },
      });
      function register() { if (!registered) { registered = true; live.push(fire); } }
      function fire() {
        var now = evalq(q).charAt(0) === '1';
        if (now === last) { return; }
        last = now;
        var ev = { type: 'change', matches: now, media: mql.media, target: mql, currentTarget: mql };
        if (typeof onchange === 'function') { try { onchange.call(mql, ev); } catch (e) {} }
        var snap = listeners.slice();
        for (var i = 0; i < snap.length; i++) { try { snap[i].call(mql, ev); } catch (e) {} }
      }
      return mql;
    };
    // Re-evaluate all listened MediaQueryLists; fire `change` on those that
    // flipped. The host calls this after any device / preference change.
    globalThis.__reevaluateMediaQueries = function() {
      var snap = live.slice();
      for (var i = 0; i < snap.length; i++) { snap[i](); }
    };
  })();

  // ---- Child browsing contexts on the Window --------------------------------
  //
  // `window.frames` *is* the window (HTML): the child browsing contexts are the
  // window's own indexed properties and `window.length` is how many there are.
  // So `frames` staying `globalThis` was already right; what was missing is
  // that `length` always read as `undefined` and `window[0]` never existed.
  //
  // The count is taken from the document rather than from a registry, and that
  // is load-bearing rather than lazy: a nested browsing context exists only for
  // an `<iframe>` **in the document tree**, and a `<template>`'s contents have
  // no parent by construction (the Shadow DOM lane's shape), so no walk of the
  // document reaches them and a templated frame is correctly absent.
  // `frames` is `window`, read live: it has to answer with the browsing
  // context's WindowProxy, which is installed after this bootstrap runs.
  // WebIDL [Replaceable], like `self`.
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
    // `[Replaceable]`: assignment shadows with a data property rather than
    // silently failing on a getter-only accessor.
    set: function(value) {
      Object.defineProperty(globalThis, 'length', {
        configurable: true, enumerable: true, writable: true, value: value
      });
    }
  });
  // A top-level browsing context has no container element. Every document this
  // runtime hosts is top-level today — one Runtime per browsing context is the
  // agreed shape, and the second Runtime is a named residual — so `null` is the
  // correct answer here rather than a placeholder.
  Object.defineProperty(globalThis, 'frameElement', {
    configurable: true,
    enumerable: false,
    get: function() { return null; }
  });

  // Minimal CustomElementRegistry: define/get/getName/whenDefined/upgrade plus
  // a first customized-built-ins slice over the HTML interface table.
  (function() {
    function CustomElementRegistry() {}
    var pending = Object.create(null);
    var definitionRunning = false;
    CustomElementRegistry.prototype.define = function(name, ctor, options) {
      if (typeof ctor !== 'function') {
        throw new TypeError('constructor must be a function');
      }
      name = String(name);
      var extension = options == null ? undefined : options.extends;
      if (extension !== undefined) extension = String(extension);
      if (!isValidCustomElementName(name)) {
        throw customElementSyntaxError(name);
      }
      if (name in customElementDefinitions || customElementDefinitionsByCtor.has(ctor)) {
        throw new (globalThis.DOMException || TypeError)('name already defined', 'NotSupportedError');
      }
      var isCustomizedBuiltIn = extension !== undefined;
      var localName = isCustomizedBuiltIn ? extension : name;
      var builtInPrototype = elementSubclassProto[localName];
      if (isCustomizedBuiltIn &&
          (isValidCustomElementName(localName) || !builtInPrototype ||
           builtInPrototype === htmlUnknownElementPrototype)) {
        throw new (globalThis.DOMException || TypeError)('unknown built-in extension target', 'NotSupportedError');
      }
      if (definitionRunning) {
        throw new (globalThis.DOMException || TypeError)('definition already running', 'NotSupportedError');
      }
      definitionRunning = true;
      var def;
      try {
        var prototype = ctor.prototype;
        if (!prototype || (typeof prototype !== 'object' && typeof prototype !== 'function')) {
          throw new TypeError('constructor prototype must be an object');
        }
        var callbacks = {
          connectedCallback: customElementCallback(prototype, 'connectedCallback'),
          disconnectedCallback: customElementCallback(prototype, 'disconnectedCallback'),
          connectedMoveCallback: customElementCallback(prototype, 'connectedMoveCallback'),
          adoptedCallback: customElementCallback(prototype, 'adoptedCallback'),
          attributeChangedCallback: customElementCallback(prototype, 'attributeChangedCallback')
        };
        var observedAttributes = [];
        if (callbacks.attributeChangedCallback) {
          observedAttributes = toDomStringSequence(ctor.observedAttributes);
        }
        var disabledFeatures = toDomStringSequence(ctor.disabledFeatures).map(String);
        var formAssociated = !!ctor.formAssociated;
        if (formAssociated) {
          callbacks.formAssociatedCallback = customElementCallback(prototype, 'formAssociatedCallback');
          callbacks.formResetCallback = customElementCallback(prototype, 'formResetCallback');
          callbacks.formDisabledCallback = customElementCallback(prototype, 'formDisabledCallback');
          callbacks.formStateRestoreCallback = customElementCallback(prototype, 'formStateRestoreCallback');
        }
        def = {
          name: name,
          localName: localName,
          ctor: ctor,
          customizedBuiltIn: isCustomizedBuiltIn,
          observedAttributes: observedAttributes,
          callbacks: callbacks,
          formAssociated: formAssociated,
          disabledFeatures: disabledFeatures
        };
      } finally {
        definitionRunning = false;
      }
      customElementDefinitions[name] = def;
      if (isCustomizedBuiltIn) {
        customizedBuiltInDefinitions[customElementKey(localName, name)] = def;
      } else {
        autonomousCustomElementDefinitions[localName] = def;
      }
      customElementDefinitionsByCtor.set(ctor, def);
      ceActivate();
      ceRunScoped(upgradeCustomElementTree, null, [document]);
      if (pending[name]) { pending[name].resolve(ctor); delete pending[name]; }
    };
    CustomElementRegistry.prototype.get = function(name) {
      var def = customElementDefinitions[name];
      return def ? def.ctor : undefined;
    };
    CustomElementRegistry.prototype.getName = function(ctor) {
      if (typeof ctor !== 'function') throw new TypeError('constructor must be a function');
      var def = customElementDefinitionsByCtor.get(ctor);
      return def ? def.name : null;
    };
    CustomElementRegistry.prototype.whenDefined = function(name) {
      name = String(name);
      if (!isValidCustomElementName(name)) {
        return Promise.reject(customElementSyntaxError(name));
      }
      if (name in customElementDefinitions) return Promise.resolve(customElementDefinitions[name].ctor);
      if (pending[name]) return pending[name].promise;
      var slot = {};
      slot.promise = new Promise(function(resolve) { slot.resolve = resolve; });
      pending[name] = slot;
      return slot.promise;
    };
    CustomElementRegistry.prototype.upgrade = function(root) {
      ceRunScoped(upgradeCustomElementTree, null, [root]);
    };
    globalThis.CustomElementRegistry = CustomElementRegistry;
    globalThis.customElements = new CustomElementRegistry();
  })();

  // ---- Event handlers (HTML §8.1.8) ----
  //
  // Event handlers (HTML 8.1.8.1). One slot per (target, type), in a private
  // agent-wide table: its value is a callback or an uncompiled content
  // attribute source. A slot owns one listener, registered when the slot
  // activates, so the handler keeps that place among addEventListener
  // listeners. Null (the IDL attribute, or a removed content attribute)
  // deactivates: the listener goes, and a later value takes a new place.
  // Content attributes arrive through the arena's change queue, whichever of
  // parser, fragment or script set them. The queue drains in the realm that
  // owns the arena, so a handler compiles there.
  var handlerSlots = globalThis.__agentTimers.domHandlerSlots;
  if (!handlerSlots) handlerSlots = globalThis.__agentTimers.domHandlerSlots = new WeakMap();
  var handlerTypes = Object.create(null), windowHandlerTypes = Object.create(null);
  var takeHandlerChanges = globalThis.__ehTake;
  delete globalThis.__ehTake;
  var compileHandlerFunction = globalThis.Function;
  var windowListenerAdd = globalThis.EventTarget.prototype.addEventListener;
  var windowListenerRemove = globalThis.EventTarget.prototype.removeEventListener;
  var handlerPreventDefault = globalThis.Event.prototype.preventDefault;
  // `with` builds the content attribute's scope (element, form owner,
  // document). An engine whose `with` does not bind the object compiles
  // against the global scope only.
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
  // 'allowed', 'blocked' (content security policy), 'disabled' (scripting
  // off) or 'inactive' (no live browsing context).
  function handlerState(mode, ref) {
    var platform = handlerPlatform(ref);
    return platform ? platform.bodyLoadState(mode, ref) : 'inactive';
  }
  // A body or frameset handler reflects to its document's Window, and to
  // nothing when that document has no browsing context.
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
  // HTML "getting the current value of the event handler".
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
      // Parse alone first: a body that closes the wrapper's braces must fail.
      var handler = compileHandlerFunction(params, slot.value);
      // A Window target has the global scope alone.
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
      // A syntax error clears the value without deactivating the listener.
      slot.value = null;
      if (reportListenerException) reportListenerException(error, undefined, name);
      return null;
    }
  }
  // `element` is the content attribute's, absent for an IDL value.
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
      // An attribute changed by an earlier listener of this dispatch takes
      // effect now.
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

  // HTML's attribute change steps for one queued change. A removal
  // deactivates; a set reads the current value, and skips when a later queued
  // removal has already taken the attribute away.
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
    // An inactive document keeps its source uncompiled; policy and disabled
    // scripting drop it here, when the attribute changes.
    var state = handlerState('capture', ref);
    if (state === 'blocked' || state === 'disabled') return;
    setHandler(target, type, source, element);
  }
  // The arena's queue: `<raw node id>\t<local name>\t<present>` per line.
  var drainingHandlers = false;
  function drainHandlerChanges() {
    if (drainingHandlers || !takeHandlerChanges) return;
    drainingHandlers = true;
    try {
      var changes = takeHandlerChanges();
      if (!changes) return;
      var lines = applyDOMBrand(formSplit, changes, ['\n']);
      for (var i = 0; i < lines.length; i++) {
        // One failing change must not drop the rest of the queue.
        try { applyHandlerChange(lines[i]); }
        catch (ex) { if (reportListenerException) reportListenerException(ex); }
      }
    } finally {
      drainingHandlers = false;
    }
  }
  eventCore.setHandlerSync(drainHandlerChanges);
  // Script's own attribute mutations drain at once, so policy is read when the
  // attribute changes rather than at the next event.
  function handlerAttributeMutated(name) {
    if (name && (name[0] === 'o' || name[0] === 'O') && (name[1] === 'n' || name[1] === 'N')) drainHandlerChanges();
  }
  // A borrowed accessor reads a node whose arena another realm drains.
  function drainHandlersOf(node) {
    drainHandlerChanges();
    var ref = privateGet(formRefs, node), platform = ref && handlerPlatform(ref);
    if (platform && platform.drainHandlerChanges !== drainHandlerChanges) platform.drainHandlerChanges();
  }
  // document.open drops the Window handlers its old body set.
  function clearContentHandlers(doc) {
    var platform = privateGet(documentPlatforms, doc);
    var slots = platform && privateGet(handlerSlots, platform.view);
    for (var type in slots) if (slots[type].element) setHandler(platform.view, type, null);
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
      'pointerenter', 'pointerleave', 'pointercancel', 'gotpointercapture', 'lostpointercapture',
      'keydown', 'keyup', 'keypress',
      // NB: on* touch handlers (ontouchstart, …) are deliberately omitted. Per
      // Touch Events, those IDL attributes exist only when "expose legacy touch
      // event APIs" is true (a touch-capable device); genet is not one, and
      // `'ontouchstart' in document` gates real WPT branches
      // (Document-createEvent-touchevent). Touch listeners still work via
      // addEventListener; only the on* reflection is gated. The TouchEvent
      // *interface* object stays defined (H8b).
      'wheel',
      'input', 'change', 'beforeinput', 'submit', 'reset', 'select', 'invalid',
      'focusin', 'focusout', 'abort', 'cancel', 'close',
      'drag', 'dragstart', 'dragend', 'dragenter', 'dragover', 'dragleave', 'drop',
      'copy', 'cut', 'paste',
      'selectionchange', 'selectstart',
      'animationstart', 'animationiteration', 'animationend', 'animationcancel',
      'transitionstart', 'transitionrun', 'transitionend', 'transitioncancel',
      'toggle', 'beforetoggle', 'beforematch', 'scrollend', 'slotchange', 'formdata',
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
    // The Window: every handler registers on the global EventTarget seam
    // (globalThis.addEventListener delegates to it). One object holds the
    // slots, whichever form of the global an accessor receives.
    var all = ELEMENT_HANDLERS.concat(WINDOW_REFLECTING);
    function ownWindow() { return bodyLoadWindow; }
    for (var k = 0; k < all.length; k++) defineHandler(globalThis, all[k], ownWindow);
  })();

  // -- DOMParser / XMLSerializer ---------------------------------------------
  //
  // `parseFromString` builds a whole new Document in the same arena through the
  // static tier's parsers: html5ever for `text/html`, xml5ever for the four XML
  // types. The native result distinguishes parse failure from authored markup.
  var XML_TYPES = {
    'text/xml': 1, 'application/xml': 1,
    'application/xhtml+xml': 1, 'image/svg+xml': 1
  };
  var nativeParseDocument = globalThis.__parseDocument;
  function parseDocument(source, type, response) {
    var isHtml = type === 'text/html';
    var doc = wrapNode(nativeParseDocument(String(source), isHtml ? 'html' : 'xml'));
    if (doc) setDocumentMetadata(doc, isHtml, type, response);
    return doc;
  }
  // Fetch captures this during bootstrap to consume the same parse result.
  if (globalThis.window === globalThis) globalThis.__domParseDocumentForFetch = function(source, type, url, lastModified) {
    return parseDocument(source, type, {
      url: url || 'about:blank',
      origin: privateGet(documentPlatforms, document).readOrigin(),
      lastModified: lastModified
    });
  };
  function DOMParser() {
    if (!(this instanceof DOMParser)) return new DOMParser();
  }
  DOMParser.prototype.parseFromString = function(source, type) {
    type = String(type);
    if (type !== 'text/html' && !XML_TYPES[type]) {
      throw new TypeError("DOMParser.parseFromString: unsupported type '" + type + "'");
    }
    var doc = parseDocument(source, type);
    if (!doc) {
      // Parse failure (XML only; the HTML parser never fails).
      var bad = wrapNode(__createDocument());
      setDocumentMetadata(bad, false, type);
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
  function assignXmlPrefix(scope, prefix, ns) {
    // Moving a changed binding to the end keeps nearest declarations last.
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
    var scope = new Map(inheritedScope);
    var attrs = attributeRecords(node);
    var localPrefixes = new Set();
    var declaredDefault = null;
    // Namespace declarations apply to the whole start tag, even when the
    // attribute using a prefix precedes its declaration in the DOM.
    for (var i = 0; i < attrs.length; i++) {
      var attr = attrs[i];
      attr.value = __getAttributeNS(node.__ref, nsArg(attr.ns), attr.local);
      if (attr.ns !== XMLNS_NS) continue;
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
        // A null-namespace attribute named xmlns is not a namespace binding.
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
  function quoteXmlDoctypeId(id) {
    var delimiter = id.indexOf('"') === -1 ? '"' : "'";
    return delimiter + id + delimiter;
  }
  function serializeXml(node, defaultNs, scope, state) {
    switch (node.nodeType) {
      case 1: return serializeXmlElement(node, defaultNs, scope, state);
      case 3: return xmlEscape(node.data, false);
      case 4: return '<![CDATA[' + node.data + ']]>';
      case 7: return '<?' + node.target + ' ' + node.data + '?>';
      case 8: return '<!--' + node.data + '-->';
      case 10: {
        var doctype = '<!DOCTYPE ' + node.name;
        if (node.publicId) doctype += ' PUBLIC ' + quoteXmlDoctypeId(node.publicId);
        else if (node.systemId) doctype += ' SYSTEM';
        if (node.systemId) doctype += ' ' + quoteXmlDoctypeId(node.systemId);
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
  XMLSerializer.prototype.serializeToString = function(node) {
    if (!privateSetHas(domNodes, node)) {
      throw new TypeError('XMLSerializer.serializeToString requires a Node');
    }
    return serializeXml(node, null, new Map([['xml', XML_NS]]), { nextPrefix: 1 });
  };
  setClassString(XMLSerializer.prototype, 'XMLSerializer');

  // ---- Shadow DOM ---------------------------------------------------------
  //
  // The arena owns the shadow root, its init dictionary and the slot assignment
  // table (see genet-scripted-dom/shadow.rs). What lives here is the DOM
  // surface over them plus the one policy the arena deliberately does not
  // apply: a **closed** root is invisible to `element.shadowRoot`, but is fully
  // present to layout, serialization and the reflector-liveness policy, which
  // all need it regardless of mode.

  // ShadowRoot : DocumentFragment.
  function ShadowRoot() {
    throw new TypeError('Illegal constructor');
  }
  ShadowRoot.prototype = Object.create(DocumentFragment.prototype);
  ShadowRoot.prototype.constructor = ShadowRoot;
  // The shape-interface installer already minted a `ShadowRoot` stub with the
  // right class string; replacing the constructor here loses it unless it is
  // re-stamped, and `Object.prototype.toString.call(root)` is observable.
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
  // A shadow root's `innerHTML` is its own children, like any fragment's; the
  // scripted arena already serializes a fragment as its children.
  Object.defineProperty(ShadowRoot.prototype, 'innerHTML', {
    configurable: true,
    get: function() { return String(__getInnerHtml(this.__ref)); },
    set: function(value) {
      moSetInnerHtml(this.__ref, String(value));
      flushSlotChanges();
    }
  });
  Object.defineProperty(ShadowRoot.prototype, 'activeElement', {
    configurable: true, get: function() { return projectedFocus(privateGet(formRefs, this)); }
  });

  // The shadow root whose tree contains `node`, or null.
  function shadowRootContaining(node) {
    var root = nodeTreeRoot(node);
    return (root && root.nodeType === 11 && __shadowHost(root.__ref) !== null) ? root : null;
  }

  // Element.attachShadow / shadowRoot.
  Element.prototype.attachShadow = function(init) {
    init = init || {};
    var mode = String(init.mode === undefined ? '' : init.mode);
    if (mode !== 'open' && mode !== 'closed') {
      throw new TypeError('attachShadow: mode must be open or closed');
    }
    var assignment = init.slotAssignment === undefined ? 'named' : String(init.slotAssignment);
    if (assignment !== 'named' && assignment !== 'manual') {
      throw new TypeError('attachShadow: slotAssignment must be named or manual');
    }
    var result = __attachShadow(
      this.__ref, mode,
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
    flushSlotChanges();
    return root;
  };
  Object.defineProperty(Element.prototype, 'shadowRoot', {
    configurable: true,
    get: function() {
      var root = wrapNode(__shadowRoot(this.__ref));
      if (!root) return null;
      var init = shadowInitOf(root);
      return (init && init.mode === 'closed') ? null : root;
    }
  });

  // The slot a node is assigned to. On Node, not Element: a text node is a
  // slottable too.
  Object.defineProperty(Node.prototype, 'assignedSlot', {
    configurable: true,
    get: function() {
      var slot = wrapNode(__assignedSlot(this.__ref));
      if (!slot) return null;
      // A slot inside a closed tree is not exposed to the light DOM.
      var root = shadowRootContaining(slot);
      var init = root ? shadowInitOf(root) : null;
      return (init && init.mode === 'closed') ? null : slot;
    }
  });

  // HTMLSlotElement.
  function slotAssignedNodes(slot) {
    var raw = String(__assignedNodes(slot.__ref));
    if (!raw) return [];
    var out = [];
    var parts = raw.split(',');
    for (var i = 0; i < parts.length; i++) {
      // Route the raw ids through the agent: after an adopted shadow tree the
      // assignment table names nodes in another arena, which a realm-local
      // `__reflectNode` cannot see - it would silently report an empty slot.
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
      // Not flattened: the assignment as recorded, and nothing else.
      if (!options || !options.flatten) return nodes;
      // Flattened: fallback content stands in for an empty slot, and a nested
      // slot is replaced by whatever it would itself show.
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

  // `slotchange` fires at the slot, bubbling, once per slot whose assignment
  // moved. The arena records which slots those are at the mutation itself;
  // nothing here walks the tree looking for them.
  function flushSlotChanges() {
    var raw = String(__takeSlotChanges());
    if (!raw) return;
    var parts = raw.split(',');
    for (var i = 0; i < parts.length; i++) {
      var slot = nodeByRawId(parts[i]);
      if (slot) slot.dispatchEvent(new Event('slotchange', { bubbles: true, composed: false }));
    }
  }
  globalThis.__flushSlotChanges = flushSlotChanges;

  // HTMLTemplateElement.content — the inert fragment, owned by the shared inert
  // template document, so two templates' contents share one ownerDocument.
  function installTemplateInterface() {
    var Template = globalThis.HTMLTemplateElement;
    if (!Template || !Template.prototype) return;
    Object.defineProperty(Template.prototype, 'content', {
      configurable: true,
      get: function() {
        var fragment = templateContentsOf(this);
        // Record the inert owner once: `content.ownerDocument` is the shared
        // template-contents document, not the page's, and the fragment is
        // detached so no tree walk could work that out.
        if (fragment && !ownerDocuments.get(fragment)) {
          var inertDocument = wrapNode(__templateOwnerDocument(fragment.__ref));
          setDocumentMetadata(inertDocument, true, 'application/xml');
          ownerDocuments.set(fragment, inertDocument);
        }
        return fragment;
      }
    });
    // HTML: `innerHTML` on a template element is defined over its **template
    // contents**, not its children — a template has no children in the tree.
    // Without this the getter serializes an always-empty child list and the
    // setter puts nodes somewhere no walk reaches.
    Object.defineProperty(Template.prototype, 'innerHTML', {
      configurable: true,
      get: function() {
        var fragment = this.content;
        return fragment ? String(__getInnerHtml(fragment.__ref)) : '';
      },
      set: function(html) {
        var fragment = this.content;
        if (fragment) moSetInnerHtml(fragment.__ref, String(html));
      }
    });
  }

  // `getHTML` / `setHTMLUnsafe`: the two operations that may cross a shadow
  // boundary on purpose. `innerHTML` never does, in either direction — that
  // separation is the reason these two exist at all.
  function getHTMLOf(node, options) {
    var include = options && options.serializableShadowRoots ? '1' : '0';
    return String(__getHTML(node.__ref, include));
  }
  Element.prototype.getHTML = function(options) { return getHTMLOf(this, options); };
  ShadowRoot.prototype.getHTML = function(options) { return getHTMLOf(this, options); };
  Element.prototype.setHTMLUnsafe = function(html) {
    this.innerHTML = String(html);
    __realizeDeclarativeShadow(this.__ref);
    flushSlotChanges();
  };
  ShadowRoot.prototype.setHTMLUnsafe = Element.prototype.setHTMLUnsafe;

  // The clone walker's shadow hook (declared above it, defined here because it
  // needs `attachShadow`). Only a **clonable** root is carried, and it is
  // always deep — `cloneNode(false)` on a host still gets the whole tree.
  globalThis.__cloneShadowRootInto = function(source, copy, copyDocument) {
    var root = wrapNode(__shadowRoot(source.__ref));
    if (!root) return;
    var init = shadowInitOf(root);
    if (!init || !init.clonable) return;
    var cloned = copy.attachShadow({
      mode: init.mode,
      delegatesFocus: init.delegatesFocus,
      clonable: true,
      serializable: init.serializable,
      slotAssignment: init.slotAssignment
    });
    var kids = root.childNodes;
    for (var i = 0; i < kids.length; i++) {
      cloned.appendChild(globalThis.__cloneNodeInto(kids[i], copyDocument, true));
    }
  };

  // ---- Dynamic markup insertion, currentScript, and the parser's hooks ----
  //
  // `document.write` is not a DOM operation: it inserts source into the
  // tokenizer's input stream at the insertion point. All four entry points
  // therefore hand the source to the host, which knows whether a parser is
  // running (queue it for that parser's insertion point) or not (imply
  // document.open and feed the document's own source stream).
  //
  // `pumpOpenStream` is the seam that lets a `<script>` in written source run.
  // The host's tokenizer cannot call back into the engine, so it stops at each
  // `<script>` and hands the source out here, where evaluating it is ordinary.
  // The loop keeps pumping afterwards, so markup the written script itself
  // wrote is tokenized in place, at the insertion point, before the rest.
  var indirectEval = eval;
  // HTML: "when a script element el that is not parser-inserted experiences one
  // of the events listed in the following list, the user agent must immediately
  // prepare the script element" — el becomes connected; a node is inserted into
  // a connected el; a connected el gets a `src` where it had none. `type` is
  // deliberately *not* one of them, which is why
  // `svg/scripted/script-invalid-script-type.html` sets a valid type and then
  // appends a text node: the append is the trigger, and the now-valid type is
  // what makes the preparation reach execution.
  //
  // The host stages the candidates (one arena walk, no wrappers) and hands each
  // one's source out in turn, for the same reason `document.write` does: a
  // native cannot re-enter the engine.
  function runStagedScripts() {
    var guard = 0;
    var previous = __currentScript();
    try {
      for (;;) {
        var source = __nextPreparedScript();
        if (source === null || source === undefined) return;
        if (++guard > 10000) return;
        if (source) {
          try { indirectEval(source); } catch (e) { reportScriptError(e); }
        }
        __prepareScriptEnd(previous);
        __refreshNamedProperties();
      }
    } finally {
      __prepareScriptEnd(previous);
    }
  }
  function prepareScriptsAfterInsertion(parent, roots) {
    if (domAgentDispatch && parent && parent.__ref !== undefined) {
      return domAgentDispatch('prepareScripts', parent.__ref, parent, roots);
    }
    return prepareScriptsAfterInsertionLocal(parent, roots);
  }
  function prepareScriptsAfterInsertionLocal(parent, roots) {
    if (typeof __stageScripts !== 'function') return;
    var staged = 0;
    if (parent && parent.__ref !== undefined) staged += Number(__stageScripts(parent.__ref, '1'));
    if (roots) {
      for (var i = 0; i < roots.length; i++) {
        if (roots[i] && roots[i].__ref !== undefined) staged += Number(__stageScripts(roots[i].__ref, '0'));
      }
    }
    if (staged > 0) runStagedScripts();
  }
  function pumpOpenStream(doc) {
    if (typeof __docPumpStream !== 'function') return;
    var guard = 0;
    var previous = __currentScript();
    try {
      for (;;) {
        var source = __docPumpStream(doc);
        drainHandlerChanges();
        if (source === null || source === undefined) return;
        if (++guard > 10000) return;
        if (source) {
          try { indirectEval(source); } catch (e) { reportScriptError(e); }
        }
      }
    } finally {
      __prepareScriptEnd(previous);
    }
  }
  function reportScriptError(e) {
    try { console.error(String(e && e.stack ? e.stack : e)); } catch (ignored) {}
  }
  Document.prototype.open = function() {
    // The three-argument form is window.open, which the scripted tier has no
    // browsing context for; only the zero-argument document.open is here.
    if (arguments.length >= 2) {
      throw new DOMException('document.open(url, name, features) is not supported',
                             'NotSupportedError');
    }
    drainHandlerChanges();
    __docOpen(this.__ref);
    clearContentHandlers(this);
    __rebindDocument();
    __refreshNamedProperties();
    return this;
  };
  Document.prototype.close = function() {
    pumpOpenStream(this.__ref);
    __docClose(this.__ref);
    __rebindDocument();
    __refreshNamedProperties();
  };
  // The written source runs through the parser inside the call; at each
  // element a definition may claim, the parser hands back so the upgrade and
  // that insertion's reactions run before the write goes on.
  function writeAndUpgrade(text, ref) {
    drainHandlerChanges();
    var created = __docWrite(text, ref);
    if (created === 'o') clearContentHandlers(wrapNode(ref));
    drainHandlerChanges();
    while (created === 'c') {
      __ceUpgradeParsed(String(__docWriteCreated()));
      created = __docWriteContinue();
      drainHandlerChanges();
    }
  }
  Document.prototype.write = function() {
    var text = '';
    for (var i = 0; i < arguments.length; i++) text += String(arguments[i]);
    writeAndUpgrade(text, this.__ref);
    pumpOpenStream(this.__ref);
    __rebindDocument();
    __refreshNamedProperties();
  };
  Document.prototype.writeln = function() {
    var text = '';
    for (var i = 0; i < arguments.length; i++) text += String(arguments[i]);
    writeAndUpgrade(text + '\n', this.__ref);
    pumpOpenStream(this.__ref);
    __rebindDocument();
    __refreshNamedProperties();
  };
  // Set for the duration of a classic script the parser is running, and null
  // everywhere else — including inside a module, per HTML.
  Object.defineProperty(Document.prototype, 'currentScript', {
    configurable: true,
    get: function() { return wrapNode(__currentScript()); }
  });

  // The two questions the parser driver asks the registry between pauses.
  // `__ceShadowDisabledNames` answers html5ever's
  // `allow_declarative_shadow_roots`; `__ceUpgradeParsed` runs the upgrade
  // reaction for elements the parser created since the last pause, so a
  // definition made by an earlier script has taken effect on the tree the next
  // script sees.
  globalThis.__ceShadowDisabledNames = function() {
    var names = [];
    for (var name in customElementDefinitions) {
      var def = customElementDefinitions[name];
      var disabled = def && def.disabledFeatures;
      if (disabled && disabled.indexOf('shadow') !== -1) names.push(def.localName);
    }
    return names.join(',');
  };
  // How many custom elements are defined. While this is non-zero the parser
  // driver hands control back at element creation so the upgrade runs there
  // rather than at the next script pause.
  globalThis.__ceDefinedCount = function() {
    var n = 0;
    for (var name in customElementDefinitions) n++;
    return n;
  };
  globalThis.__ceUpgradeParsed = function(ids) {
    drainHandlerChanges();
    return ceRunScoped(ceUpgradeParsed, null, [ids]);
  };
  function ceUpgradeParsed(ids) {
    var list = String(ids).split(',');
    for (var i = 0; i < list.length; i++) {
      if (!list[i]) continue;
      var node = wrapNode(__reflectNode(list[i]));
      if (!node || node.nodeType !== 1) continue;
      var def = customElementDefinitionForElement(node);
      if (def) upgradeCustomElement(node, def);
    }
  };

  installSlotInterface();
  installTemplateInterface();

  globalThis.XMLSerializer = XMLSerializer;

  function dispatchUserAgentEvent(target, type, bubbles) {
    var event = new userAgentEventConstructor(type, { bubbles: !!bubbles });
    // Keep dispatch lookup dynamic to preserve the target's current override.
    return target.dispatchEvent(event);
  }

  function privateElementRef(node) {
    if (!applyDOMBrand(formNodeHas, domNodes, [node])) throw new formTypeError('Illegal HTMLElement receiver');
    var ref = applyDOMBrand(gcWeakMapGet, formRefs, [node]);
    if (formNamespace(ref) !== XHTML_NS || +formNodeType(ref) !== 1) throw new formTypeError('Expected HTMLElement');
    return ref;
  }
  function privateEvent(type, prototype, bubbles, cancelable, trusted, extra) {
    var event = domObjectCreate(prototype);
    var fields = { __proto__: null, type: type, bubbles: bubbles, cancelable: cancelable, composed: true,
      defaultPrevented: false, __canceled: false, eventPhase: 0, target: null, currentTarget: null,
      srcElement: null, __initialized: true, __dispatch: false, __stop: false, __stopImmediate: false, __inPassive: false, __eid: 0 };
    for (var key in fields) gcDefineProperty(event, key, { value: fields[key], writable: true, configurable: true, enumerable: true });
    if (extra) for (var key in extra) gcDefineProperty(event, key, { value: extra[key], writable: true, configurable: true, enumerable: true });
    eventCore.initializeEventState(event, trusted); return event;
  }
  var focusEventPrototype = globalThis.FocusEvent.prototype;
  var focusGeneration = 0, forcedFocus = false, focusedChild = null;
  globalThis.__flushAutofocus = function(raw) {
    if (!currentFocus()) changeFocus(nativeFormReflect(raw));
  };
  function currentFocus() {
    if (hostFocusedRef && !nativeControlGet(hostFocusedRef, forcedFocus ? 'focus:available' : 'focus:current')) {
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
    // An adopted element can retain a wrapper from its former document.
    // Never expose the other document's focus target through that wrapper.
    if (related && nativeOwnerDocumentOfRef(ref) !== nativeOwnerDocumentOfRef(related)) related = null;
    var e = privateEvent(type, focusEventPrototype, bubbles, false, true,
      { __proto__:null, relatedTarget:wrapNode(related), detail:0, view:globalThis });
    applyDOMBrand(dispatchNodeEvent, wrapNode(ref), [e,source,related]);
  }
  function focusPlatform(ref) {
    var owner = nativeOwnerDocumentOfRef(ref);
    return owner && privateGet(documentPlatforms, owner);
  }
  function blurElement(ref, element) {
    if (currentFocus() === ref || projectedFocus(docRef) === element) changeFocus(null, 'script');
  }
  function changeFocus(next, source, force, child) {
    // An adopted wrapper's methods still belong to the creating realm.
    // The currently owning document must publish focus and dispatch events.
    var platform = privateGet(documentPlatforms, document);
    if (next) {
      var owner = focusPlatform(next);
      if (owner && owner !== platform) return owner.changeFocus(next, source, force, child);
    }
    var old = currentFocus(), oldChild = focusedChild;
    if (old === next && oldChild === (child || null)) return true;
    var turn = ++focusGeneration;
    if (formBindings) formBindings.blur();
    setFocusRef(null);
    if (oldChild) {
      oldChild.changeFocus(null, source);
    } else if (old) {
      fireFocus(old, 'blur', child ? null : next, false, source);
      if (turn !== focusGeneration) return false;
      fireFocus(old, 'focusout', child ? null : next, true, source);
    }
    if (turn !== focusGeneration) return false;
    if (!next) return true;
    // A container in the parent focus chain projects its child document.
    // It is not the element receiving the child's focus/focusin events.
    var frame = platform && platform.embeddingFrame && platform.embeddingFrame();
    if (frame) {
      var container = privateGet(formRefs, frame);
      var parent = container && focusPlatform(container);
      if (!parent || parent === platform ||
          !parent.changeFocus(container, source, false, platform)) return false;
    }
    if (turn !== focusGeneration || nativeOwnerDocumentOfRef(next) !== document ||
        !nativeControlGet(next, force ? 'focus:available' : 'focus:current')) return false;
    forcedFocus = !!force;
    focusedChild = child || null;
    setFocusRef(next);
    if (child) return true;
    fireFocus(next, 'focus', oldChild ? null : old, false, source);
    if (turn !== focusGeneration || currentFocus() !== next) return false;
    fireFocus(next, 'focusin', oldChild ? null : old, true, source);
    return currentFocus() === next;
  }
  function installFocus(focusPrototype, namespace) {
    function focusRef(node) {
      var ref = privateGet(formRefs, node);
      if (!ref || +formNodeType(ref) !== 1 || formNamespace(ref) !== namespace) throw new formTypeError('Illegal focus receiver');
      return ref;
    }
    focusPrototype.focus = function(options) {
      var ref = focusRef(this);
      if (options != null) { void options.preventScroll; void options.focusVisible; }
      var next = nativeControlGet(ref, 'focus:resolve');
      if (next) changeFocus(next, 'script');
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
    var physical = d.code || (d.key === ' ' ? 'Space' : !ch ? d.key :
      code >= 65 && code <= 90 ? 'Key' + applyDOMBrand(keyUpper,d.key,[]) :
      code >= 48 && code <= 57 ? 'Digit' + d.key : '');
    var ev = privateEvent(type,keyboardEventPrototype,true,true,true,{ __proto__:null,
      key:d.key,code:physical,location:0,keyCode:press ? character : code,charCode:character,
      which:press ? character : code,repeat:!!d.repeat,isComposing:false,
      altKey:!!d.alt,ctrlKey:!!d.ctrl,metaKey:!!d.meta,shiftKey:!!d.shift });
    return applyDOMBrand(dispatchNodeEvent,target,[ev]);
  }
  var formsDOM = globalThis.__formsDOM = {
    ref: formInterfaceRef, elementRef: privateElementRef,
    nodeRef: function(node) { if (!applyDOMBrand(formNodeHas, domNodes, [node])) throw new formTypeError('Illegal Node receiver'); return applyDOMBrand(gcWeakMapGet, formRefs, [node]); },
    focused: hostFocusCurrent,
    isElement: function(node) { return applyDOMBrand(formNodeHas, domNodes, [node]) && nativeControlGet(applyDOMBrand(gcWeakMapGet, formRefs, [node]), 'kind') != null; },
    wrap: wrapNode, eventPrototype: userAgentEventPrototype,
    formPrototype: elementSubclassProto.form, inputPrototype: elementSubclassProto.input,
    htmlPrototype: htmlInterfaceConstructors.HTMLElement.prototype,
    validate: function(form) { return privateValidateForm(form); },
    owner: function(node) { return wrapNode(nativeFormOwner(privateElementRef(node))); },
    dispatch: function(target,event,source) { return applyDOMBrand(dispatchNodeEvent,target,[event,source]); },
    fire: function(target,type,bubbles,cancelable,composed,extra) { var event=privateEvent(type,userAgentEventPrototype,bubbles,cancelable,true,extra); event.composed=composed; return applyDOMBrand(dispatchNodeEvent,target,[event]); },
    trust: eventCore.initializeEventState,
    formEvent: function(form, kind, value) {
      formInterfaceRef(form, 'form');
      var creator = applyDOMBrand(gcWeakMapGet, formEventCreators, [form]);
      if (!creator) throw new formTypeError('Form creator unavailable');
      return applyDOMBrand(creator, undefined, [kind, value]);
    },
    pointer: function(trusted) { var event=privateEvent('click',pointerEventPrototype,true,true,trusted,{__proto__:null,button:0,buttons:0,clientX:0,clientY:0,screenX:0,screenY:0,detail:0,view:globalThis,ctrlKey:false,altKey:false,shiftKey:false,metaKey:false,pointerId:-1,pointerType:'',isPrimary:false,width:1,height:1,pressure:0,tangentialPressure:0,tiltX:0,tiltY:0,twist:0}); applyDOMBrand(gcWeakMapSet,mouseEvents,[event,true]); return event; },
    key: hostKey,
    hostEdit: function(target, details) {
      var ref = applyDOMBrand(gcWeakMapGet, formRefs, [target]);
      if (!hostFocusCurrent(target)) return 'rejected';
      var operation = details.operation, valueWrite = operation === 'insert' || operation === 'backward' || operation === 'forward';
      if (valueWrite) {
        var before = privateEvent('beforeinput',userAgentEventPrototype,true,true,true,{__proto__:null,data:operation === 'insert' ? details.text : null,inputType:details.inputType,isComposing:details.inputType === 'insertCompositionText'});
        if (!applyDOMBrand(dispatchNodeEvent,target,[before])) return 'rejected';
        // Author listeners can remove, disable, retarget, or change the control.
        if (!hostFocusCurrent(target)) return 'rejected';
      }
      var result = nativeHostFormEdit(ref,operation,details.text);
      if (result === 'edited') {
        applyDOMBrand(dispatchNodeEvent,target,[privateEvent('input',userAgentEventPrototype,true,false,true,{__proto__:null,data:operation === 'insert' ? details.text : null,inputType:details.inputType,isComposing:details.inputType === 'insertCompositionText'})]);
      }
      return result;
    },
    hostChange: function(target) { return applyDOMBrand(dispatchNodeEvent,target,[privateEvent('change',userAgentEventPrototype,true,false,true,null)]); },
    hostComposition: function(target,details) { return applyDOMBrand(dispatchNodeEvent,target,[privateEvent(details.phase,userAgentEventPrototype,true,false,true,{__proto__:null,data:details.text})]); },
    task: setTimeout,
    complete: function(operations) { if (formBindings) throw new TypeError('Form operations already installed'); nativeHostFormEdit=globalThis.__hostFormEdit; formBindings=operations; }
  };
  domRealmHooks = function(op, a, b, c, d) {
      switch (op) {
        case 'formPrivate': return formBindings.private(a,b,c);
        case 'formActivateRaw': var p=applyDOMBrand(formSplit,b,[',']); return formBindings.hostClick(wrapNode(nativeFormReflect(a)),+p[0],+p[1]);
        case 'formFocusRaw': {
          var focusRef = nativeFormReflect(a);
          if (b === 'true') return changeFocus(focusRef, undefined, true);
          return currentFocus() !== focusRef || changeFocus(null);
        }
        case 'focusPointer': return changeFocus(nativeControlGet(nativeFormReflect(a),'focus:pointer'));
        case 'focusKey': {
          var target = currentFocus() || focusBody(docRef) || docRef;
          if (!formBindings.key(wrapNode(target),b)) return false;
          var details = applyDOMBrand(formParse,undefined,[b]);
          if (details.down && details.key === 'Tab' && !details.alt && !details.ctrl && !details.meta) {
            changeFocus(nativeControlGet(currentFocus() || docRef,details.shift ? 'focus:previous' : 'focus:next'));
          }
          return true;
        }
        case 'formKeyRaw': return formBindings.key(wrapNode(nativeFormReflect(a)),b);
        case 'hostKeyRaw': return formBindings.key(wrapNode(nativeFormReflect(a)),b);
        case 'hostTextRaw': return formsDOM.hostEdit(wrapNode(nativeFormReflect(a)),applyDOMBrand(formParse,undefined,[b]));
        case 'hostChangeRaw': return formsDOM.hostChange(wrapNode(nativeFormReflect(a)));
        case 'hostCompositionRaw': return formsDOM.hostComposition(wrapNode(nativeFormReflect(a)),applyDOMBrand(formParse,undefined,[b]));
        case 'uaEvent': return dispatchUserAgentEvent(a, b, c);
        case 'wrap': return wrapNodeLocal(a);
        case 'owners': return setOwnerDocumentSnapshotLocal(a, b);
        case 'templateOwners': return rehomeTemplateOwnersLocal(a);
        case 'ceRecords': return ceRecords(a);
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
  // Last, once every DOM member exists: wrap the [CEReactions] members.
  installCustomElementReactions();
  if (domRegisterHooks) domRegisterHooks(domRealmHooks);
})();
