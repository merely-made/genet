(function() {
  'use strict';
  var idb = globalThis.__idbPrivate, idl = globalThis.__webIdl;
  var NativePromise = Promise, NativeTypeError = TypeError;
  var create = Object.create, define = Object.defineProperty;

  function ask(manager, answer) {
    return new NativePromise(function(resolve, reject) {
      if (manager !== storage) {
        reject(new NativeTypeError('Illegal invocation'));
        return;
      }
      var reply = idb.sendRaw({ op: 'estimate' });
      if (reply.err !== undefined) reject(new NativeTypeError('This page has nowhere to store anything.'));
      else resolve(answer(reply.ok));
    });
  }
  function no() { return false; }

  class StorageManager {
    constructor() { idl.illegal(); }
    persisted() { return ask(this, no); }
    persist() { return ask(this, no); }
    estimate() {
      return ask(this, function(held) { return { usage: held[0], quota: held[1] }; });
    }
  }
  if (globalThis.window !== globalThis) delete StorageManager.prototype.persist;
  idl.expose(StorageManager);
  var storage = create(StorageManager.prototype);

  var owner = navigator, prototype = Object.getPrototypeOf(owner);
  var attributes = {
    get storage() {
      if (this !== owner) idl.misused();
      return storage;
    }
  };
  define(prototype, 'storage', Object.getOwnPropertyDescriptor(attributes, 'storage'));
  idl.secureOnly(prototype, 'storage');
  idl.secureOnly(globalThis, 'StorageManager');
})();
