(() => {
  'use strict';
  const g = globalThis;
  const N = {};
  for (const name of [
    'Compile', 'Describe', 'CustomSection', 'Instantiate', 'ExportOf', 'Signature', 'Call', 'Stopped',
    'ResultAt', 'Stage', 'FuncNew', 'MemoryNew', 'MemoryGrow', 'MemoryBuffer', 'MemoryType',
    'Stale', 'Detach', 'Repoint', 'Retain', 'Release', 'Hold',
    'GlobalNew', 'GlobalGet', 'GlobalSet', 'GlobalType', 'TableNew', 'TableGet', 'TableSet',
    'TableGrow', 'TableLength', 'TableType',
  ]) {
    N[name] = g[`__genetWasm${name}`];
    delete g[`__genetWasm${name}`];
  }
  const { create, defineProperty, freeze, setPrototypeOf } = Object;
  const parse = JSON.parse;
  const KIND = { function: 0, table: 1, memory: 2, global: 3 };
  const FUNC = 0, TABLE = 1, MEMORY = 2, GLOBAL = 3;
  const MODULE = 5, INSTANCE = 6, BUFFER = 7, SCRIPT = 8, HOST = 9;
  const TRAPPED = freeze(create(null));
  const MAX_PAGES = 65536;
  const MAX_PAGES_64 = 1n << 48n;
  const MAX_U64 = (1n << 64n) - 1n;
  const MAX_TABLE = 10000000;

  const errorClass = (name) => {
    const C = class extends Error {};
    defineProperty(C, 'name', { value: name, configurable: true });
    defineProperty(C.prototype, 'name', { value: name, writable: true, configurable: true });
    return C;
  };
  const CompileError = errorClass('CompileError');
  const LinkError = errorClass('LinkError');
  const RuntimeError = errorClass('RuntimeError');
  const stopError = (text) => {
    const at = text.indexOf(':');
    const message = text.slice(at + 1);
    switch (text.slice(0, at)) {
      case 'link': return new LinkError(message);
      case 'stack': return new RangeError(message);
      default: return new RuntimeError(message);
    }
  };

  const isObject = (v) => (typeof v === 'object' && v !== null) || typeof v === 'function';
  const enforceRange = (value, what) => {
    const n = Number(value);
    if (!Number.isFinite(n)) throw new TypeError(`${what} must be a finite number`);
    const t = Math.trunc(n);
    if (t < 0 || t > 0xffffffff) throw new TypeError(`${what} is out of range`);
    return t;
  };

  const bufferCache = new Map();
  const identity = [new Map(), new Map(), new Map(), new Map()];
  const groups = new WeakMap();

  const applyStale = (list) => {
    for (const item of list.split(',')) {
      const handle = Number(item.slice(1));
      const entry = bufferCache.get(handle);
      const buffer = entry?.ref.deref();
      if (item[0] === 'r') {
        if (buffer) N.Repoint(handle, buffer);
        continue;
      }
      if (entry === undefined) continue;
      bufferCache.delete(handle);
      if (buffer) N.Detach(buffer);
      if (entry.rec.live) {
        entry.rec.live = false;
        N.Release(BUFFER, handle, false);
      }
    }
  };
  const release = (kind, handle, current = false) => {
    const stale = N.Release(kind, handle, current);
    if (stale) applyStale(stale);
  };
  const sync = (force = -1) => {
    if (bufferCache.size === 0) return;
    const list = N.Stale(force);
    if (list !== '') applyStale(list);
  };

  const registry = new FinalizationRegistry((held) => {
    if (held.done) return;
    held.done = true;
    if (held.kind === HOST) {
      for (const id of held.ids) N.Release(HOST, id, false);
    } else if (held.kind === BUFFER) {
      if (!held.live) return;
      held.live = false;
      const current = bufferCache.get(held.handle)?.rec === held;
      if (current) bufferCache.delete(held.handle);
      release(BUFFER, held.handle, current);
    } else {
      release(held.kind, held.handle);
      const wrappers = identity[held.kind];
      if (wrappers?.get(held.handle)?.deref() === undefined) wrappers?.delete(held.handle);
    }
  });
  const watch = (object, held) => registry.register(object, held);
  const own = (kind, handle, object) => {
    N.Retain(kind, handle);
    watch(object, { kind, handle, done: false });
    return object;
  };

  let nextFn = 0;
  const root = (keeper) => {
    while (keeper.into !== null) keeper = keeper.into;
    return keeper;
  };
  function Keeper() {
    this.values = new Map();
    this.slots = new Map();
    this.fns = new Map();
    this.ledger = { kind: HOST, ids: [], done: false };
    this.into = null;
    this.call = (slot, ...args) => root(this).fns.get(slot)(...args);
    watch(this, this.ledger);
  }
  const join = (a, b) => {
    a = root(a);
    b = root(b);
    if (a === b) return a;
    if (a.values.size + a.fns.size < b.values.size + b.fns.size) [a, b] = [b, a];
    for (const [slot, value] of b.values) a.values.set(slot, value);
    for (const [value, slot] of b.slots) a.slots.set(value, slot);
    for (const [slot, fn] of b.fns) a.fns.set(slot, fn);
    for (const id of b.ledger.ids) a.ledger.ids.push(id);
    b.ledger.ids = [];
    b.values = b.slots = b.fns = null;
    b.into = a;
    return a;
  };
  const hold = (keeper, value) => {
    const k = root(keeper);
    const negativeZero = value === 0 && 1 / value < 0;
    let slot = negativeZero ? undefined : k.slots.get(value);
    if (slot === undefined) {
      slot = N.Hold();
      k.values.set(slot, value);
      if (!negativeZero) k.slots.set(value, slot);
      k.ledger.ids.push(slot);
    }
    return slot;
  };
  const holdFn = (keeper, fn) => {
    const slot = nextFn++;
    root(keeper).fns.set(slot, fn);
    return slot;
  };
