use super::{Harness, has_wasm3};

const OBJECTS: &str = r#"(module
  (type $point (struct (field (mut i32)) (field (mut i32))))
  (type $bytes (array (mut i8)))
  (type $adds (func (param i32) (result i32)))
  (global (export "handler") (mut (ref null $adds)) (ref.null $adds))
  (table (export "points") 2 (ref null $point))
  (func (export "point") (param i32 i32) (result (ref $point))
    local.get 0 local.get 1 struct.new $point)
  (func (export "x") (param (ref null $point)) (result i32) local.get 0 struct.get $point 0)
  (func (export "bytes") (param i32) (result (ref $bytes)) local.get 0 array.new_default $bytes)
  (func (export "any") (param anyref) (result anyref) local.get 0)
  (func (export "eq") (param eqref eqref) (result i32) local.get 0 local.get 1 ref.eq)
  (func (export "isPoint") (param anyref) (result i32) local.get 0 ref.test (ref $point))
  (func (export "small") (param externref) (result i32)
    local.get 0 any.convert_extern ref.cast (ref i31) i31.get_s)
  (func (export "aStruct") (param structref) (result structref) local.get 0)
  (func (export "sure") (param (ref extern)) (result (ref extern)) local.get 0)
  (func (export "call") (param i32) (result i32)
    local.get 0 global.get 0 call_ref $adds)
  (func (export "add") (type $adds) local.get 0 i32.const 10 i32.add)
  (func (export "other") (param i64)))"#;

const INSTANCE: &str = "
  const caught = (f) => { try { return f(); } catch (e) { return e.name; } };
  const { exports } = new WebAssembly.Instance(new WebAssembly.Module(bytes));";

fn check<H: Harness>(body: &str, expected: &str) {
    let mut engine = H::with_module(OBJECTS);
    if !has_wasm3() {
        assert_eq!(engine.run("return WebAssembly.validate(bytes);"), "false");
        return;
    }
    assert_eq!(engine.run(&format!("{INSTANCE}\n{body}")), expected);
}

pub fn a_wasm_object_is_one_opaque_script_object<H: Harness>() {
    check::<H>(
        "const p = exports.point(3, 4);
         const { getPrototypeOf, isExtensible, setPrototypeOf, freeze } = Object;
         return [typeof p, exports.any(p) === p, exports.x(p), getPrototypeOf(p), isExtensible(p),
                 p.x, 'x' in p, Reflect.ownKeys(p).length, caught(() => { p.x = 1; }),
                 caught(() => delete p.x), caught(() => setPrototypeOf(p, null)),
                 caught(() => freeze(p)), Reflect.defineProperty(p, 'x', { value: 1 }),
                 exports.point(3, 4) === p].join('|');",
        "object|true|3||false||false|0|TypeError|TypeError|TypeError|TypeError|false|false",
    );
}

pub fn a_reference_parameter_takes_only_its_type<H: Harness>() {
    check::<H>(
        "const p = exports.point(1, 2), b = exports.bytes(4);
         return [exports.isPoint(p), exports.isPoint(b), exports.x(p),
                 caught(() => exports.x(b)), caught(() => exports.x({})), caught(() => exports.x(5)),
                 caught(() => exports.x(null)), exports.aStruct(p) === p,
                 caught(() => exports.aStruct(b)), exports.eq(p, p), exports.eq(p, b),
                 caught(() => exports.eq(p, {})), caught(() => exports.sure(null)),
                 exports.sure('text')].join('|');",
        "1|0|1|TypeError|TypeError|TypeError|RuntimeError|true|TypeError|1|0|TypeError|TypeError|text",
    );
}

pub fn small_integers_cross_as_i31<H: Harness>() {
    check::<H>(
        "const { any, small, eq } = exports;
         const low = -(2 ** 30), high = 2 ** 30 - 1;
         return [small(5), small(low), small(high), caught(() => small(high + 1)),
                 caught(() => small(1.5)), any(low), any(high + 1), Object.is(any(-0), -0),
                 any('text'), any(undefined), eq(7, 7), eq(7, 8)].join('|');",
        "5|-1073741824|1073741823|RuntimeError|RuntimeError|-1073741824|1073741824|true|text||1|0",
    );
}

pub fn a_typed_function_reference_is_checked<H: Harness>() {
    check::<H>(
        "const { handler, add, other, call } = exports;
         const script = new WebAssembly.Function({ parameters: ['i32'], results: ['i32'] }, (x) => x * 2);
         const before = [handler.value, caught(() => call(1))];
         handler.value = add;
         const wasm = [handler.value === add, call(1)];
         handler.value = script;
         return [...before, ...wasm, call(4), caught(() => { handler.value = other; }),
                 caught(() => { handler.value = () => 1; }), handler.value === script].join('|');",
        "|RuntimeError|true|11|8|TypeError|TypeError|true",
    );
}

pub fn a_table_of_wasm_objects<H: Harness>() {
    check::<H>(
        "const { points, point, bytes: make, x } = exports;
         const p = point(9, 0);
         points.set(1, p);
         const grew = points.grow(1, p);
         points.set(0);
         return [points.get(0), points.get(1) === p, x(points.get(2)), grew, points.length,
                 caught(() => points.set(0, make(1))), caught(() => points.set(0, undefined))].join('|');",
        "|true|9|2|3|TypeError|TypeError",
    );
}

pub fn values_wasm_drops_are_let_go<H: Harness>() {
    let mut engine = H::with_module(
        r#"(module (func (export "id") (param externref) (result externref) local.get 0)
             (table (export "kept") 1 externref))"#,
    );
    let out = engine.run(
        "const { id, kept } = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;
         const first = { first: true };
         kept.set(0, first);
         let same = 0;
         for (let i = 0; i < 6000; i++) {
           const object = { i };
           if (id(object) === object && id(`${i}`) === `${i}`) same++;
         }
         return [same, kept.get(0) === first].join('|');",
    );
    assert_eq!(out, "6000|true");
    let held = engine.stats().externs;
    if has_wasm3() {
        assert!(held < 8_192, "{held} values are still held");
    } else {
        assert_eq!(held, 12_001, "without a collector the group keeps them all");
    }
}
