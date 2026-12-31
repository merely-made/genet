
  var TOKEN_GAPS = /[\t\n\f\r ]+/, TOKEN_GAP = /[\t\n\f\r ]/;
  var LINK_TYPES = ['noopener', 'noreferrer', 'opener'];
  var KNOWN_TOKENS = {
    __proto__: null,
    a: { __proto__: null, rel: LINK_TYPES },
    area: { __proto__: null, rel: LINK_TYPES },
    form: { __proto__: null, rel: LINK_TYPES },
    link: { __proto__: null, rel: ['alternate', 'stylesheet'], blocking: [] },
    script: { __proto__: null, blocking: [] },
    style: { __proto__: null, blocking: [] },
    iframe: { __proto__: null, sandbox: ['allow-downloads', 'allow-forms', 'allow-modals', 'allow-pointer-lock',
      'allow-popups', 'allow-popups-to-escape-sandbox', 'allow-presentation', 'allow-same-origin', 'allow-scripts',
      'allow-top-navigation', 'allow-top-navigation-by-user-activation',
      'allow-top-navigation-to-custom-protocols'] }
  };
  var tokenStates = new WeakMap(), tokenListsOf = once(function() { return { __proto__: null }; });

  function tokenState(list) {
    var state = get(tokenStates, list);
    if (!state) throw new TypeError('Illegal invocation');
    return state;
  }
  function tokensOf(state) {
    var source = attributeOf(refOf(state.element), '', state.name);
    if (source !== state.source) {
      state.source = source;
      state.tokens = source === null ? [] : source.split(TOKEN_GAPS).filter(function(token, at, all) {
        return token !== '' && all.indexOf(token) === at;
      });
    }
    return state.tokens;
  }
  function writeTokens(state, tokens) {
    if (state.source === null && !tokens.length) return;
    kit.setAttribute(state.element, state.name, tokens.join(' '));
  }
  function givenTokens(values) {
    var tokens = [];
    for (var i = 0; i < values.length; i++) tokens.push(text(values[i]));
    if (tokens.indexOf('') >= 0) throw new DOMException('A token must not be empty', 'SyntaxError');
    tokens.forEach(function(token) {
      if (TOKEN_GAP.test(token)) {
        throw new DOMException("The token '" + token + "' contains white space", 'InvalidCharacterError');
      }
    });
    return tokens;
  }

  defineClass('DOMTokenList');
  define('DOMTokenList', {
    get length() { return tokensOf(tokenState(this)).length; },
    get value() {
      var state = tokenState(this);
      return attributeOf(refOf(state.element), '', state.name) || '';
    },
    set value(value) {
      var state = tokenState(this);
      kit.setAttribute(state.element, state.name, text(value));
    },
    item(index) {
      need(1, arguments.length, 'item');
      var token = tokensOf(tokenState(this))[index >>> 0];
      return token === undefined ? null : token;
    },
    contains(token) {
      need(1, arguments.length, 'contains');
      return tokensOf(tokenState(this)).indexOf(text(token)) >= 0;
    },
    add() {
      var state = tokenState(this), given = givenTokens(arguments), tokens = tokensOf(state).slice();
      given.forEach(function(token) { if (tokens.indexOf(token) < 0) tokens.push(token); });
      writeTokens(state, tokens);
    },
    remove() {
      var state = tokenState(this), given = givenTokens(arguments);
      writeTokens(state, tokensOf(state).filter(function(token) { return given.indexOf(token) < 0; }));
    },
    toggle(token) {
      need(1, arguments.length, 'toggle');
      var state = tokenState(this), force = arguments[1];
      token = givenTokens([token])[0];
      var tokens = tokensOf(state).slice(), at = tokens.indexOf(token);
      if (at >= 0 ? force !== undefined && force : force !== undefined && !force) return at >= 0;
      if (at >= 0) tokens.splice(at, 1);
      else tokens.push(token);
      writeTokens(state, tokens);
      return at < 0;
    },
    replace(token, newToken) {
      need(2, arguments.length, 'replace');
      var state = tokenState(this), given = givenTokens([token, newToken]), tokens = tokensOf(state);
      if (tokens.indexOf(given[0]) < 0) return false;
      var isPlaced = false;
      writeTokens(state, tokens.map(function(old) {
        if (given.indexOf(old) < 0) return old;
        if (isPlaced) return '';
        isPlaced = true;
        return given[1];
      }).filter(Boolean));
      return true;
    },
    supports(token) {
      need(1, arguments.length, 'supports');
      var state = tokenState(this), known = KNOWN_TOKENS[nameOf(refOf(state.element))];
      token = text(token);
      known = known && known[state.name];
      if (!known) throw new TypeError("The attribute '" + state.name + "' has no list of supported tokens");
      return known.indexOf(token.toLowerCase()) >= 0;
    },
    toString() { return this.value; }
  });
  ['entries', 'forEach', 'keys', 'values'].forEach(function(name) {
    Object.defineProperty(DOMTokenList.prototype, name, {
      value: Array.prototype[name], writable: true, configurable: true, enumerable: true
    });
  });
  Object.defineProperty(DOMTokenList.prototype, Symbol.iterator, {
    value: Array.prototype.values, writable: true, configurable: true
  });

  function tokenAt(list, key) {
    return kit.isArrayIndex(key) ? tokensOf(tokenState(list))[key >>> 0] : undefined;
  }
  kit.tokenLists.make = function(element, name) {
    nodeRef(element);
    var lists = tokenListsOf(element), list = lists[name];
    if (list) return list;
    list = new Proxy(Object.create(DOMTokenList.prototype), {
      get: function(target, key, receiver) {
        return kit.isArrayIndex(key) ? tokenAt(list, key) : Reflect.get(target, key, receiver);
      },
      has: function(target, key) { return tokenAt(list, key) !== undefined || Reflect.has(target, key); },
      set: function(target, key, value, receiver) {
        return !kit.isArrayIndex(key) && Reflect.set(target, key, value, receiver);
      },
      defineProperty: function(target, key, descriptor) {
        return !kit.isArrayIndex(key) && Reflect.defineProperty(target, key, descriptor);
      },
      deleteProperty: function(target, key) {
        return tokenAt(list, key) === undefined && Reflect.deleteProperty(target, key);
      },
      ownKeys: function(target) {
        return Object.keys(tokensOf(tokenState(list))).concat(Reflect.ownKeys(target));
      },
      getOwnPropertyDescriptor: function(target, key) {
        var token = tokenAt(list, key);
        if (token === undefined) return Reflect.getOwnPropertyDescriptor(target, key);
        return { value: token, writable: false, enumerable: true, configurable: true };
      },
      preventExtensions: function() { return false; }
    });
    set(tokenStates, list, { element: element, name: name, source: null, tokens: [] });
    return lists[name] = list;
  };
