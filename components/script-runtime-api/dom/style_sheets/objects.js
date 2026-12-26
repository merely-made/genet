(function() {
  'use strict';
  var given = globalThis.__styleHandoff, dom = globalThis.__formsDOM, agent = globalThis.__agentTimers;
  delete globalThis.__styleHandoff;
  function take(name) {
    var native = globalThis[name];
    delete globalThis[name];
    return native;
  }
  var sheetList = take('__sheetList'), sheetOf = take('__sheetOf'), sheetOwner = take('__sheetOwner');
  var sheetFact = take('__sheetFact'), sheetEdit = take('__sheetEdit');
  var sheetHold = take('__sheetHold'), sheetRelease = take('__sheetRelease');
  var ruleFact = take('__ruleFact'), ruleEdit = take('__ruleEdit');
  var ruleInsert = take('__ruleInsert'), ruleDelete = take('__ruleDelete');

  var create = Object.create, define = Object.defineProperty, freeze = Object.freeze, parse = JSON.parse;
  var ownKeys = Object.getOwnPropertyNames, arrayValues = Array.prototype.values;
  var uncurry = Function.prototype.bind.bind(Function.prototype.call);
  var concat = uncurry(Array.prototype.concat), filter = uncurry(Array.prototype.filter);
  var indexOf = uncurry(Array.prototype.indexOf), join = uncurry(Array.prototype.join);
  var push = uncurry(Array.prototype.push), split = uncurry(String.prototype.split);
  var find = uncurry(WeakMap.prototype.get), store = uncurry(WeakMap.prototype.set);
  var Weak = WeakRef, deref = uncurry(WeakRef.prototype.deref);
  var register = uncurry(FinalizationRegistry.prototype.register);
  var reflect = create(null);
  ['defineProperty', 'deleteProperty', 'get', 'getOwnPropertyDescriptor', 'has', 'ownKeys', 'set']
    .forEach(function(name) { reflect[name] = Reflect[name]; });
  var states = agent.styleStates || (agent.styleStates = new WeakMap());
  var owned = agent.styleSheetOwners || (agent.styleSheetOwners = new WeakMap());
  var loose = agent.styleSheetsAlone || (agent.styleSheetsAlone = new WeakMap());
  var shadowLists = agent.styleSheetLists || (agent.styleSheetLists = new WeakMap());
  function put(map, key, value) { store(map, key, value); return value; }

  function kinds() {
    var set = create(null);
    for (var i = 0; i < arguments.length; i++) set[arguments[i]] = true;
    return set;
  }
  function remember(object, state) {
    state.object = object;
    return put(states, object, state);
  }
  function stateOf(object, expected) {
    var state = find(states, object);
    if (state === undefined || !expected[state.kind]) throw new TypeError('Illegal invocation');
    return state;
  }
  function illegal() { throw new TypeError('Illegal constructor'); }
  function needArguments(given, needed, name) {
    if (given.length < needed) {
      throw new TypeError(name + ' needs ' + needed + (needed > 1 ? ' arguments' : ' argument'));
    }
  }
  function textOrNothing(value) { return value === null ? '' : `${value}`; }

  function expose(Interface) {
    var prototype = Interface.prototype;
    ownKeys(prototype).forEach(function(name) {
      if (name !== 'constructor') define(prototype, name, { enumerable: true });
    });
    define(prototype, Symbol.toStringTag, { configurable: true, value: Interface.name });
    define(globalThis, Interface.name,
      { configurable: true, enumerable: false, writable: true, value: Interface });
  }
  function exposeList(Interface) {
    expose(Interface);
    define(Interface.prototype, Symbol.iterator, { configurable: true, writable: true, value: arrayValues });
  }
  function isIndex(key) {
    if (typeof key !== 'string') return false;
    var index = key >>> 0;
    return index !== 4294967295 && '' + index === key;
  }
  function indexed(target, length, item) {
    function holds(key) { return isIndex(key) && +key < length(); }
    return new Proxy(target, {
      get: function(target, key, receiver) {
        return holds(key) ? item(+key) : reflect.get(target, key, receiver);
      },
      has: function(target, key) { return holds(key) || reflect.has(target, key); },
      set: function(target, key, value, receiver) {
        return !holds(key) && reflect.set(target, key, value, receiver);
      },
      defineProperty: function(target, key, descriptor) {
        return !isIndex(key) && reflect.defineProperty(target, key, descriptor);
      },
      deleteProperty: function(target, key) {
        return !holds(key) && reflect.deleteProperty(target, key);
      },
      getOwnPropertyDescriptor: function(target, key) {
        return holds(key) ? { value: item(+key), writable: false, enumerable: true, configurable: true }
                          : reflect.getOwnPropertyDescriptor(target, key);
      },
      ownKeys: function(target) {
        var keys = [];
        for (var i = 0, count = length(); i < count; i++) push(keys, '' + i);
        return concat(keys, reflect.ownKeys(target));
      },
      preventExtensions: function() { return false; }
    });
  }

  var MEDIA_LIST = kinds('media-list');
  function mediaListOf(object) {
    var list = stateOf(object, MEDIA_LIST);
    return { queries: given.mediaQueries(list.read()), write: list.write };
  }
  class MediaList {
    constructor() { illegal(); }
    get length() { return mediaListOf(this).queries.length; }
    get mediaText() { return stateOf(this, MEDIA_LIST).read(); }
    set mediaText(text) { stateOf(this, MEDIA_LIST).write(textOrNothing(text)); }
    item(index) {
      var queries = mediaListOf(this).queries;
      needArguments(arguments, 1, 'item');
      index = index >>> 0;
      return index < queries.length ? queries[index] : null;
    }
    appendMedium(medium) {
      var list = mediaListOf(this);
      needArguments(arguments, 1, 'appendMedium');
      var added = given.mediaQueries(`${medium}`);
      if (added.length !== 1 || indexOf(list.queries, added[0]) >= 0) return;
      list.write(join(concat(list.queries, added), ', '));
    }
    deleteMedium(medium) {
      var list = mediaListOf(this);
      needArguments(arguments, 1, 'deleteMedium');
      var unwanted = given.mediaQueries(`${medium}`);
      if (unwanted.length !== 1) return;
      var kept = filter(list.queries, function(query) { return query !== unwanted[0]; });
      if (kept.length === list.queries.length) {
        throw new DOMException('The list has no such media query', 'NotFoundError');
      }
      list.write(join(kept, ', '));
    }
    toString() { return stateOf(this, MEDIA_LIST).read(); }
  }
  exposeList(MediaList);
  function makeMediaList(read, write) {
    function queries() { return given.mediaQueries(read()); }
    var list = indexed(create(MediaList.prototype), function() { return queries().length; },
      function(index) { return queries()[index]; });
    return remember(list, { kind: 'media-list', read: read, write: write }).object;
  }

  var SHEET = kinds('sheet');
  function ask(sheet, fact) { return sheetFact(dom.nodeRef(sheet.home), sheet.key, fact); }
  function tell(sheet, fact, value) { sheetEdit(dom.nodeRef(sheet.home), sheet.key, fact, value); }
  function mediaOf(sheet) {
    if (sheet.importRule) return ruleMedia(sheet.importRule);
    return sheet.media || (sheet.media = makeMediaList(
      function() { return ask(sheet, 'media') || ''; },
      function(text) { tell(sheet, 'media', text); }));
  }
  class StyleSheet {
    constructor() { illegal(); }
    get type() { stateOf(this, SHEET); return 'text/css'; }
    get href() { return ask(stateOf(this, SHEET), 'href'); }
    get ownerNode() { return ownerOf(stateOf(this, SHEET)); }
    get parentStyleSheet() {
      var importRule = stateOf(this, SHEET).importRule;
      return importRule && sheetAround(importRule);
    }
    get title() { return ask(stateOf(this, SHEET), 'title'); }
    get media() { return mediaOf(stateOf(this, SHEET)); }
    set media(text) { mediaOf(stateOf(this, SHEET)).mediaText = text; }
    get disabled() { return ask(stateOf(this, SHEET), 'disabled') !== null; }
    set disabled(value) { tell(stateOf(this, SHEET), 'disabled', value ? 'true' : ''); }
  }
  expose(StyleSheet);

  class CSSStyleSheet extends StyleSheet {
    constructor() { illegal(); }
    get ownerRule() {
      var importRule = stateOf(this, SHEET).importRule;
      return importRule && importRule.object;
    }
    get cssRules() { return stateOf(this, SHEET).list.object; }
    get rules() { return stateOf(this, SHEET).list.object; }
    insertRule(rule, index = 0) {
      var list = stateOf(this, SHEET).list;
      needArguments(arguments, 1, 'insertRule');
      return insertInto(list, `${rule}`, index >>> 0);
    }
    deleteRule(index) {
      var list = stateOf(this, SHEET).list;
      needArguments(arguments, 1, 'deleteRule');
      deleteFrom(list, index >>> 0);
    }
    addRule(selector = 'undefined', style = 'undefined', index = undefined) {
      var list = stateOf(this, SHEET).list;
      selector = `${selector}`;
      style = `${style}`;
      insertInto(list, selector + ' { ' + (style && style + ' ') + '}',
        index === undefined ? lengthOf(list) : index >>> 0);
      return -1;
    }
    removeRule(index = 0) { deleteFrom(stateOf(this, SHEET).list, index >>> 0); }
    replace(text) {
      try {
        stateOf(this, SHEET);
        needArguments(arguments, 1, 'replace');
        text = `${text}`;
        refuseReplacing();
      } catch (error) {
        return Promise.reject(error);
      }
    }
    replaceSync(text) {
      stateOf(this, SHEET);
      needArguments(arguments, 1, 'replaceSync');
      text = `${text}`;
      refuseReplacing();
    }
  }
  expose(CSSStyleSheet);
  function refuseReplacing() {
    throw new DOMException('Only the rules of constructed style sheets can be replaced', 'NotAllowedError');
  }

  var released = new FinalizationRegistry(function(held) {
    var home = deref(held.home);
    if (home) sheetRelease(dom.nodeRef(home), held.key);
  });
  function releaseWith(object, home, key) {
    register(released, object, { home: new Weak(home), key: key });
  }
  function makeSheet(home, key, importRule) {
    var sheet = { kind: 'sheet', home: home, key: key, importRule: importRule, media: null, list: null,
      object: null };
    remember(create(CSSStyleSheet.prototype), sheet);
    sheet.list = shown(makeList(shapes, home, key, '', sheet, null));
    sheetHold(dom.nodeRef(home), key);
    releaseWith(sheet.object, home, key);
    return sheet;
  }
  function ownerOf(sheet) { return dom.wrap(sheetOwner(dom.nodeRef(sheet.home), sheet.key)); }
  function sheetOwnedBy(node, home, key) {
    var sheet = find(owned, node);
    if (sheet === undefined || sheet.key !== key || sheet.home !== home) {
      sheet = put(owned, node, makeSheet(home, key, null));
    }
    return sheet.object;
  }
  function sheetNamed(home, key) {
    var owner = ownerOf({ home: home, key: key });
    if (owner !== null) return sheetOwnedBy(owner, home, key);
    var sheets = find(loose, home) || put(loose, home, create(null));
    return (sheets[key] || (sheets[key] = makeSheet(home, key, null))).object;
  }
  function sheetFrom(node) {
    var key = sheetOf(dom.nodeRef(node));
    return key === null ? null : sheetOwnedBy(node, given.ownerDocument(node), key);
  }

  var SHEET_LIST = kinds('sheet-list');
  class StyleSheetList {
    constructor() { illegal(); }
    get length() { return stateOf(this, SHEET_LIST).keys().length; }
    item(index) {
      var list = stateOf(this, SHEET_LIST), keys = list.keys();
      needArguments(arguments, 1, 'item');
      index = index >>> 0;
      return index < keys.length ? sheetNamed(list.home, keys[index]) : null;
    }
  }
  exposeList(StyleSheetList);
  function makeSheetList(root, home) {
    function keys() {
      var present = sheetList(dom.nodeRef(root));
      return present ? split(present, ' ') : [];
    }
    var list = indexed(create(StyleSheetList.prototype), function() { return keys().length; },
      function(index) { return sheetNamed(home, keys()[index]); });
    return remember(list, { kind: 'sheet-list', home: home, keys: keys }).object;
  }
  given.defineDocumentCollection('styleSheets', function(doc) { return makeSheetList(doc, doc); });
  if (globalThis.ShadowRoot) {
    define(ShadowRoot.prototype, 'styleSheets', Object.getOwnPropertyDescriptor({
      get styleSheets() {
        dom.nodeRef(this);
        return find(shadowLists, this) ||
          put(shadowLists, this, makeSheetList(this, given.ownerDocument(this)));
      }
    }, 'styleSheets'));
  }

  var linkStyle = Object.getOwnPropertyDescriptors({
    get sheet() { return sheetFrom(this); },
    get disabled() {
      var sheet = sheetFrom(this);
      return sheet !== null && sheet.disabled;
    },
    set disabled(value) {
      var sheet = sheetFrom(this);
      if (sheet !== null) sheet.disabled = value;
    }
  });
  ['HTMLStyleElement', 'SVGStyleElement', 'HTMLLinkElement', 'ProcessingInstruction'].forEach(function(name, i) {
    var prototype = globalThis[name] && globalThis[name].prototype;
    if (!prototype) return;
    define(prototype, 'sheet', linkStyle.sheet);
    if (i < 2) define(prototype, 'disabled', linkStyle.disabled);
  });
