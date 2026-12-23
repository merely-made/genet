(function() {
  'use strict';
  var apply = Reflect.apply, slice = String.prototype.slice;
  var Failure = TypeError, Bytes = Uint8Array, number = Number;
  var parse = JSON.parse;
  var PLACES = 1048576;
  var found = Map.prototype.get, keep = Map.prototype.set;
  var step = globalThis.__moduleStep;
  var resolveModule = globalThis.__moduleResolve;
  var readBytes = globalThis.__moduleBytes;
  var findExport = globalThis.__moduleFindExport;
  var hideExport = globalThis.__moduleHideExport;
  var namespaceOf = globalThis.__moduleNamespace;
  var queue = globalThis.__queueTask;
  var eventTask = globalThis.__agentTimers.eventTask;
  var scriptFailed = globalThis.__dispatchScriptLoadError;
  for (var name of ['Resolve', 'Bytes', 'FindExport', 'HideExport', 'Namespace']) {
    delete globalThis[`__module${name}`];
  }
  globalThis.__moduleTask = function(id) {
    queue(function() { step(id); });
  };
  globalThis.__queueScriptError = function(node) {
    queue(function() { eventTask(function() { scriptFailed(node); }); });
  };
  globalThis.__importMetaResolve = function(origin) {
    return {
      resolve(specifier) {
        var answer = resolveModule(origin, `${specifier}`);
        if (answer[0] === '!') throw new Failure(apply(slice, answer, [1]));
        return answer;
      }
    }.resolve;
  };

  var wasmScript, wasmScripts = new Map();
  globalThis.__moduleAcceptWasm = function(make) { wasmScript = make; };
  var VALUE = 'export default import.meta.v;';
  var makers = {
    __proto__: null,
    json: function(text) { return { text: VALUE, value: parse(text) }; },
    text: function(text) { return { text: VALUE, value: text }; },
    wasm: function(length, index) {
      if (wasmScript === undefined) throw new Failure('WebAssembly is not available');
      var bytes = new Bytes(number(length));
      readBytes(bytes);
      var made = wasmScript(bytes, {
        find: function(module, name) {
          var at = number(findExport(index, module, name));
          if (at < 0) return undefined;
          var place = at % PLACES;
          return { script: apply(found, wasmScripts, [(at - place) / PLACES]), at: place };
        },
        hide: function(at) { hideExport(index, `${at}`); },
        namespace: function() { return namespaceOf(index); }
      });
      apply(keep, wasmScripts, [number(index), made.script]);
      return { text: made.text, source: made.source, value: made.meta };
    }
  };
  var made;
  globalThis.__moduleMake = function(kind, content, index) {
    try {
      made = makers[kind](content, index);
      return made.text;
    } catch (error) {
      made = { error: error };
      return '';
    }
  };
  globalThis.__moduleMade = function(part) { return made[part]; };
})();
