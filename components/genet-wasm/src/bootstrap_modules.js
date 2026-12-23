
  const quoted = JSON.stringify;
  const MODULE_OPTIONS = ['wasm:js/string-constants', 'js-string', 'js/string'];
  const refuseReserved = (what, name, prefixes) => {
    if (prefixes.some((prefix) => name.startsWith(prefix))) {
      throw new LinkError(`the ${what} name "${name}" is reserved`);
    }
  };
  const exportedGlobal = (global) => {
    const handle = globals.handle(global);
    const { type } = globalShape(global, handle);
    return { global, handle, type, group: groups.get(global) };
  };
  const readExport = ({ kind }, value) => {
    if (kind !== 'global') return value;
    const { handle, type, group } = exportedGlobal(value);
    return type.crosses ? type.lift(N.GlobalGet(handle), group) : undefined;
  };
  const moduleText = (external, exports) => {
    const list = (items, write) => items.map(write).join(', ');
    const lines = external.map(({ module, name }, i) =>
      `import { ${quoted(name)} as i${i} } from ${quoted(module)};`);
    lines.push(`const m = import.meta.m, v = m.run([${list(external, (_, i) => `() => i${i}`)}]);`);
    if (exports.length > 0) {
      lines.push(`let ${list(exports, (_, i) => `e${i} = v[${i}]`)};`);
      lines.push(`export { ${list(exports, ({ name }, i) => `e${i} as ${quoted(name)}`)} };`);
    }
    exports.forEach(({ kind, type }, i) => {
      if (kind !== 'global') return;
      if (!typeOf(type.value).crosses) lines.push(`m.hide(${i});`);
      else if (type.mutable) lines.push(`m.follow(${i}, (x) => { e${i} = x; });`);
    });
    return lines.join('\n');
  };

  const moduleScript = (bytes, page) => {
    const module = compileInto(create(Module.prototype), [bufferBytes(bytes), ...MODULE_OPTIONS]);
    const { imports, exports } = describe(module);
    const external = imports.filter(({ role }) => role === 'page');
    for (const { module, name } of external) {
      refuseReserved('import module', module, ['wasm-js:']);
      refuseReserved('import', name, ['wasm:', 'wasm-js:']);
    }
    for (const { name } of exports) refuseReserved('export', name, ['wasm:', 'wasm-js:']);

    const script = { instance: null, live: [], namespace: page.namespace, names: exports.map(({ name }) => name) };
    const exported = (at) => state.exports.get(script.instance)[script.names[at]];
    script.exported = exported;
    const held = new WeakRef(script);
    const run = (bindings) => {
      let next = 0;
      const read = ({ module, name }) => {
        const binding = bindings[next++];
        const found = page.find(module, name);
        if (found === undefined) return binding();
        if (found.script.instance === null) {
          throw new LinkError(`${module}.${name} comes from a WebAssembly module that has not run yet`);
        }
        return found.script.exported(found.at);
      };
      script.instance = instantiateRead(create(Instance.prototype), readImports(module, {}, read));
      return exports.map((exp, at) => readExport(exp, exported(at)));
    };
    const follow = (at, set) => {
      const followed = exportedGlobal(exported(at));
      script.live.push({ ...followed, set, last: N.GlobalGet(followed.handle) });
      live.add(held);
    };
    state.unnamed.add(held);
    return { script, source: module, text: moduleText(external, exports), meta: { run, follow, hide: page.hide } };
  };
  const pageModules = {
    script: moduleScript,
    is: (value) => modules.handles.has(value),
    copy: (module) => registerModule(create(Module.prototype), modules.handle(module), state.options.get(module)),
    pack: (module) => ({ bytes: N.ModuleBytes(modules.handle(module)), options: state.options.get(module) }),
    unpack: (bytes, options) => {
      const [constants, ...sets] = Array.from(options);
      return compileInto(create(Module.prototype), [bytes, constants ?? undefined, ...sets]);
    },
  };
  defineProperty(g, '__wasmModules', { value: pageModules, configurable: true });

  const scriptOf = (namespace) => {
    for (const held of state.unnamed) {
      const script = held.deref();
      const own = script?.namespace();
      if (script !== undefined && own === undefined) continue;
      state.unnamed.delete(held);
      if (own !== undefined) state.namespaces.set(own, script);
    }
    return isObject(namespace) ? state.namespaces.get(namespace) : undefined;
  };
