(function () {
  const Original = globalThis.Test262Error;
  if (typeof Original !== 'function') throw new TypeError('missing Test262Error harness');
  const seen = new WeakSet();
  const add = WeakSet.prototype.add;
  const has = WeakSet.prototype.has;
  const apply = Reflect.apply;
  function Wrapped(message) {
    const result = apply(Original, this, arguments);
    if (new.target !== undefined) apply(add, seen, [this]);
    return result;
  }
  Wrapped.prototype = Original.prototype;
  for (const key of Reflect.ownKeys(Original)) {
    if (key === 'prototype' || key === 'arguments' || key === 'caller') continue;
    Object.defineProperty(Wrapped, key, Object.getOwnPropertyDescriptor(Original, key));
  }
  Original.prototype.constructor = Wrapped;
  globalThis.Test262Error = Wrapped;
  return function (value) {
    return apply(has, seen, [value]) ? '1' : '0';
  };
})()
