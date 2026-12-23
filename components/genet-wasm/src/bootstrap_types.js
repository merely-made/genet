
  const MAX_PAGES = 65536;
  const MAX_PAGES_64 = 1n << 48n;
  const MAX_U64 = (1n << 64n) - 1n;
  const MAX_TABLE = 10000000;
  const MAX_I31 = 2 ** 30;
  const TOKENS = 8;
  const FUNC_TOKEN = 0, HOST_TOKEN = 1, I31_TOKEN = 2, STRUCT_TOKEN = 3, ARRAY_TOKEN = 4, EXN_TOKEN = 5;

  const { asIntN } = BigInt;
  const ordinary = Date.prototype[Symbol.toPrimitive];
  const toBigInt = (value) => {
    let v = value;
    if (isObject(v)) {
      const exotic = v[Symbol.toPrimitive];
      v = apply(exotic ?? ordinary, v, ['number']);
    }
    if (typeof v === 'number' || isObject(v)) throw new TypeError('expected a BigInt');
    return BigInt(v);
  };
  const enforceRange = (value, what) => {
    const n = trunc(+value);
    if (!(n >= 0 && n <= 0xffffffff)) throw new TypeError(`${what} is out of range`);
    return n + 0;
  };
  const sequence = (value, what) => {
    if (!isObject(value)) throw new TypeError(`${what} must be iterable`);
    return [...value];
  };
  const dictionary = (value, what) => {
    if (value === undefined || value === null) return {};
    if (!isObject(value)) throw new TypeError(`${what} must be an object`);
    return value;
  };

  const bits = (...kinds) => kinds.reduce((all, kind) => all | (1 << kind), 0);
  const ANY = bits(HOST_TOKEN, I31_TOKEN, STRUCT_TOKEN, ARRAY_TOKEN);
  const OBJECTS = bits(STRUCT_TOKEN, ARRAY_TOKEN);
  const HEAPS = {
    func: bits(FUNC_TOKEN), nofunc: 0,
    extern: ANY, noextern: 0,
    any: ANY, eq: ANY & ~bits(HOST_TOKEN), i31: bits(I31_TOKEN),
    struct: bits(STRUCT_TOKEN), array: bits(ARRAY_TOKEN), none: 0,
    exn: bits(EXN_TOKEN), noexn: 0,
  };
  const SHORT = {
    anyfunc: 'func', funcref: 'func', nullfuncref: 'nofunc',
    externref: 'extern', nullexternref: 'noextern',
    anyref: 'any', eqref: 'eq', i31ref: 'i31', structref: 'struct', arrayref: 'array', nullref: 'none',
    exnref: 'exn', nullexnref: 'noexn',
  };
  const readRef = (text) => {
    if (text in SHORT) return { nullable: true, heap: SHORT[text], concrete: false };
    const words = text.slice('(ref '.length, -1).split(' ');
    const nullable = words[0] === 'null';
    if (nullable) words.shift();
    return { nullable, heap: words[words.length - 1], concrete: words.length > 1 };
  };

  const tokenOf = (v) => {
    if (typeof v !== 'number') return state.tokens.get(v);
    const small = HAS_GC && v >= -MAX_I31 && v < MAX_I31 && Object.is(v, v | 0);
    return small ? v * TOKENS + I31_TOKEN : undefined;
  };
  const kindOf = (token) => token & (TOKENS - 1);
  const lift = (token, group) => {
    if (token === null) return null;
    const kind = kindOf(token);
    const n = (token - kind) / TOKENS;
    switch (kind) {
      case FUNC_TOKEN: return exportedFunction(n, group);
      case HOST_TOKEN: return root(group).values.get(n);
      case I31_TOKEN: return n;
      default: return objectOf(token, n, group);
    }
  };
  const refuse = (text) => () => {
    throw new TypeError(`${text} values cannot cross to or from script`);
  };
  const refType = (text) => {
    const { nullable, heap, concrete } = readRef(text);
    if (heap === 'exn' || heap === 'noexn') {
      return { text, crosses: false, isRef: true, lower: refuse(text), lift: refuse(text) };
    }
    const isFunc = heap === 'func' || heap === 'nofunc';
    const accepts = concrete && !isFunc ? HEAPS[heap] & OBJECTS : HEAPS[heap];
    const holds = (accepts & bits(HOST_TOKEN)) !== 0;
    const wrong = () => new TypeError(`the value does not belong to ${text}`);
    const lower = (v, group) => {
      if (v === null) {
        if (!nullable) throw wrong();
        return null;
      }
      const token = tokenOf(v);
      const kind = token === undefined ? HOST_TOKEN : kindOf(token);
      if (kind === HOST_TOKEN || (kind === FUNC_TOKEN && !isFunc)) {
        if (!holds) throw wrong();
        return hold(group, v) * TOKENS + HOST_TOKEN;
      }
      if ((accepts & (1 << kind)) === 0) throw wrong();
      if (concrete && !N.Matches(text, token)) throw wrong();
      join(group, groups.get(v));
      return token;
    };
    const initial = heap === 'extern' && nullable ? undefined : null;
    return { text, crosses: true, isRef: true, lower, lift, initial };
  };
  const same = (v) => v;
  const float = { crosses: true, isRef: false, lower: (v) => +v, lift: same, initial: 0, js: 'number' };
  const types = new Map([
    ['i32', { ...float, text: 'i32', lower: (v) => v | 0 }],
    ['i64', { ...float, text: 'i64', lower: (v) => asIntN(64, v), initial: 0n, js: 'bigint' }],
    ['f32', { ...float, text: 'f32' }],
    ['f64', { ...float, text: 'f64' }],
    ['v128', { text: 'v128', crosses: false, isRef: false, lower: refuse('v128'), lift: refuse('v128') }],
  ]);
  const typeOf = (text) => {
    let type = types.get(text);
    if (type === undefined) {
      type = refType(text);
      types.set(text, type);
    }
    return type;
  };
  const lowerAll = (list, values, group) => {
    if (HAS_GC) reclaim();
    state.converting++;
    try {
      const lowered = [];
      for (let i = 0; i < list.length; i++) lowered[i] = list[i].lower(values[i], group);
      return lowered;
    } finally {
      state.converting--;
    }
  };

  const VALUE_TYPES = ['i32', 'i64', 'f32', 'f64', 'v128', 'externref', 'anyfunc', 'funcref'];
  const TABLE_TYPES = ['externref', 'anyfunc', 'funcref'];
  const named = (names, value, what) => {
    const name = `${value}`;
    if (!names.includes(name)) throw new TypeError(`${what} must be one of ${names.join(', ')}`);
    return name;
  };
  const typeList = (value, what) =>
    sequence(value, what).map((name) => named(VALUE_TYPES, name, 'a value type')).join(',');

  const addressType = (value) => (value === undefined ? 'i32' : named(['i32', 'i64'], value, 'address'));
  const addressValue = (value, what, is64) => {
    if (!is64) return enforceRange(value, what);
    const n = toBigInt(value);
    if (n < 0n || n > MAX_U64) throw new TypeError(`${what} is out of range`);
    return n;
  };
  const limitArg = (n) => (n === undefined ? undefined : String(n));
  const countArg = (n) => (typeof n === 'bigint' ? Number(n < 2n ** 53n ? n : 2n ** 53n - 1n) : n);
  const sizeResult = (n, is64) => (is64 ? BigInt(n) : n);
  const reflect = (type) => {
    if (type.address !== 'i64') return type;
    const out = { ...type, minimum: BigInt(type.minimum) };
    if ('maximum' in type) out.maximum = BigInt(type.maximum);
    return out;
  };
  const limits = (descriptor, is64) => {
    const read = (name) => {
      const value = descriptor[name];
      return value === undefined ? undefined : addressValue(value, name, is64);
    };
    const initial = read('initial');
    const maximum = read('maximum');
    const minimum = read('minimum');
    if (initial !== undefined && minimum !== undefined) throw new TypeError('give initial or minimum, not both');
    const min = initial ?? minimum;
    if (min === undefined) throw new TypeError('initial is required');
    return { initial: min, maximum };
  };
