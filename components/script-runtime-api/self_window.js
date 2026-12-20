(function() {
  var g = globalThis;
  var w = typeof __windowProxyGlobal === 'object' && __windowProxyGlobal
    ? __windowProxyGlobal : g;
  var windowName = '';
  Object.defineProperty(w, 'name', {
    enumerable: true,
    configurable: true,
    get: function() { return windowName; },
    set: function(value) { windowName = `${value}`; }
  });
  Object.defineProperty(g, 'self', {
    enumerable: true,
    configurable: true,
    get: function() { return g; },
    set: function(v) {
      Object.defineProperty(g, 'self', {
        value: v, writable: true, enumerable: true, configurable: true
      });
    }
  });
  Object.defineProperty(w, 'window', {
    enumerable: true,
    configurable: false,
    get: function() { return g; }
  });
})();
