(function(isWindow, userAgent, threads) {
  'use strict';
  var idl = globalThis.__webIdl, define = Object.defineProperty, create = Object.create;
  var describe = Object.getOwnPropertyDescriptor, each = idl.uncurry(Array.prototype.forEach);
  var name = isWindow ? 'Navigator' : 'WorkerNavigator', owner = null;
  var Interface = { [name]: function() { idl.illegal(); } }[name], prototype = Interface.prototype;

  function check(object) { if (object !== owner) idl.misused(); }
  function constant(key, value) {
    define(prototype, key, describe({ get [key]() { check(this); return value; } }, key));
  }
  function methods(members) {
    each(Object.keys(members), function(key) { define(prototype, key, describe(members, key)); });
  }

  constant('appCodeName', 'Mozilla');
  constant('appName', 'Netscape');
  constant('appVersion', '5.0');
  constant('platform', '');
  constant('product', 'Gecko');
  constant('userAgent', userAgent);
  constant('language', 'en-US');
  constant('languages', Object.freeze(['en-US', 'en']));
  constant('onLine', true);
  constant('hardwareConcurrency', threads);

  if (isWindow) {
    var listed = new WeakMap();
    var emptyList = function(name, extra) {
      var List = { [name]: class {
        constructor() { idl.illegal(); }
        get length() { return listed.get(this) ? 0 : idl.misused(); }
        item() {
          if (!listed.get(this)) idl.misused();
          idl.needArguments(arguments, 1, 'item');
          return null;
        }
        namedItem() {
          if (!listed.get(this)) idl.misused();
          idl.needArguments(arguments, 1, 'namedItem');
          return null;
        }
      } }[name];
      if (extra) define(List.prototype, 'refresh', describe({ refresh() {
        if (!listed.get(this)) idl.misused();
      } }, 'refresh'));
      define(List.prototype, Symbol.iterator,
        { configurable: true, writable: true, value: Array.prototype[Symbol.iterator] });
      idl.expose(List);
      var list = create(List.prototype);
      listed.set(list, true);
      return list;
    };
    constant('productSub', '20100101');
    constant('vendor', '');
    constant('vendorSub', '');
    constant('oscpu', '');
    constant('cookieEnabled', true);
    constant('maxTouchPoints', 0);
    constant('pdfViewerEnabled', false);
    constant('plugins', emptyList('PluginArray', true));
    constant('mimeTypes', emptyList('MimeTypeArray', false));
    constant('webdriver', false);
    each(['Plugin', 'MimeType'], function(name) {
      idl.expose({ [name]: class { constructor() { idl.illegal(); } } }[name]);
    });
    methods({
      javaEnabled() { check(this); return false; },
      taintEnabled() { check(this); return false; }
    });
  }

  idl.expose(Interface);
  owner = create(prototype);
  define(globalThis, 'navigator', {
    configurable: true, enumerable: true,
    get: describe({ get navigator() { return owner; } }, 'navigator').get
  });
})