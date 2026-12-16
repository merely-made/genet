// File API: immutable, memory-backed Blob/File snapshots. A reader belongs to
// its construction realm, including the queue and event hooks it must use.
(function () {
  'use strict';
  var Core = globalThis.__streamsFetch.core, forms = globalThis.__formsPrivate;
  var events = globalThis.__eventCore, agent = globalThis.__agentTimers;
  var trust = agent.domEventTrust, queue = globalThis.__hostTask, eventTask = agent.eventTask;
  var Target = EventTarget, Progress = ProgressEvent, Exception = DOMException;
  var packageBytes = globalThis.__fileReaderPackage;
  delete globalThis.__fileReaderPackage;
  var slots = Core.sharedMap('files.readers');
  var syncSlots = Core.sharedMap('files.syncReaders');
  var blobSize = Core.descriptor(forms.Blob.prototype, 'size').get;

  function state(reader) {
    var data = Core.get(slots, reader);
    if (!data) throw new Core.TypeError('Illegal FileReader receiver');
    return data;
  }
  function fileArgument(blob, encoding) {
    if (!forms.isBlob(blob)) throw new Core.TypeError('Expected a Blob');
    if (typeof encoding === 'symbol') throw new Core.TypeError('Cannot convert a Symbol to a string');
    return encoding === undefined ? '' : Core.String(encoding);
  }
  function packageData(blob, mode, label) {
    // The private extractor already copies the bytes. An ArrayBuffer result
    // may be mutated or transferred by the caller without changing the Blob.
    var snapshot = forms.blob(blob), bytes = snapshot.bytes;
    if (mode === 'buffer') return Core.viewInfo(bytes).buffer;
    if (mode === 'data') {
      return 'data:' + (snapshot.type || 'application/octet-stream') +
        ';base64,' + packageBytes(bytes, mode, '', '');
    }
    var mime = mode === 'text' && snapshot.type ? forms.parseMime(snapshot.type) : null;
    return packageBytes(bytes, mode, label, mime && mime.charset || '');
  }

  function fire(reader, type, loaded, total) {
    var event = new Progress(type, { lengthComputable: total > 0, loaded: loaded, total: total });
    Core.set(trust, event, true);
    events.dispatch(reader, undefined, event, '', false);
  }
  function read(reader, data, blob, mode, label) {
    if (data.readyState === 1) throw new Exception('A read is already in progress', 'InvalidStateError');
    data.readyState = 1;
    data.result = data.error = null;
    var total = Core.call(blobSize, blob, []);
    var token = data.token = Core.record();
    function task(step) {
      queue(function () {
        if (data.token === token) eventTask(step);
      });
    }
    // A memory-backed Blob produces one chunk (none if empty). The tasks
    // retain the Blob, not an eager copy. An abort invalidates pending steps
    // even if the same reader starts another read before they run.
    task(function () { fire(reader, 'loadstart', 0, total); });
    if (total) task(function () { fire(reader, 'progress', total, total); });
    task(function () {
      var result, error = null;
      try { result = packageData(blob, mode, label); }
      catch (_) { error = new Exception('Unable to read the Blob', 'NotReadableError'); }
      if (data.token !== token) return;
      data.readyState = 2;
      data.result = error ? null : result;
      data.error = error;
      var count = error ? 0 : total;
      fire(reader, error ? 'error' : 'load', count, total);
      // A read begun by a handler (or its microtasks) owns the next loadend.
      if (data.token === token) fire(reader, 'loadend', count, total);
    });
  }
  function abort(reader, data) {
    data.result = null;
    if (data.readyState !== 1) return;
    data.readyState = 2;
    data.token = null;
    // This dispatch is synchronous, on the caller's stack, not a host task.
    fire(reader, 'abort', 0, 0);
    if (data.token === null) fire(reader, 'loadend', 0, 0);
  }
  function FileReader() {
    if (!new.target) throw new Core.TypeError('FileReader requires new');
    Core.call(Target, this, []);
    var data = Core.record();
    data.readyState = 0;
    data.result = data.error = data.token = null;
    data.handlers = Core.record();
    data.read = read;
    data.abort = abort;
    Core.set(slots, this, data);
  }
  var proto = FileReader.prototype;
  Core.setPrototypeOf(proto, Target.prototype);
  Core.setPrototypeOf(FileReader, Target);
  function attribute(key) {
    Core.define(proto, key, {
      enumerable: true, configurable: true, get: function () { return state(this)[key]; }
    });
  }
  function handler(type) {
    Core.define(proto, 'on' + type, {
      enumerable: true, configurable: true,
      get: function () {
        var slot = state(this).handlers[type];
        return slot ? slot.value : null;
      },
      set: function (value) {
        var handlers = state(this).handlers, slot = handlers[type];
        if (typeof value !== 'function') {
          if (slot) events.remove(this, undefined, type, slot.listener);
          delete handlers[type];
        } else if (slot) {
          slot.value = value;
        } else {
          slot = handlers[type] = Core.record();
          slot.value = value;
          slot.listener = function (event) { Core.call(slot.value, this, [event]); };
          events.add(this, undefined, type, slot.listener);
        }
      }
    });
  }
  function method(target, name, fn) {
    Core.define(fn, 'name', { value: name, configurable: true });
    Core.define(target, name, { value: fn, writable: true, configurable: true, enumerable: true });
  }
  function install(ctor, name, sync) {
    function reader(methodName, mode) {
      method(ctor.prototype, methodName, function (blob) {
        var data = Core.get(sync ? syncSlots : slots, this);
        if (!data) throw new Core.TypeError('Illegal ' + name + ' receiver');
        var label = fileArgument(blob, mode === 'text' ? arguments[1] : undefined);
        if (sync) return data(blob, mode, label);
        data.read(this, data, blob, mode, label);
      });
    }
    reader('readAsArrayBuffer', 'buffer');
    reader('readAsBinaryString', 'binary');
    reader('readAsText', 'text');
    reader('readAsDataURL', 'data');
    Core.define(ctor.prototype, Core.Symbol.toStringTag, { configurable: true, value: name });
    Core.define(ctor, 'prototype', { writable: false });
    Core.define(globalThis, name, { value: ctor, writable: true, configurable: true });
  }
  function constant(key, value) {
    Core.define(FileReader, key, { value: value, enumerable: true });
    Core.define(proto, key, { value: value, enumerable: true });
  }
  constant('EMPTY', 0); constant('LOADING', 1); constant('DONE', 2);
  attribute('readyState'); attribute('result'); attribute('error');
  handler('loadstart'); handler('progress'); handler('load');
  handler('abort'); handler('error'); handler('loadend');
  method(proto, 'abort', function abort() {
    var data = state(this);
    data.abort(this, data);
  });
  install(FileReader, 'FileReader', false);

  if (globalThis.window !== globalThis) {
    function FileReaderSync() {
      if (!new.target) throw new Core.TypeError('FileReaderSync requires new');
      Core.set(syncSlots, this, packageData);
    }
    install(FileReaderSync, 'FileReaderSync', true);
  }
})();
