
  const accessor = (object, key) => Object.getOwnPropertyDescriptor(object, key);
  const lengthOf = (C) => accessor(C.prototype, 'byteLength').get;
  const LENGTHS = [ArrayBuffer, g.SharedArrayBuffer].filter((C) => C !== undefined).map(lengthOf);
  const isBuffer = (v) => isObject(v) && LENGTHS.some((length) => {
    try {
      apply(length, v, []);
      return true;
    } catch {
      return false;
    }
  });
  const bufferBytes = (source) => {
    if (ArrayBuffer.isView(source)) {
      return new Uint8Array(new Uint8Array(source.buffer, source.byteOffset, source.byteLength));
    }
    if (isBuffer(source)) return new Uint8Array(new Uint8Array(source));
    throw new TypeError('expected an ArrayBuffer or a view of one');
  };
  const wellFormed = (value) => `${value}`.toWellFormed();
  const compileOptions = (value) => {
    const options = dictionary(value, 'the compile options');
    const { builtins } = options;
    const sets = builtins === undefined ? [] : sequence(builtins, 'builtins').map(wellFormed);
    const constants = options.importedStringConstants ?? undefined;
    return [constants === undefined ? undefined : wellFormed(constants), ...sets];
  };
  const readModule = (bytes, options) => [bufferBytes(bytes), ...compileOptions(options)];
  const describe = (module) => parse(N.Describe(modules.handle(module)));

  const AbstractModuleSource = N.AbstractModuleSource();
  const sourceTag = accessor({
    get [Symbol.toStringTag]() {
      return modules.handles.has(this) ? 'WebAssembly.Module' : undefined;
    },
  }, Symbol.toStringTag);
  defineProperty(AbstractModuleSource.prototype, Symbol.toStringTag, { ...sourceTag, enumerable: false });

  const registerModule = (module, handle, options) => {
    state.options.set(module, options);
    return modules.register(module, handle);
  };
  const compileInto = (module, args) => {
    const handle = N.Compile(...args);
    if (typeof handle === 'string') throw new CompileError(handle);
    return registerModule(module, handle, args.slice(1));
  };
  class Module {
    constructor(bytes, options = undefined) {
      adopt(this, new.target, 'Module');
      compileInto(this, readModule(bytes, options));
    }
    static imports(module) {
      return describe(module).imports
        .filter(({ role }) => role === 'page')
        .map(({ module, name, kind, type }) => ({ module, name, kind, type: reflect(type) }));
    }
    static exports(module) {
      return describe(module).exports
        .map(({ name, kind, type }) => ({ name, kind, type: reflect(type) }));
    }
    static customSections(module, sectionName) {
      const handle = modules.handle(module);
      if (arguments.length < 2) throw new TypeError('a section name is required');
      const name = `${sectionName}`;
      const sections = [];
      for (let i = 0; ; i++) {
        const bytes = N.CustomSection(handle, name, i);
        if (bytes === undefined) return sections;
        sections.push(bytes);
      }
    }
  }
  setPrototypeOf(Module, AbstractModuleSource);
  setPrototypeOf(Module.prototype, AbstractModuleSource.prototype);

  const linkGlobal = ({ value: text, mutable }, value, where, group, temps) => {
    const type = typeOf(text);
    const wanted = text === 'i64' ? 'bigint' : 'number';
    if (!type.crosses || (!type.isRef && typeof value !== wanted)) {
      throw new LinkError(`${where} must be a WebAssembly.Global or a ${text}`);
    }
    if (mutable) throw new LinkError(`${where} is mutable, so it must be a WebAssembly.Global`);
    let token;
    try {
      token = type.lower(value, group);
    } catch (error) {
      throw error instanceof TypeError ? new LinkError(`${where}: ${error.message}`) : error;
    }
    const handle = N.GlobalNew(text, false, token);
    N.Retain(GLOBAL, handle);
    temps.push(handle);
    return `${GLOBAL}:${handle}`;
  };
  const ENTITIES = { function: functions, table: tables, memory: memories, global: globals, tag: tags };
  const linkImport = (imp, value, group, held, temps) => {
    const where = `${imp.module}.${imp.name}`;
    const handle = ENTITIES[imp.kind].handles.get(value);
    if (handle !== undefined) {
      join(group, groups.get(value));
      held.push(value);
      return `${KIND[imp.kind]}:${handle}`;
    }
    switch (imp.kind) {
      case 'function': {
        const suspending = state.suspending.get(value);
        const fn = suspending ?? value;
        if (typeof fn !== 'function') throw new LinkError(`${where} must be a function`);
        return `${SCRIPT}:${holdFn(group, scriptLink(fn, imp.type, suspending !== undefined))}`;
      }
      case 'global': return linkGlobal(imp.type, value, where, group, temps);
      case 'memory': throw new LinkError(`${where} must be a WebAssembly.Memory`);
      case 'table': throw new LinkError(`${where} must be a WebAssembly.Table`);
      default: throw new LinkError(`${where} must be a WebAssembly.Tag`);
    }
  };

  const exportObject = (instance, { name, kind }, group) => {
    const handle = N.ExportOf(instance, name, KIND[kind]);
    switch (kind) {
      case 'function': return exportedFunction(handle, group);
      case 'memory': return memories.wrap(handle, group, () => create(Memory.prototype));
      case 'table': return tables.wrap(handle, group, () => create(Table.prototype));
      case 'global': return globals.wrap(handle, group, () => create(Global.prototype));
      default: return tags.wrap(handle, undefined, () => create(Tag.prototype));
    }
  };

  const optionalObject = (importObject) => {
    if (importObject !== undefined && !isObject(importObject)) {
      throw new TypeError('the import object must be an object');
    }
  };
  const readFrom = (importObject) => ({ module, name }) => {
    const namespace = importObject[module];
    if (!isObject(namespace)) throw new TypeError(`import module "${module}" must be an object`);
    return namespace[name];
  };
  const readImports = (module, importObject, read = readFrom(importObject)) => {
    const handle = modules.handle(module);
    const { imports, exports } = parse(N.Describe(handle));
    optionalObject(importObject);
    if (imports.length > 0 && importObject === undefined) {
      throw new TypeError('the module has imports but no import object was given');
    }
    const group = new Keeper();
    const held = [module];
    const temps = [];
    try {
      const plan = imports.map((imp) => {
        const where = `${imp.module}.${imp.name}`;
        if (imp.role === 'constant') return linkGlobal(imp.type, imp.name, where, group, temps);
        if (imp.role === 'builtin') return `${SCRIPT}:${holdFn(group, builtinLink(imp.name))}`;
        return linkImport(imp, read(imp), group, held, temps);
      });
      return { handle, exports, plan, group, held, temps };
    } catch (error) {
      for (const temp of temps) release(GLOBAL, temp);
      throw error;
    }
  };
  const instantiateRead = (target, { handle, exports, plan, group, held, temps }) => {
    try {
      const instance = N.Instantiate(group.call, handle, plan.join(','));
      if (typeof instance === 'string') throw stopped(instance, group);
      const object = create(null);
      try {
        for (const exp of exports) object[exp.name] = exportObject(instance, exp, group);
      } finally {
        release(INSTANCE, instance);
      }
      state.exports.set(target, freeze(object));
      return target;
    } finally {
      sync();
      for (const temp of temps) release(GLOBAL, temp);
      held.length = 0;
    }
  };

  class Instance {
    constructor(module, importObject = undefined) {
      adopt(this, new.target, 'Instance');
      instantiateRead(this, readImports(module, importObject));
    }
    get exports() {
      const exports = state.exports.get(this);
      if (exports === undefined) throw new TypeError('expected a WebAssembly.Instance');
      return exports;
    }
  }

  const compile = (bytes, options, importObject) => new Promise((resolve) => {
    optionalObject(importObject);
    resolve(new Module(bytes, options));
  });
  const instantiateModule = (module, importObject) => {
    let read;
    try {
      read = readImports(module, importObject);
    } catch (error) {
      return Promise.reject(error);
    }
    return Promise.resolve().then(() => instantiateRead(create(Instance.prototype), read));
  };
  const namespace = {
    validate(bytes, options = undefined) {
      const handle = N.Compile(...readModule(bytes, options));
      if (typeof handle === 'string') return false;
      N.Retain(MODULE, handle);
      release(MODULE, handle);
      return true;
    },
    compile(bytes, options = undefined) {
      return compile(bytes, options);
    },
    instantiate(source, importObject = undefined, options = undefined) {
      if (modules.handles.has(source)) return instantiateModule(source, importObject);
      return compile(source, options, importObject)
        .then((module) => ({ module, instance: new Instance(module, importObject) }));
    },
    namespaceInstance(namespace) {
      const script = scriptOf(namespace);
      if (script === undefined) throw new TypeError('expected the namespace of a WebAssembly module');
      if (script.instance === null) throw new ReferenceError('the WebAssembly module has not run yet');
      return script.instance;
    },
  };

  const classes = { Module, Instance, Memory, Global, Table, Function: WasmFunction };
  if (HAS_EXCEPTIONS) {
    Object.assign(classes, { Tag, Exception });
    defineProperty(namespace, 'JSTag', accessor({ get JSTag() { return jsTag(); } }, 'JSTag'));
  }
  if (HAS_PAUSES) {
    Object.assign(classes, { Suspending });
    Object.assign(namespace, { promising });
  }
  const enumerable = (target, skip) => {
    for (const key of Object.getOwnPropertyNames(target)) {
      if (!skip.includes(key)) defineProperty(target, key, { enumerable: true });
    }
  };
  const label = (target, value) =>
    defineProperty(target, Symbol.toStringTag, { value, configurable: true });
  for (const [name, C] of Object.entries(classes)) {
    enumerable(C.prototype, ['constructor']);
    if (C !== WasmFunction) enumerable(C, ['length', 'name', 'prototype']);
    label(C.prototype, `WebAssembly.${name}`);
  }
  Object.assign(classes, { CompileError, LinkError, RuntimeError });
  if (HAS_PAUSES) Object.assign(classes, { SuspendError });
  state.realms.set(Object.prototype, classes);
  state.realms.set(Error.prototype, classes);
  for (const [name, value] of Object.entries(classes)) {
    defineProperty(namespace, name, { value, writable: true, configurable: true });
  }
  label(namespace, 'WebAssembly');
  defineProperty(g, 'WebAssembly', { value: namespace, writable: true, configurable: true });
})();
