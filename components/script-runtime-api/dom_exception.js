(function() {
  var NativeError = Error, NativeTypeError = TypeError;
  var apply = Reflect.apply, construct = Reflect.construct, define = Object.defineProperty;
  var getRecord = WeakMap.prototype.get, setRecord = WeakMap.prototype.set;
  var agent = globalThis.__agentTimers;
  var records = agent.domExceptions || (agent.domExceptions = new WeakMap());

  var CODES = {
    __proto__: null,
    IndexSizeError: 1, HierarchyRequestError: 3, WrongDocumentError: 4,
    InvalidCharacterError: 5, NoModificationAllowedError: 7, NotFoundError: 8,
    NotSupportedError: 9, InUseAttributeError: 10, InvalidStateError: 11,
    SyntaxError: 12, InvalidModificationError: 13, NamespaceError: 14,
    InvalidAccessError: 15, TypeMismatchError: 17, SecurityError: 18,
    NetworkError: 19, AbortError: 20, URLMismatchError: 21,
    QuotaExceededError: 22, TimeoutError: 23, InvalidNodeTypeError: 24,
    DataCloneError: 25
  };
  var CONSTANTS = [
    'INDEX_SIZE_ERR', 'DOMSTRING_SIZE_ERR', 'HIERARCHY_REQUEST_ERR', 'WRONG_DOCUMENT_ERR',
    'INVALID_CHARACTER_ERR', 'NO_DATA_ALLOWED_ERR', 'NO_MODIFICATION_ALLOWED_ERR',
    'NOT_FOUND_ERR', 'NOT_SUPPORTED_ERR', 'INUSE_ATTRIBUTE_ERR', 'INVALID_STATE_ERR',
    'SYNTAX_ERR', 'INVALID_MODIFICATION_ERR', 'NAMESPACE_ERR', 'INVALID_ACCESS_ERR',
    'VALIDATION_ERR', 'TYPE_MISMATCH_ERR', 'SECURITY_ERR', 'NETWORK_ERR', 'ABORT_ERR',
    'URL_MISMATCH_ERR', 'QUOTA_EXCEEDED_ERR', 'TIMEOUT_ERR', 'INVALID_NODE_TYPE_ERR',
    'DATA_CLONE_ERR'
  ];

  function recordOf(value) {
    var record = apply(getRecord, records, [value]);
    if (record === undefined) throw new NativeTypeError('Not a DOMException');
    return record;
  }

  function DOMException(message, name) {
    if (!new.target) throw new NativeTypeError("DOMException needs 'new'");
    var record = { message: '', name: 'Error', code: 0 };
    if (message !== undefined) record.message = `${message}`;
    if (name !== undefined) record.name = `${name}`;
    record.code = CODES[record.name] || 0;
    var exception = construct(NativeError, [], new.target);
    apply(setRecord, records, [exception, record]);
    return exception;
  }

  var prototype = DOMException.prototype;
  Object.setPrototypeOf(prototype, NativeError.prototype);
  define(DOMException, 'prototype', { writable: false });
  define(DOMException, 'length', { value: 0 });
  define(prototype, Symbol.toStringTag, { value: 'DOMException', configurable: true });
  var attributes = {
    get name() { return recordOf(this).name; },
    get message() { return recordOf(this).message; },
    get code() { return recordOf(this).code; }
  };
  for (var key in attributes) {
    define(prototype, key, Object.getOwnPropertyDescriptor(attributes, key));
  }
  for (var i = 0; i < CONSTANTS.length; i++) {
    var constant = { value: i + 1, enumerable: true };
    define(DOMException, CONSTANTS[i], constant);
    define(prototype, CONSTANTS[i], constant);
  }
  define(globalThis, 'DOMException', { value: DOMException, writable: true, configurable: true });

  function pack(exception) {
    var record = recordOf(exception), stack = exception.stack;
    return [record.message, record.name, typeof stack === 'string' ? stack : null];
  }
  function unpack(packed) {
    var exception = new DOMException(packed[0], packed[1]);
    if (packed[2] !== null) {
      define(exception, 'stack', { value: packed[2], writable: true, configurable: true });
    }
    return exception;
  }
  globalThis.__cloneDOMException = {
    tag: 'DOMException',
    is: function(value) { return apply(getRecord, records, [value]) !== undefined; },
    clone: function(exception) { return unpack(pack(exception)); },
    serialize: pack,
    deserialize: unpack
  };
})();
