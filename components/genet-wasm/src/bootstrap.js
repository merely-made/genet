(() => {
  'use strict';
  const g = globalThis;
  const PREFIX = '__genetWasm';
  const N = {};
  for (const key of Object.getOwnPropertyNames(g)) {
    if (!key.startsWith(PREFIX)) continue;
    N[key.slice(PREFIX.length)] = g[key];
    delete g[key];
  }
  const { create, defineProperty, freeze, getPrototypeOf, setPrototypeOf } = Object;
  const { apply, construct } = Reflect;
  const { trunc } = Math;
  const parse = JSON.parse;
  const KIND = { function: 0, table: 1, memory: 2, global: 3, tag: 4 };
  const FUNC = 0, TABLE = 1, MEMORY = 2, GLOBAL = 3, TAG = 4;
  const MODULE = 5, INSTANCE = 6, BUFFER = 7, SCRIPT = 8, HOST = 9, EXN = 10, OBJECT = 11;
  const PAUSED = 12;
  const KINDS = 13;
  const HAS_GC = N.HasGc();
  const HAS_EXCEPTIONS = N.HasExceptions();
  const HAS_PAUSES = N.HasPauses();
  const TRAPPED = freeze(create(null));
  const FEWEST_HELD = 8192;

  const state = N.Shared({
    identity: Array.from({ length: KINDS }, () => new Map()),
    handles: Array.from({ length: KINDS }, () => new WeakMap()),
    tokens: new WeakMap(),
    groups: new WeakMap(),
    exports: new WeakMap(),
    options: new WeakMap(),
    stacks: new WeakMap(),
    realms: new WeakMap(),
    suspending: new WeakMap(),
    buffers: new Map(),
    owners: new Map(),
    live: new Set(),
    unnamed: new Set(),
    namespaces: new WeakMap(),
    registry: null,
    awaited: null,
    converting: 0,
    limit: FEWEST_HELD,
    nextFn: 0,
  });
  const { identity, groups, buffers, owners, live } = state;

  const isObject = (v) => (typeof v === 'object' && v !== null) || typeof v === 'function';
  const adopt = (object, target, name) => {
    const home = state.realms.get(getPrototypeOf(object));
    if (home !== undefined && !isObject(target.prototype)) setPrototypeOf(object, home[name].prototype);
    return object;
  };
  const errorClass = (name) => {
    const C = function (message) {
      const target = new.target ?? C;
      return adopt(construct(Error, arguments, target), target, name);
    };
    setPrototypeOf(C, Error);
    defineProperty(C, 'name', { value: name, configurable: true });
    const prototype = create(Error.prototype);
    for (const [key, value] of [['constructor', C], ['name', name], ['message', '']]) {
      defineProperty(prototype, key, { value, writable: true, configurable: true });
    }
    defineProperty(C, 'prototype', { value: prototype, writable: false });
    return C;
  };
  const CompileError = errorClass('CompileError');
  const LinkError = errorClass('LinkError');
  const RuntimeError = errorClass('RuntimeError');

  const applyStale = (list) => {
    for (const item of list.split(',')) {
      const handle = Number(item.slice(1));
      const entry = buffers.get(handle);
      const buffer = entry?.ref.deref();
      if (item[0] === 'r') {
        if (buffer) N.Repoint(handle, buffer);
        continue;
      }
      if (entry === undefined) continue;
      buffers.delete(handle);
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
  const refresh = (followed) => {
    const now = N.GlobalGet(followed.handle);
    if (!followed.type.isRef && Object.is(now, followed.last)) return;
    followed.last = now;
    followed.set(followed.type.lift(now, followed.group));
  };
  const catchUp = () => {
    for (const held of live) {
      const script = held.deref();
      if (script === undefined) live.delete(held);
      else script.live.forEach(refresh);
    }
  };
  const sync = (force = -1) => {
    if (live.size > 0) catchUp();
    if (buffers.size === 0) return;
    const list = N.Stale(force);
    if (list !== '') applyStale(list);
  };

  state.registry ??= new FinalizationRegistry((held) => {
    if (held.done) return;
    held.done = true;
    if (held.kind === HOST) {
      for (const slot of held.slots) {
        owners.delete(slot);
        N.Release(HOST, slot, false);
      }
    } else if (held.kind === BUFFER) {
      if (!held.live) return;
      held.live = false;
      const current = buffers.get(held.handle)?.rec === held;
      if (current) buffers.delete(held.handle);
      release(BUFFER, held.handle, current);
    } else {
      release(held.kind, held.handle);
      const wrappers = identity[held.kind];
      if (wrappers.get(held.handle)?.deref() === undefined) wrappers.delete(held.handle);
    }
  });
  const watch = (object, held) => state.registry.register(object, held);

  const root = (keeper) => {
    while (keeper.into !== null) keeper = keeper.into;
    return keeper;
  };
  function Keeper() {
    this.values = new Map();
    this.slots = new Map();
    this.fns = new Map();
    this.ledger = { kind: HOST, slots: new Set(), done: false };
    this.into = null;
    this.ref = HAS_GC ? new WeakRef(this) : null;
    this.call = caller(this);
    watch(this, this.ledger);
  }
  const join = (a, b) => {
    if (b === undefined) return a;
    a = root(a);
    b = root(b);
    if (a === b) return a;
    if (a.values.size + a.fns.size < b.values.size + b.fns.size) [a, b] = [b, a];
    for (const [slot, value] of b.values) {
      a.values.set(slot, value);
      if (HAS_GC) owners.set(slot, a.ref);
    }
    for (const [value, slot] of b.slots) a.slots.set(value, slot);
    for (const [slot, fn] of b.fns) a.fns.set(slot, fn);
    for (const slot of b.ledger.slots) a.ledger.slots.add(slot);
    b.ledger.slots.clear();
    b.values = b.slots = b.fns = null;
    b.into = a;
    return a;
  };
  const forget = (slot) => {
    const keeper = owners.get(slot)?.deref();
    owners.delete(slot);
    if (keeper === undefined) return;
    const k = root(keeper);
    const value = k.values.get(slot);
    k.values.delete(slot);
    k.ledger.slots.delete(slot);
    if (k.slots.get(value) === slot) k.slots.delete(value);
  };
  const reclaim = () => {
    if (owners.size < state.limit || state.converting > 0) return;
    for (const collect of [false, true]) {
      for (const slot of new Float64Array(N.Idle(collect))) forget(slot);
      if (owners.size * 2 <= state.limit) break;
    }
    state.limit = Math.max(FEWEST_HELD, owners.size * 2);
  };
  const hold = (keeper, value) => {
    const k = root(keeper);
    const shared = HAS_GC ? isObject(value) : !Object.is(value, -0);
    let slot = shared ? k.slots.get(value) : undefined;
    if (slot === undefined) {
      if (HAS_GC) reclaim();
      slot = N.Hold();
      k.values.set(slot, value);
      if (shared) k.slots.set(value, slot);
      if (HAS_GC) owners.set(slot, k.ref);
      k.ledger.slots.add(slot);
    }
    return slot;
  };
  const holdFn = (keeper, fn) => {
    const slot = state.nextFn++;
    root(keeper).fns.set(slot, fn);
    return slot;
  };

  const entity = (what, kind) => {
    const handles = state.handles[kind];
    const objects = identity[kind];
    const register = (object, handle, group) => {
      handles.set(object, handle);
      groups.set(object, group);
      objects.set(handle, new WeakRef(object));
      N.Retain(kind, handle);
      watch(object, { kind, handle, done: false });
      return object;
    };
    return {
      handles,
      register,
      handle(object) {
        const handle = handles.get(object);
        if (handle === undefined) throw new TypeError(`expected ${what}`);
        return handle;
      },
      wrap(handle, group, make) {
        const known = objects.get(handle)?.deref();
        if (known === undefined) return register(make(), handle, group);
        if (group !== undefined) join(group, groups.get(known));
        return known;
      },
    };
  };
  const functions = entity('an exported WebAssembly function', FUNC);
  const tables = entity('a WebAssembly.Table', TABLE);
  const memories = entity('a WebAssembly.Memory', MEMORY);
  const globals = entity('a WebAssembly.Global', GLOBAL);
  const tags = entity('a WebAssembly.Tag', TAG);
  const modules = entity('a WebAssembly.Module', MODULE);
  const exceptions = entity('a WebAssembly.Exception', EXN);
  const objects = entity('a WebAssembly object', OBJECT);
