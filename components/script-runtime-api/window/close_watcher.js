(function() {
  'use strict';
  var idl = globalThis.__webIdl, core = globalThis.__eventCore, watchers = globalThis.__closeWatchers;
  delete globalThis.__closeWatchers;
  var records = new WeakMap(), apply = Reflect.apply, Fault = DOMException, Signal = AbortSignal;
  var isAborted = idl.uncurry(Object.getOwnPropertyDescriptor(Signal.prototype, 'aborted').get);

  function recordOf(object) {
    return idl.isObject(object) && records.get(object) || idl.misused();
  }
  function fire(watcher, type, cancelable) {
    return core.fire(watcher, 'Event', type, { __proto__: null, cancelable: cancelable });
  }
  function setHandler(watcher, type, value) {
    var record = recordOf(watcher), before = record[type];
    record[type] = idl.isObject(value) ? value : null;
    if (before === undefined) {
      core.add(watcher, undefined, type, function(event) {
        var handler = record[type];
        if (typeof handler === 'function' && apply(handler, watcher, [event]) === false) event.preventDefault();
      }, false);
    }
  }

  class CloseWatcher extends EventTarget {
    constructor(options = undefined) {
      options = idl.dictionary(options, 'CloseWatcher');
      var signal = options === undefined ? undefined : options.signal;
      if (signal !== undefined && !(signal instanceof Signal)) throw new TypeError('signal is not an AbortSignal');
      if (!watchers.isActive()) throw new Fault('The page is not shown', 'InvalidStateError');
      super();
      var self = this, inner = watchers.establish(
        function(canPrevent) { return fire(self, 'cancel', canPrevent); },
        function() { fire(self, 'close', false); },
        function() { return true; });
      records.set(this, { inner: inner, cancel: undefined, close: undefined });
      if (signal === undefined) return;
      if (isAborted(signal)) watchers.destroy(inner);
      else core.add(signal, undefined, 'abort', function() { watchers.destroy(inner); }, { once: true });
    }
    requestClose() { watchers.request(recordOf(this).inner, false); }
    close() { watchers.close(recordOf(this).inner); }
    destroy() { watchers.destroy(recordOf(this).inner); }
    get oncancel() { return recordOf(this).cancel || null; }
    set oncancel(value) { setHandler(this, 'cancel', value); }
    get onclose() { return recordOf(this).close || null; }
    set onclose(value) { setHandler(this, 'close', value); }
  }
  idl.expose(CloseWatcher);

  class UserActivation {
    constructor() { idl.illegal(); }
    get hasBeenActive() { check(this); return watchers.wasActivated(); }
    get isActive() { check(this); return watchers.isTransientlyActive(); }
  }
  idl.expose(UserActivation);
  var activation = Object.create(UserActivation.prototype), owner = navigator;
  function check(object) { if (object !== activation) idl.misused(); }
  var members = { get userActivation() { if (this !== owner) idl.misused(); return activation; } };
  Object.defineProperty(Object.getPrototypeOf(owner), 'userActivation',
    Object.getOwnPropertyDescriptor(members, 'userActivation'));
})();
