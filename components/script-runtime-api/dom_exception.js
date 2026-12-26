(function() {
  var NativeError = Error, NativeTypeError = TypeError, NativeRangeError = RangeError;
  var isFinite = Number.isFinite;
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

  function amount(options, name) {
    var value = options === undefined || options === null ? undefined : options[name];
    if (value === undefined) return null;
    value = +value;
    if (!isFinite(value)) throw new NativeTypeError(name + ' is not a finite number');
    return value;
  }
  function QuotaExceededError(message, options) {
    if (!new.target) throw new NativeTypeError("QuotaExceededError needs 'new'");
    var exception = construct(DOMException, [message, 'QuotaExceededError'], new.target);
    if (options !== null && typeof options !== 'object' && typeof options !== 'function' && options !== undefined) {
      throw new NativeTypeError('The options are not an object');
    }
    var quota = amount(options, 'quota'), requested = amount(options, 'requested');
    if (quota !== null && quota < 0 || requested !== null && requested < 0) {
      throw new NativeRangeError('An amount is less than zero');
    }
    if (quota !== null && requested !== null && requested < quota) {
      throw new NativeRangeError('Less was requested than there is room for');
    }
    var record = recordOf(exception);
    record.isQuota = true;
    record.quota = quota;
    record.requested = requested;
    return exception;
  }
  function quotaOf(value) {
    var record = recordOf(value);
    if (!record.isQuota) throw new NativeTypeError('Not a QuotaExceededError');
    return record;
  }
  var quotaPrototype = QuotaExceededError.prototype;
  Object.setPrototypeOf(QuotaExceededError, DOMException);
  Object.setPrototypeOf(quotaPrototype, prototype);
  define(QuotaExceededError, 'prototype', { writable: false });
  define(QuotaExceededError, 'length', { value: 0 });
  define(quotaPrototype, Symbol.toStringTag, { value: 'QuotaExceededError', configurable: true });
  var amounts = {
    get quota() { return quotaOf(this).quota; },
    get requested() { return quotaOf(this).requested; }
  };
  for (var name in amounts) define(quotaPrototype, name, Object.getOwnPropertyDescriptor(amounts, name));
  define(globalThis, 'QuotaExceededError', { value: QuotaExceededError, writable: true, configurable: true });

  function pack(exception) {
    var record = recordOf(exception), stack = exception.stack;
    var packed = [record.message, record.name, typeof stack === 'string' ? stack : null];
    return record.isQuota ? packed.concat([record.quota, record.requested]) : packed;
  }
  function unpack(packed) {
    var exception = packed.length > 3 ? new QuotaExceededError(packed[0], {
      quota: packed[3] === null ? undefined : packed[3],
      requested: packed[4] === null ? undefined : packed[4]
    }) : new DOMException(packed[0], packed[1]);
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
