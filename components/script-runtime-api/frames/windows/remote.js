(function() {
  'use strict';
  var wire = __scSerialize, read = __scDeserialize, send = __remoteReply;
  var normalize = __frameNormalize, events = __eventCore, queue = __queueTask;
  var eventTask = __agentTimers.eventTask, source = __remoteSource;
  var globals = globalThis, Fault = DOMException, define = Object.defineProperty;
  var navigateOpener = __navigateOpener;
  delete globals.__navigateOpener;
  delete globals.__remoteReply;
  delete globals.__remoteSource;

  function pack(message, options, transfer) {
    if (transfer === undefined && options && typeof options === 'object') transfer = options.transfer;
    return wire(message, transfer, true);
  }

  function denied() {
    throw new Fault('Cross-origin window access is denied', 'SecurityError');
  }

  var create = Object.create, parse = JSON.parse, trees = create(null);
  function update(route, encoded) {
    var tree = trees[route] || (trees[route] = { views: create(null) });
    var rows = parse(encoded), nodes = create(null);
    for (var i = 0; i < rows.length; i++) {
      var row = rows[i], key = row[0], parent = row[1];
      var node = nodes[key] = { key: key, parent: parent, name: row[2], children: [] };
      if (parent !== null) {
        var list = nodes[parent].children;
        list[list.length] = node;
      }
    }
    tree.nodes = nodes;
    tree.root = rows.length ? rows[0][0] : null;
  }
  function retire(route) {
    var tree = trees[route];
    if (!tree) return;
    tree.nodes = create(null);
    tree.views = create(null);
    delete tree.window;
    delete trees[route];
  }
  function at(route, id) {
    var tree = trees[route];
    if (id === tree.root) return tree.window;
    return tree.views[id] || (tree.views[id] = makeView(route, id));
  }
  function child(route, id, key) {
    var tree = trees[route], node = tree && tree.nodes[id];
    if (!node || typeof key !== 'string') return null;
    var list = node.children;
    if (key === String(+key) && +key >= 0 && +key < 4294967295 && +key % 1 === 0)
      return +key < list.length ? at(route, list[+key].key) : null;
    for (var i = 0; i < list.length; i++) {
      if (key && key === list[i].name) return at(route, list[i].key);
    }
    return null;
  }
  function makeView(route, id) {
    var tree = trees[route];
    function issue(verb, value, origin) {
      if (!tree.nodes[id]) return;
      if (route === '' && id === tree.root && tree.connected) send(verb, value, origin);
      else send('frame', route, id, verb, value, origin);
    }
    var target = create(null);
    var address = create(null);
    define(address, 'href', { configurable: true, set: function(value) { issue('navigate', String(value)); } });
    define(address, 'replace', { configurable: true, value: function replace(value) {
      issue('replace', String(value));
    } });
    var location = new Proxy(address, {
      get: function(obj, key) {
        if (key === 'then' || typeof key === 'symbol') return undefined;
        if (key === 'replace') return obj.replace;
        return denied();
      },
      set: function(obj, key, value) {
        if (key !== 'href') return denied();
        obj.href = value;
        return true;
      },
      defineProperty: denied, deleteProperty: denied, setPrototypeOf: denied,
      preventExtensions: denied
    });
    define(target, 'closed', { get: function() { return !tree.nodes[id]; } });
    define(target, 'length', { get: function() { return tree.nodes[id] ? tree.nodes[id].children.length : 0; } });
    target.opener = null;
    target.postMessage = function postMessage(message, options, transfer) {
      var origin = normalize(options);
      issue('post', pack(message, options, transfer), origin);
    };
    target.close = function close() { issue('close'); };
    target.focus = function focus() { issue('focus'); };
    target.blur = function blur() { issue('blur'); };
    target.location = location;
    var view = new Proxy(target, {
      get: function(obj, key) {
        if (key === 'then' || typeof key === 'symbol') return undefined;
        if (route === '' && id === tree.root && tree.nodes[id]) send('access', key);
        if (key in obj) return obj[key];
        var nested = child(route, id, key);
        if (nested) return nested;
        return denied();
      },
      set: function(obj, key, value) {
        if (key !== 'location') return denied();
        if (route === '' && id === tree.root && tree.nodes[id]) send('access', key);
        issue('navigate', String(value));
        return true;
      },
      defineProperty: denied, deleteProperty: denied, setPrototypeOf: denied,
      preventExtensions: denied
    });
    target.self = target.window = target.frames = view;
    define(target, 'top', { get: function() { return tree.nodes[id] ? tree.window : null; } });
    define(target, 'parent', { get: function() {
      var node = tree.nodes[id];
      return !node ? null : node.parent === null ? view : at(route, node.parent);
    } });
    return view;
  }

  var openerView;
  define(globals, '__remoteWire', { configurable: true, value: pack });
  define(globals, '__remoteEvent', { configurable: true, value: function(kind, key, origin, data) {
    if (kind === 'mount') { send('mount'); return; }
    if (kind === 'navigate') { navigateOpener(key, origin, data); return; }
    if (kind === 'retire') { retire(key); return; }
    if (kind === 'disconnect') {
      retire('');
      openerView = null;
      return;
    }
    if (kind === 'tree') { update(key, origin); return; }
    if (kind === 'child') {
      if (!trees[key]) return null;
      trees[key].window = data;
      return child(key, trees[key].root, origin);
    }
    if (kind === 'connect') {
      update('', origin);
      trees[''].connected = true;
      openerView = trees[''].window = makeView('', trees[''].root);
      define(globals, 'opener', {
        enumerable: true, configurable: true,
        get: function() { return openerView; },
        set: function(value) {
          if (value === null) { openerView = null; send('disown'); }
          else define(globals, 'opener', { value: value, configurable: true, writable: true, enumerable: true });
        }
      });
      return;
    }
    var sender;
    if (kind === 'frameMessage') {
      update(key, arguments[5]);
      var tree = trees[key];
      if (!tree.window) tree.window = key === '' ? makeView(key, tree.root) : source(key);
      sender = at(key, +arguments[4]);
    } else sender = key === '' ? openerView : source(key);
    if (!sender) return;
    queue(function() { eventTask(function() {
      var payload, options = { __proto__: null, origin: origin, source: sender };
      try { payload = read(data); } catch (err) {
        events.fire(globals, 'MessageEvent', 'messageerror', options);
        return;
      }
      var event = events.make('MessageEvent', 'message', options);
      events.find(event).data = payload;
      events.dispatch(globals, undefined, event, '', false);
    }); });
  } });
})();
