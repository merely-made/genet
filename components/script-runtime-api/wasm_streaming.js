(function () {
  if (typeof Response !== 'function' || typeof ReadableStream !== 'function') return;
  var W = WebAssembly, Res = Response, Stream = ReadableStream;
  var compile = W.compile, instantiate = W.instantiate;
  var TE = TypeError, resolve = Promise.resolve.bind(Promise);
  var toWellFormed = String.prototype.toWellFormed;
  var apply = Function.prototype.call.bind(Function.prototype.call);
  var getter = function (proto, name) {
    return Object.getOwnPropertyDescriptor(proto, name).get;
  };
  var usedOf = getter(Res.prototype, 'bodyUsed'), bodyOf = getter(Res.prototype, 'body');
  var lockedOf = getter(Stream.prototype, 'locked');
  var headerGet = Headers.prototype.get, readBytes = Res.prototype.arrayBuffer;

  function bytesOf(source) {
    return source.then(function (response) {
      var body, mime;
      try {
        body = apply(bodyOf, response);
        mime = apply(headerGet, response.headers, 'Content-Type');
        var type = response.type;
        var ok = response.ok === true && type !== 'opaque' && type !== 'opaqueredirect';
        var usable = !apply(usedOf, response) && (body === null || !apply(lockedOf, body));
      } catch (e) {
        throw new TE('WebAssembly streaming needs a Response');
      }
      if (mime === null || apply(String.prototype.toLowerCase, mime) !== 'application/wasm')
        throw new TE("Response Content-Type is not 'application/wasm'");
      if (!ok) throw new TE('Response is not ok');
      if (!usable) throw new TE('Response body is used or locked');
      return apply(readBytes, response);
    });
  }

  var isObject = function (value) {
    return (typeof value === 'object' && value !== null) || typeof value === 'function';
  };
  var text = function (value) { return apply(toWellFormed, '' + value); };
  function optionsOf(value) {
    var options = { __proto__: null, builtins: undefined, importedStringConstants: undefined };
    if (value === undefined || value === null) return options;
    if (!isObject(value)) throw new TE('the compile options must be an object');
    var sets = value.builtins;
    if (sets !== undefined) {
      if (!isObject(sets)) throw new TE('builtins must be iterable');
      options.builtins = [...sets].map(text);
    }
    var constants = value.importedStringConstants;
    if (constants !== undefined && constants !== null) options.importedStringConstants = text(constants);
    return options;
  }

  var streaming = {
    async compileStreaming(source, options = undefined) {
      var response = resolve(source), read = optionsOf(options);
      return apply(compile, W, await bytesOf(response), read);
    },
    async instantiateStreaming(source, importObject = undefined, options = undefined) {
      var response = resolve(source);
      if (importObject !== undefined && !isObject(importObject))
        throw new TE('the import object must be an object');
      var read = optionsOf(options);
      return apply(instantiate, W, await bytesOf(response), importObject, read);
    },
  };
  for (var name of ['compileStreaming', 'instantiateStreaming'])
    Object.defineProperty(W, name, Object.getOwnPropertyDescriptor(streaming, name));
})();
