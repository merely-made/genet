(function() {
  var accept = globalThis.__moduleAcceptWasm, make = globalThis.__wasmModuleScript;
  delete globalThis.__wasmModuleScript;
  accept(make);
})();
