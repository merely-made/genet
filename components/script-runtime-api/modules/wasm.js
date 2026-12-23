(function() {
  'use strict';
  var accept = globalThis.__moduleAcceptWasm, modules = globalThis.__wasmModules;
  var cluster = globalThis.__moduleCluster, Failure = DOMException;
  delete globalThis.__wasmModules;
  accept(modules.script);
  function refuse(why) { return new Failure('A WebAssembly.Module ' + why, 'DataCloneError'); }
  globalThis.__sc_registerSerializable({
    tag: 'wasmmodule', name: 'WebAssembly.Module',
    is: modules.is,
    clone: modules.copy,
    serialize: function(module, wire, storage, encode) {
      if (storage) throw refuse('could not be stored.');
      var packed = modules.pack(module);
      return { b: encode(packed.bytes), o: packed.options, c: cluster() };
    },
    deserialize: function(record, token, decode) {
      if (record.c !== cluster()) throw refuse('could not be sent to another site.');
      return modules.unpack(decode(record.b), record.o);
    }
  });
})();
