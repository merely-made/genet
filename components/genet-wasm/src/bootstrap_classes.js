
  const shapes = new WeakMap();
  const shapeOf = (object, read) => {
    let shape = shapes.get(object);
    if (shape === undefined) {
      shape = read();
      shapes.set(object, shape);
    }
    return shape;
  };

  const bufferOf = (memory, resizable) => {
    const handle = memories.handle(memory);
    sync();
    const entry = buffers.get(handle);
    const old = entry?.ref.deref();
    if (old && (resizable === undefined || entry.resizable === resizable)) return old;
    const buffer = N.MemoryBuffer(handle, resizable === true);
    if (entry !== undefined) {
      buffers.delete(handle);
      if (old) N.Detach(old);
      if (entry.rec.live) {
        entry.rec.live = false;
        N.Release(BUFFER, handle, false);
      }
    }
    const rec = { kind: BUFFER, handle, live: true, done: false };
    N.Retain(BUFFER, handle);
    watch(buffer, rec);
    buffers.set(handle, { ref: new WeakRef(buffer), rec, resizable: resizable === true });
    groups.set(buffer, groups.get(memory));
    return buffer;
  };

  class Memory {
    constructor(descriptor) {
      adopt(this, new.target, 'Memory');
      if (!isObject(descriptor)) throw new TypeError('the memory descriptor must be an object');
      const is64 = addressType(descriptor.address) === 'i64';
      const { initial, maximum } = limits(descriptor, is64);
      if (descriptor.shared) throw new TypeError('shared memory is not supported yet');
      const cap = is64 ? MAX_PAGES_64 : MAX_PAGES;
      if (initial > cap || (maximum !== undefined && (maximum > cap || maximum < initial))) {
        throw new RangeError('invalid memory limits');
      }
      memories.register(this, N.MemoryNew(limitArg(initial), limitArg(maximum), is64), new Keeper());
    }
    grow(delta) {
      const handle = memories.handle(this);
      const is64 = shapeOf(this, () => parse(N.MemoryType(handle)).address === 'i64');
      const old = N.MemoryGrow(handle, countArg(addressValue(delta, 'delta', is64)));
      sync(handle);
      return sizeResult(old, is64);
    }
    get buffer() {
      return bufferOf(this);
    }
    toFixedLengthBuffer() {
      return bufferOf(this, false);
    }
    toResizableBuffer() {
      return bufferOf(this, true);
    }
    type() {
      return reflect(parse(N.MemoryType(memories.handle(this))));
    }
  }

  const globalShape = (global, handle) => shapeOf(global, () => {
    const { mutable, value } = parse(N.GlobalType(handle));
    return { mutable, type: typeOf(value) };
  });
  const readGlobal = (global) => {
    const handle = globals.handle(global);
    const { type } = globalShape(global, handle);
    if (!type.crosses) type.lift();
    return type.lift(N.GlobalGet(handle), groups.get(global));
  };
  class Global {
    constructor(descriptor, v = undefined) {
      adopt(this, new.target, 'Global');
      if (!isObject(descriptor)) throw new TypeError('the global descriptor must be an object');
      const mutable = Boolean(descriptor.mutable);
      const type = typeOf(named(VALUE_TYPES, descriptor.value, 'value'));
      if (!type.crosses) type.lower();
      const group = new Keeper();
      const value = type.lower(v === undefined ? type.initial : v, group);
      globals.register(this, N.GlobalNew(type.text, mutable, value), group);
    }
    get value() {
      return readGlobal(this);
    }
    set value(v) {
      const handle = globals.handle(this);
      const { mutable, type } = globalShape(this, handle);
      if (!mutable) throw new TypeError('the global is immutable');
      N.GlobalSet(handle, type.lower(v, groups.get(this)));
      if (live.size > 0) catchUp();
    }
    valueOf() {
      return readGlobal(this);
    }
    type() {
      return parse(N.GlobalType(globals.handle(this)));
    }
  }

  const tableShape = (table, handle) => shapeOf(table, () => {
    const { element, address } = parse(N.TableType(handle));
    return { type: typeOf(element), is64: address === 'i64' };
  });
  class Table {
    constructor(descriptor, value = undefined) {
      adopt(this, new.target, 'Table');
      if (!isObject(descriptor)) throw new TypeError('the table descriptor must be an object');
      const is64 = addressType(descriptor.address) === 'i64';
      const type = typeOf(named(TABLE_TYPES, descriptor.element, 'element'));
      const { initial, maximum } = limits(descriptor, is64);
      if (initial > MAX_TABLE || (maximum !== undefined && maximum < initial)) {
        throw new RangeError('invalid table limits');
      }
      const group = new Keeper();
      const init = type.lower(value === undefined ? type.initial : value, group);
      const handle = N.TableNew(type.text, limitArg(initial), limitArg(maximum), init, is64);
      tables.register(this, handle, group);
    }
    get length() {
      const handle = tables.handle(this);
      return sizeResult(N.TableLength(handle), tableShape(this, handle).is64);
    }
    get(index) {
      const handle = tables.handle(this);
      const { type, is64 } = tableShape(this, handle);
      const at = countArg(addressValue(index, 'index', is64));
      if (!type.crosses) type.lift();
      return type.lift(N.TableGet(handle, at), groups.get(this));
    }
    set(index, value = undefined) {
      const handle = tables.handle(this);
      const { type, is64 } = tableShape(this, handle);
      const at = countArg(addressValue(index, 'index', is64));
      const v = arguments.length < 2 ? type.initial : value;
      N.TableSet(handle, at, type.lower(v, groups.get(this)));
    }
    grow(delta, value = undefined) {
      const handle = tables.handle(this);
      const { type, is64 } = tableShape(this, handle);
      const by = countArg(addressValue(delta, 'delta', is64));
      const v = arguments.length < 2 ? type.initial : value;
      return sizeResult(N.TableGrow(handle, by, type.lower(v, groups.get(this))), is64);
    }
    type() {
      return reflect(parse(N.TableType(tables.handle(this))));
    }
  }

  const tagTypes = (handle) => parse(N.TagType(handle)).parameters.map(typeOf);
  class Tag {
    constructor(descriptor) {
      adopt(this, new.target, 'Tag');
      if (!isObject(descriptor)) throw new TypeError('the tag type must be an object');
      tags.register(this, N.TagNew(typeList(descriptor.parameters, 'parameters')));
    }
    type() {
      return parse(N.TagType(tags.handle(this)));
    }
  }
  const jsTag = () => tags.wrap(N.JsTag(), undefined, () => create(Tag.prototype));

  class Exception {
    constructor(exceptionTag, payload, options = undefined) {
      adopt(this, new.target, 'Exception');
      const tag = tags.handle(exceptionTag);
      const values = sequence(payload, 'the payload');
      const traceStack = Boolean(dictionary(options, 'the options').traceStack);
      const list = tagTypes(tag);
      if (list.length !== values.length) throw new TypeError('the payload does not fit the tag');
      crossing(list);
      const group = new Keeper();
      exceptions.register(this, N.ExnNew(tag, ...lowerAll(list, values, group)), group);
      if (traceStack) state.stacks.set(this, new Error().stack);
    }
    getArg(exceptionTag, index) {
      const handle = exceptions.handle(this);
      const tag = tags.handle(exceptionTag);
      const at = enforceRange(index, 'index');
      if (!N.ExnIs(handle, tag)) throw new TypeError('the exception has another tag');
      const list = tagTypes(tag);
      if (at >= list.length) throw new RangeError('the exception has no such argument');
      if (!list[at].crosses) list[at].lift();
      return list[at].lift(N.ExnField(handle, at), groups.get(this));
    }
    is(exceptionTag) {
      return N.ExnIs(exceptions.handle(this), tags.handle(exceptionTag));
    }
    get stack() {
      exceptions.handle(this);
      return state.stacks.get(this);
    }
  }
