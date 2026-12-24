
  const opaque = freeze(create(null));
  const readOnly = () => {
    throw new TypeError('script cannot change a WebAssembly object');
  };
  const OPAQUE = {
    setPrototypeOf: () => false,
    preventExtensions: () => false,
    defineProperty: () => false,
    has: () => false,
    get: () => undefined,
    set: readOnly,
    deleteProperty: readOnly,
  };
  const objectOf = (token, handle, group) => objects.wrap(handle, group, () => {
    const object = new Proxy(opaque, OPAQUE);
    state.tokens.set(object, token);
    return object;
  });

  const exceptionOf = (handle, group) =>
    exceptions.wrap(handle, group, () => create(Exception.prototype));
  const stopped = (text, group) => {
    const at = text.indexOf(':');
    const rest = text.slice(at + 1);
    switch (text.slice(0, at)) {
      case 'thrown': return lift(rest === '' ? null : Number(rest), group);
      case 'exn': return exceptionOf(Number(rest), group);
      case 'link': return new LinkError(rest);
      case 'stack': return new RangeError(rest);
      default: return new RuntimeError(rest);
    }
  };

  const shape = (type) => {
    const params = type.parameters.map(typeOf);
    const results = type.results.map(typeOf);
    const all = [...params, ...results];
    const crosses = all.every((type) => type.crosses);
    const plain = results.length < 2 && crosses && !all.some((type) => type.isRef);
    return { params, results, all, crosses, plain };
  };
  const received = (results, r, group) => {
    if (results.length === 0) return undefined;
    if (results.length === 1) return results[0].lift(r, group);
    return results.map((type, i) => type.lift(N.ResultAt(i), group));
  };
  const crossing = (list) => {
    const type = list.find(({ crosses }) => !crosses);
    if (type !== undefined) type.lift();
  };
  const exportedFunction = (handle, group) => functions.wrap(handle, group, () => {
    const sig = parse(N.Signature(handle));
    const { params, results, all, crosses, plain } = shape(sig);
    const f = (...args) => {
      if (!crosses) crossing(all);
      let r = false;
      try {
        if (plain) r = N.Call(TRAPPED, group.call, handle, ...args);
        if (r === false) r = N.Call(TRAPPED, group.call, handle, ...lowerAll(params, args, group));
      } finally {
        if (buffers.size > 0 || live.size > 0) sync();
      }
      if (r === TRAPPED) throw stopped(N.Stopped(), group);
      return plain ? r : received(results, r, group);
    };
    setPrototypeOf(f, WasmFunction.prototype);
    defineProperty(f, 'name', { value: String(sig.index ?? handle), configurable: true });
    defineProperty(f, 'length', { value: params.length, configurable: true });
    state.tokens.set(f, handle * TOKENS + FUNC_TOKEN);
    return f;
  });

  const raise = (error, group) => {
    if (!HAS_EXCEPTIONS) throw error;
    const handle = exceptions.handles.get(error);
    if (handle === undefined) {
      N.Throw(typeOf('externref').lower(error, group));
    } else {
      join(group, groups.get(error));
      N.Raise(handle);
    }
  };
  const trap = (error) => N.Trap(String(error.message));
  const scriptLink = (fn, type, pauses = false) =>
    ({ ...shape(type), fn, builtin: null, pauses, fail: raise });
  const builtinLink = (name) => ({ builtin: STRING_BUILTINS[name], fail: trap });
  const answered = (results, value, keeper) => {
    if (results.length === 0) return [];
    if (results.length === 1) return [results[0].lower(value, keeper)];
    const values = sequence(value, 'the results of a script function');
    if (values.length !== results.length) {
      throw new TypeError('a script function returned the wrong number of values');
    }
    return lowerAll(results, values, keeper);
  };
  const caller = (keeper) => (slot, ...args) => {
    const link = root(keeper).fns.get(slot);
    try {
      if (link.builtin !== null) return link.builtin(keeper, ...args);
      if (buffers.size > 0 || live.size > 0) sync();
      const { fn, pauses, results } = link;
      if (link.plain && !pauses) {
        const value = fn(...args);
        if (results.length === 0) return undefined;
        return typeof value === 'number' && results[0].js === 'number' ? value : results[0].lower(value);
      }
      if (pauses) mayPause();
      if (!link.crosses) crossing(link.all);
      const value = fn(...link.params.map((type, i) => type.lift(args[i], keeper)));
      if (pauses) return pauseFor(value, results);
      const answer = answered(results, value, keeper);
      if (results.length > 1) N.Stage(...answer);
      return answer[0];
    } catch (error) {
      return link.fail(error, keeper);
    }
  };

  function WasmFunction(type, fn) {
    if (new.target === undefined) throw new TypeError('WebAssembly.Function must be called with new');
    if (!isObject(type)) throw new TypeError('the function type must be an object');
    const parameters = typeList(type.parameters, 'parameters');
    const results = typeList(type.results, 'results');
    if (typeof fn !== 'function') throw new TypeError('the function must be callable');
    const group = new Keeper();
    const list = (names) => names.split(',').filter((name) => name !== '');
    const link = scriptLink(fn, { parameters: list(parameters), results: list(results) });
    return exportedFunction(N.FuncNew(parameters, results, holdFn(group, link)), group);
  }
  setPrototypeOf(WasmFunction.prototype, Function.prototype);
  defineProperty(WasmFunction.prototype, 'type', {
    value: function type() {
      const { parameters, results } = parse(N.Signature(functions.handle(this)));
      return { parameters, results };
    },
    writable: true,
    configurable: true,
  });
  defineProperty(WasmFunction, 'name', { value: 'Function' });
