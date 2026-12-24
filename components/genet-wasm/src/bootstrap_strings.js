
  const { fromCharCode, fromCodePoint } = String;
  const { charCodeAt, codePointAt, substring } = String.prototype;
  const EXTERN = typeOf('externref');
  const isString = (v) => typeof v === 'string';
  const string = (token, group) => {
    const value = lift(token, group);
    if (!isString(value)) throw new RuntimeError('expected a string');
    return value;
  };
  const stringOrNull = (token, group) => (token === null ? null : string(token, group));
  const within = (value, index) => {
    if (index >>> 0 >= value.length) throw new RuntimeError('string index out of bounds');
    return index >>> 0;
  };
  const chars = (array) => {
    if (array === null) throw new RuntimeError('the array is null');
    return array;
  };
  const outside = () => new RuntimeError('array range out of bounds');

  const STRING_BUILTINS = {
    cast(group, token) {
      string(token, group);
      return token;
    },
    test: (group, token) => (isString(lift(token, group)) ? 1 : 0),
    fromCharCodeArray(group, array, start, end) {
      const value = N.ReadChars(chars(array), start >>> 0, end >>> 0);
      if (value === undefined) throw outside();
      return EXTERN.lower(value, group);
    },
    intoCharCodeArray(group, token, array, start) {
      const value = string(token, group);
      if (!N.WriteChars(chars(array), start >>> 0, value)) throw outside();
      return value.length;
    },
    fromCharCode: (group, code) => EXTERN.lower(fromCharCode(code), group),
    fromCodePoint(group, code) {
      if (code >>> 0 > 0x10ffff) throw new RuntimeError('not a code point');
      return EXTERN.lower(fromCodePoint(code), group);
    },
    charCodeAt(group, token, index) {
      const value = string(token, group);
      return apply(charCodeAt, value, [within(value, index)]);
    },
    codePointAt(group, token, index) {
      const value = string(token, group);
      return apply(codePointAt, value, [within(value, index)]);
    },
    length: (group, token) => string(token, group).length,
    concat: (group, a, b) => EXTERN.lower(string(a, group) + string(b, group), group),
    substring(group, token, start, end) {
      const value = string(token, group);
      const [from, to] = [start >>> 0, end >>> 0];
      const part = from > to || from > value.length ? '' : apply(substring, value, [from, to]);
      return EXTERN.lower(part, group);
    },
    equals: (group, a, b) => (stringOrNull(a, group) === stringOrNull(b, group) ? 1 : 0),
    compare(group, a, b) {
      const [x, y] = [string(a, group), string(b, group)];
      return x === y ? 0 : x < y ? -1 : 1;
    },
  };
