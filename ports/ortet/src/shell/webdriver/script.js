// SPDX-License-Identifier: MPL-2.0
// Installed per document. Store DOM references in their owning realm, and
// serialize results only after the user function or its callback has finished.
(function (key, documentId) {
  if (Object.prototype.hasOwnProperty.call(globalThis, key)) return;
  const elements = new Map(), ids = new WeakMap();
  const elementKey = 'element-6066-11e4-a52e-4f735466cecf';
  let sequence = 0, result;
  function clone(value, seen) {
    if (value === undefined || value === null) return null;
    if (typeof value !== 'object') return value;
    if (value.nodeType === 1 && value.ownerDocument === document) {
      if (!ids.has(value)) {
        const id = documentId + '-' + (++sequence);
        ids.set(value, id);
        elements.set(id, value);
      }
      return { [elementKey]: ids.get(value) };
    }
    if (seen.has(value)) throw new TypeError('cyclic script result');
    seen.add(value);
    const out = Array.isArray(value) ? [] : {};
    for (const k of Object.keys(value)) out[k] = clone(value[k], seen);
    seen.delete(value);
    return out;
  }
  function argument(value) {
    if (!value || typeof value !== 'object') return value;
    if (Object.prototype.hasOwnProperty.call(value, elementKey)) {
      const el = elements.get(value[elementKey]);
      if (!el || el.isConnected === false) throw { webdriverStale: true };
      return el;
    }
    if (Array.isArray(value)) return value.map(argument);
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, argument(v)]));
  }
  // Each call closes over its own slot: a timed-out callback cannot settle a later command.
  function start(source, args, async) {
    const slot = { done: false };
    result = slot;
    const fail = error => {
      if (!slot.done) Object.assign(slot, {done:true, error:error && error.webdriverStale ? 'stale' : 'javascript', message:String(error)});
    };
    const resolve = value => {
      if (slot.done) return;
      try { Object.assign(slot, {done:true, value:clone(value, new Set())}); } catch (error) { fail(error); }
    };
    try {
      const fn = new Function(source);
      const argv = args.map(argument);
      if (async) argv.push(resolve);
      const ret = fn.apply(globalThis, argv);
      if (ret && typeof ret.then === 'function') Promise.resolve(ret).then(resolve, fail);
      else if (!async) resolve(ret);
    } catch (error) { fail(error); }
  }
  Object.defineProperty(globalThis, key, {value:{start, read:() => JSON.stringify(result)}});
})
