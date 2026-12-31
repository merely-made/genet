(function() {
  'use strict';
  var idl = globalThis.__webIdl, core = globalThis.__eventCore, apply = Reflect.apply;
  var define = Object.defineProperty, describe = Object.getOwnPropertyDescriptor, create = Object.create;
  var records = new WeakMap();

  function brand(object, Interface) {
    var record = idl.isObject(object) ? records.get(object) : undefined;
    if (!record || record.Interface !== Interface) idl.misused();
    return record;
  }
  function single(Interface) {
    var object = create(Interface.prototype);
    records.set(object, { Interface: Interface, handlers: create(null) });
    return object;
  }
  function handlers(Interface, kinds) {
    kinds.forEach(function(kind) {
      var name = 'on' + kind;
      function run(event) {
        var handler = records.get(this).handlers[kind];
        if (typeof handler === 'function' && apply(handler, this, [event]) === false) event.preventDefault();
      }
      define(Interface.prototype, name, describe({
        get [name]() { return brand(this, Interface).handlers[kind] || null; },
        set [name](value) {
          var own = brand(this, Interface).handlers, before = own[kind] || null;
          own[kind] = value = idl.isObject(value) ? value : null;
          if (before === null && value !== null) core.add(this, undefined, kind, run, false);
          if (before !== null && value === null) core.remove(this, undefined, kind, run, false);
        }
      }, name));
    });
  }
  function replaceable(name, read) {
    define(globalThis, name, {
      configurable: true, enumerable: true,
      get: describe({ get [name]() { return read(); } }, name).get,
      set: describe({ set [name](value) {
        define(globalThis, name, { value: value, configurable: true, enumerable: true, writable: true });
      } }, name).set
    });
  }
  function readOnly(name, read) {
    define(globalThis, name, {
      configurable: true, enumerable: true, get: describe({ get [name]() { return read(); } }, name).get
    });
  }
  function add(members) {
    Object.keys(members).forEach(function(name) { define(globalThis, name, describe(members, name)); });
  }
  function always(value) { return function() { return value; }; }

  ['innerWidth', 'innerHeight', 'outerWidth', 'outerHeight', 'devicePixelRatio', 'scrollX', 'scrollY',
    'pageXOffset', 'pageYOffset'].forEach(function(name) {
    replaceable(name, describe(globalThis, name).get);
  });
  ['screenX', 'screenY', 'screenLeft', 'screenTop'].forEach(function(name) { replaceable(name, always(0)); });
  replaceable('clientInformation', always(navigator));

  class BarProp {
    constructor() { idl.illegal(); }
    get visible() { brand(this, BarProp); return globalThis.closed !== true && core.windowBarsVisible(); }
  }
  idl.expose(BarProp);
  ['locationbar', 'menubar', 'personalbar', 'scrollbars', 'statusbar', 'toolbar'].forEach(function(name) {
    replaceable(name, always(single(BarProp)));
  });

  class External {
    constructor() { idl.illegal(); }
    AddSearchProvider() { brand(this, External); }
    IsSearchProviderInstalled() { brand(this, External); }
  }
  idl.expose(External);
  replaceable('external', always(single(External)));

  var viewport = globalThis;
  class VisualViewport extends EventTarget {
    constructor() { idl.illegal(); }
    get offsetLeft() { brand(this, VisualViewport); return 0; }
    get offsetTop() { brand(this, VisualViewport); return 0; }
    get pageLeft() { brand(this, VisualViewport); return sizes.scrollX(); }
    get pageTop() { brand(this, VisualViewport); return sizes.scrollY(); }
    get width() { brand(this, VisualViewport); return sizes.innerWidth(); }
    get height() { brand(this, VisualViewport); return sizes.innerHeight(); }
    get scale() { brand(this, VisualViewport); return 1; }
  }
  var sizes = create(null);
  ['scrollX', 'scrollY', 'innerWidth', 'innerHeight'].forEach(function(name) {
    sizes[name] = describe(viewport, name).get;
  });
  handlers(VisualViewport, ['resize', 'scroll', 'scrollend']);
  idl.expose(VisualViewport);
  replaceable('visualViewport', always(single(VisualViewport)));

  class ScreenOrientation extends EventTarget {
    constructor() { idl.illegal(); }
    get type() {
      brand(this, ScreenOrientation);
      return screen.width >= screen.height ? 'landscape-primary' : 'portrait-primary';
    }
    get angle() { brand(this, ScreenOrientation); return 0; }
    lock() {
      var self = this, given = arguments;
      return new Promise(function(resolve, reject) {
        brand(self, ScreenOrientation);
        idl.needArguments(given, 1, 'lock');
        reject(new DOMException('This screen cannot be locked', 'NotSupportedError'));
      });
    }
    unlock() { brand(this, ScreenOrientation); }
  }
  handlers(ScreenOrientation, ['change']);
  idl.expose(ScreenOrientation);
  var orientation = single(ScreenOrientation), screen = globalThis.screen;
  define(Screen.prototype, 'orientation', describe({ get orientation() {
    if (this !== screen) idl.misused();
    return orientation;
  } }, 'orientation'));

  var status = '';
  define(globalThis, 'status', describe({
    get status() { return status; },
    set status(value) { status = idl.text(value); }
  }, 'status'));
  readOnly('originAgentCluster', always(false));

  add({
    alert(message) { if (arguments.length) idl.text(message); },
    confirm(message = '') { idl.text(message); return false; },
    prompt(message = '', value = '') { idl.text(message); idl.text(value); return null; },
    print() {},
    stop() {},
    focus() {},
    blur() {},
    close() {},
    captureEvents() {},
    releaseEvents() {},
    moveTo(x, y) { idl.needArguments(arguments, 2, 'moveTo'); idl.long(x); idl.long(y); },
    moveBy(x, y) { idl.needArguments(arguments, 2, 'moveBy'); idl.long(x); idl.long(y); },
    resizeTo(width, height) { idl.needArguments(arguments, 2, 'resizeTo'); idl.long(width); idl.long(height); },
    resizeBy(x, y) { idl.needArguments(arguments, 2, 'resizeBy'); idl.long(x); idl.long(y); }
  });
})();
