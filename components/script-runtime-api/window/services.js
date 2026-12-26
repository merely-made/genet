(function() {
  'use strict';
  var idl = globalThis.__webIdl, core = globalThis.__eventCore, owner = navigator;
  var define = Object.defineProperty, describe = Object.getOwnPropertyDescriptor, create = Object.create;
  var prototype = Object.getPrototypeOf(owner), isWindow = globalThis.window === globalThis;
  var Address = URL, Ask = Request, load = fetch, Bytes = Blob, Fault = DOMException, promise = Promise;
  var lower = idl.uncurry(String.prototype.toLowerCase), matches = idl.uncurry(RegExp.prototype.test);
  var states = new WeakMap(), statusOf = new WeakMap();

  function check(object) { if (object !== owner) idl.misused(); }
  function add(members) {
    Object.keys(members).forEach(function(key) { define(prototype, key, describe(members, key)); });
  }

  var NAMES = ['geolocation', 'notifications', 'push', 'midi', 'camera', 'microphone', 'background-fetch',
    'background-sync', 'persistent-storage', 'accelerometer', 'gyroscope', 'magnetometer',
    'ambient-light-sensor', 'screen-wake-lock', 'nfc', 'display-capture', 'storage-access',
    'clipboard-read', 'clipboard-write'];
  class Permissions {
    constructor() { idl.illegal(); }
    query(descriptor) {
      var given = arguments.length, self = this;
      return new promise(function(resolve) {
        if (self !== permissions) idl.misused();
        if (given < 1 || !idl.isObject(descriptor)) throw new TypeError('query needs a descriptor');
        if (descriptor.name === undefined) throw new TypeError('The descriptor has no name');
        var name = idl.text(descriptor.name);
        if (NAMES.indexOf(name) < 0) throw new TypeError(name + ' is not a permission');
        var status = create(PermissionStatus.prototype);
        statusOf.set(status, { name: name, onchange: null });
        resolve(status);
      });
    }
  }
  class PermissionStatus extends EventTarget {
    constructor() { idl.illegal(); }
    get state() { return statusOf.get(this) ? 'denied' : idl.misused(); }
    get name() { return (statusOf.get(this) || idl.misused()).name; }
    get onchange() { return (statusOf.get(this) || idl.misused()).onchange; }
    set onchange(value) {
      var status = statusOf.get(this) || idl.misused();
      status.onchange = idl.isObject(value) ? value : null;
    }
  }
  idl.expose(Permissions);
  idl.expose(PermissionStatus);
  var permissions = create(Permissions.prototype);
  add({ get permissions() { check(this); return permissions; } });
  if (!isWindow) return;

  var LARGEST = 64 * 1024, inFlight = 0;
  var SIMPLE = /^\s*(?:application\/x-www-form-urlencoded|multipart\/form-data|text\/plain)\s*(?:;|$)/i;
  function sizeOf(data) {
    if (typeof data === 'string' || data instanceof URLSearchParams) return new Bytes([idl.text(data)]).size;
    if (data instanceof Bytes) return data.size;
    if (ArrayBuffer.isView(data) || data instanceof ArrayBuffer) return data.byteLength;
    return 0;
  }
  function httpAddress(url) {
    var address = new Address(url, document.baseURI);
    if (address.protocol !== 'http:' && address.protocol !== 'https:') {
      throw new TypeError('A beacon needs a web address');
    }
    return address.href;
  }
  add({ sendBeacon(url, data = null) {
    check(this);
    idl.needArguments(arguments, 1, 'sendBeacon');
    var address = httpAddress(idl.wellFormed(url));
    if (data instanceof ReadableStream) throw new TypeError('A beacon cannot send a stream');
    if (data !== null && !idl.isObject(data)) data = idl.wellFormed(data);
    var size = data === null ? 0 : sizeOf(data);
    if (inFlight + size > LARGEST) return false;
    var asks = data instanceof Bytes && data.type !== '' && !matches(SIMPLE, data.type);
    var request = new Ask(address, {
      method: 'POST', body: data, keepalive: true, credentials: 'include', mode: asks ? 'cors' : 'no-cors'
    });
    inFlight += size;
    function done() { inFlight -= size; }
    load(request).then(done, done);
    return true;
  } });

  var SAFE = ['bitcoin', 'ftp', 'ftps', 'geo', 'im', 'irc', 'ircs', 'magnet', 'mailto', 'matrix', 'mms',
    'news', 'nntp', 'openpgp4fpr', 'sftp', 'sip', 'sms', 'smsto', 'ssh', 'tel', 'urn', 'webcal', 'wtai', 'xmpp'];
  function checkHandler(scheme, url) {
    scheme = lower(scheme);
    if (SAFE.indexOf(scheme) < 0 && !matches(/^web\+[a-z]+$/, scheme)) {
      throw new Fault('Pages cannot handle ' + scheme, 'SecurityError');
    }
    if (url.indexOf('%s') < 0) throw new Fault('The address has no %s', 'SyntaxError');
    var address;
    try { address = new Address(url, document.baseURI); } catch (error) {
      throw new Fault('The address is not valid', 'SyntaxError');
    }
    if (address.protocol !== 'http:' && address.protocol !== 'https:' || address.origin !== location.origin) {
      throw new Fault('The address belongs to another site', 'SecurityError');
    }
  }
  add({
    registerProtocolHandler(scheme, url) {
      check(this);
      idl.needArguments(arguments, 2, 'registerProtocolHandler');
      checkHandler(idl.text(scheme), idl.wellFormed(url));
    },
    unregisterProtocolHandler(scheme, url) {
      check(this);
      idl.needArguments(arguments, 2, 'unregisterProtocolHandler');
      checkHandler(idl.text(scheme), idl.wellFormed(url));
    }
  });
  idl.secureOnly(prototype, 'registerProtocolHandler');
  idl.secureOnly(prototype, 'unregisterProtocolHandler');
})();
