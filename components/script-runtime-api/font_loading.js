// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// CSS Font Loading: FontFace, FontFaceSet and `document.fonts`.
//
// A document's set holds its CSS-connected faces, read from the `@font-face`
// rules of `document.styleSheets`, then the faces script added. The hosts
// fetch a document's CSS fonts before its load event, so a CSS-connected face
// is `loaded`; a host-reported load state replaces that assumption when a
// host seam exists. A script face built from bytes is `loaded` but does not
// reach rendering yet; one built from a URL fails its load with a NetworkError,
// since no fetch path exists for it. `ready` settles once the document is
// complete and no face in the set is loading.
(function() {
  var fApply = Reflect.apply, fDefine = Object.defineProperty, fString = String;
  var FPromise = Promise, FTypeError = TypeError;
  var faceState = new WeakMap(), setState = new WeakMap(), cssFaces = new WeakMap();
  var stateFaces = new WeakMap();
  var DESCRIPTORS = {
    style: 'normal', weight: 'normal', stretch: 'normal', unicodeRange: 'U+0-10FFFF',
    featureSettings: 'normal', variationSettings: 'normal', display: 'auto',
    ascentOverride: 'normal', descentOverride: 'normal', lineGapOverride: 'normal'
  };
  var CSS_NAMES = {
    style: 'font-style', weight: 'font-weight', stretch: 'font-stretch', unicodeRange: 'unicode-range',
    featureSettings: 'font-feature-settings', variationSettings: 'font-variation-settings',
    display: 'font-display', ascentOverride: 'ascent-override', descentOverride: 'descent-override',
    lineGapOverride: 'line-gap-override'
  };

  function internal(map, object, name) {
    var state = object !== null && typeof object === 'object' ? map.get(object) : undefined;
    if (!state) throw new FTypeError("'" + name + "' called on an object that is not a valid instance.");
    return state;
  }
  function deferred() {
    var d = {};
    d.promise = new FPromise(function(resolve, reject) { d.resolve = resolve; d.reject = reject; });
    // An unobserved rejection is not an error report.
    d.promise.catch(function() {});
    return d;
  }
  function unquote(family) {
    family = fString(family).trim();
    var q = family.charAt(0);
    if ((q === '"' || q === "'") && family.charAt(family.length - 1) === q) family = family.slice(1, -1);
    return family;
  }
  function isBinary(source) {
    return source instanceof ArrayBuffer || ArrayBuffer.isView(source);
  }

  function makeFace(face, family, source, descriptors, cssRule) {
    var state = {
      family: unquote(family), status: 'unloaded', loaded: deferred(), source: source,
      cssRule: cssRule || null, sets: []
    };
    descriptors = descriptors || {};
    for (var key in DESCRIPTORS) {
      state[key] = descriptors[key] !== undefined ? fString(descriptors[key]) : DESCRIPTORS[key];
    }
    faceState.set(face, state);
    stateFaces.set(state, face);
    if (cssRule || isBinary(source)) settle(state, 'loaded');
    return face;
  }
  function settle(state, status, error) {
    state.status = status;
    if (status === 'loaded') state.loaded.resolve(faceOf(state));
    if (status === 'error') state.loaded.reject(error);
    for (var i = 0; i < state.sets.length; i++) updateSet(state.sets[i]);
  }
  function faceOf(state) { return stateFaces.get(state); }

  function FontFace(family, source, descriptors) {
    if (!new.target) throw new FTypeError("Failed to construct 'FontFace': Please use the 'new' operator.");
    makeFace(this, family, isBinary(source) ? source : fString(source), descriptors, null);
  }
  ['family'].concat(Object.keys(DESCRIPTORS)).forEach(function(name) {
    fDefine(FontFace.prototype, name, {
      configurable: true, enumerable: true,
      get: function() { return internal(faceState, this, name)[name]; },
      set: function(v) { internal(faceState, this, name)[name] = name === 'family' ? unquote(v) : fString(v); }
    });
  });
  fDefine(FontFace.prototype, 'status', { configurable: true, enumerable: true,
    get: function() { return internal(faceState, this, 'status').status; } });
  fDefine(FontFace.prototype, 'loaded', { configurable: true, enumerable: true,
    get: function() { return internal(faceState, this, 'loaded').loaded.promise; } });
  FontFace.prototype.load = function() {
    var state = internal(faceState, this, 'load');
    if (state.status === 'unloaded') {
      settle(state, 'loading');
      var failure = new DOMException('No fetch path for a FontFace URL source.', 'NetworkError');
      FPromise.resolve().then(function() { settle(state, 'error', failure); });
    }
    return state.loaded.promise;
  };

  // The CSS-connected faces of a document, one stable FontFace per rule.
  function collectRules(rules, out) {
    for (var i = 0; rules && i < rules.length; i++) {
      var rule = rules[i];
      if (typeof CSSFontFaceRule === 'function' && rule instanceof CSSFontFaceRule) out.push(rule);
      else if (rule && rule.cssRules) collectRules(rule.cssRules, out);
    }
  }
  function cssConnected(doc) {
    var rules = [], faces = [];
    var sheets = doc.styleSheets;
    for (var i = 0; sheets && i < sheets.length; i++) {
      var list = null;
      try { list = sheets[i].cssRules; } catch (ex) { list = null; }
      collectRules(list, rules);
    }
    for (var j = 0; j < rules.length; j++) {
      var face = cssFaces.get(rules[j]);
      if (!face) {
        var style = rules[j].style, descriptors = {};
        for (var key in CSS_NAMES) {
          var value = style && style.getPropertyValue(CSS_NAMES[key]);
          if (value) descriptors[key] = value;
        }
        face = Object.create(FontFace.prototype);
        makeFace(face, style ? style.getPropertyValue('font-family') : '', '', descriptors, rules[j]);
        cssFaces.set(rules[j], face);
      }
      faces.push(face);
    }
    return faces;
  }

  function FontFaceSet() { throw new FTypeError('Illegal constructor'); }
  FontFaceSet.prototype = Object.create(EventTarget.prototype);
  FontFaceSet.prototype.constructor = FontFaceSet;
  function members(set) {
    var state = internal(setState, set, 'FontFaceSet');
    return cssConnected(state.document).concat(state.added);
  }
  function documentComplete(doc) { return doc.readyState === 'complete'; }
  function loading(set) {
    var faces = members(set);
    for (var i = 0; i < faces.length; i++) if (faceState.get(faces[i]).status === 'loading') return true;
    return false;
  }
  function updateSet(set) {
    var state = setState.get(set);
    if (!state) return;
    if (!documentComplete(state.document) || loading(set)) {
      if (state.ready.settled) state.ready = deferred();
      return;
    }
    if (!state.ready.settled) { state.ready.settled = true; state.ready.resolve(set); }
  }
  function fontsFor(doc) {
    var set = Object.create(FontFaceSet.prototype);
    setState.set(set, { document: doc, added: [], ready: deferred() });
    if (!documentComplete(doc)) {
      var view = doc.defaultView || globalThis;
      view.addEventListener('load', function() { updateSet(set); });
    }
    return set;
  }
  fDefine(FontFaceSet.prototype, 'size', { configurable: true, enumerable: true,
    get: function() { return members(this).length; } });
  fDefine(FontFaceSet.prototype, 'status', { configurable: true, enumerable: true,
    get: function() { return loading(this) ? 'loading' : 'loaded'; } });
  fDefine(FontFaceSet.prototype, 'ready', { configurable: true, enumerable: true,
    get: function() { updateSet(this); return internal(setState, this, 'ready').ready.promise; } });
  FontFaceSet.prototype.add = function(face) {
    var state = internal(setState, this, 'add'), fs = internal(faceState, face, 'add');
    if (fs.cssRule) throw new DOMException('A CSS-connected FontFace cannot be added.', 'InvalidModificationError');
    if (state.added.indexOf(face) < 0) { state.added.push(face); fs.sets.push(this); updateSet(this); }
    return this;
  };
  FontFaceSet.prototype['delete'] = function(face) {
    var state = internal(setState, this, 'delete'), fs = internal(faceState, face, 'delete');
    var i = state.added.indexOf(face);
    if (fs.cssRule || i < 0) return false;
    state.added.splice(i, 1);
    fs.sets.splice(fs.sets.indexOf(this), 1);
    updateSet(this);
    return true;
  };
  FontFaceSet.prototype.clear = function() {
    var state = internal(setState, this, 'clear');
    while (state.added.length) this['delete'](state.added[0]);
  };
  FontFaceSet.prototype.has = function(face) { return members(this).indexOf(face) >= 0; };
  FontFaceSet.prototype.forEach = function(callback, thisArg) {
    var faces = members(this);
    for (var i = 0; i < faces.length; i++) fApply(callback, thisArg, [faces[i], faces[i], this]);
  };
  FontFaceSet.prototype.values = function() { return members(this)[Symbol.iterator](); };
  FontFaceSet.prototype.keys = FontFaceSet.prototype.values;
  FontFaceSet.prototype[Symbol.iterator] = FontFaceSet.prototype.values;
  FontFaceSet.prototype.entries = function() {
    return members(this).map(function(f) { return [f, f]; })[Symbol.iterator]();
  };

  // The family list of a CSS `font` shorthand: what follows the size and any
  // line height. A value without a size is a SyntaxError, as the spec asks.
  function families(font) {
    var match = /(?:^|\s)[+-]?(?:\d+\.?\d*|\.\d+)(?:[a-z]+|%)(?:\s*\/\s*\S+)?\s+(.+)$/i.exec(fString(font));
    if (!match) throw new DOMException("Could not parse '" + font + "' as a font.", 'SyntaxError');
    return match[1].split(',').map(function(f) { return unquote(f).toLowerCase(); });
  }
  function matching(set, font) {
    var wanted = families(font), out = [], faces = members(set);
    for (var i = 0; i < faces.length; i++) {
      if (wanted.indexOf(faceState.get(faces[i]).family.toLowerCase()) >= 0) out.push(faces[i]);
    }
    return out;
  }
  FontFaceSet.prototype.check = function(font) {
    internal(setState, this, 'check');
    var faces = matching(this, font);
    for (var i = 0; i < faces.length; i++) if (faceState.get(faces[i]).status !== 'loaded') return false;
    return true;
  };
  FontFaceSet.prototype.load = function(font) {
    internal(setState, this, 'load');
    var faces;
    try { faces = matching(this, font); } catch (ex) { return FPromise.reject(ex); }
    return FPromise.all(faces.map(function(f) { return f.load(); }));
  };

  var fontSets = new WeakMap();
  fDefine(Document.prototype, 'fonts', { configurable: true, enumerable: true, get: function() {
    var set = fontSets.get(this);
    if (!set) { set = fontsFor(this); fontSets.set(this, set); }
    return set;
  } });
  globalThis.FontFace = FontFace;
  globalThis.FontFaceSet = FontFaceSet;
})();
