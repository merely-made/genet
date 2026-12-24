use super::{Harness, has_wasm3};

const STRINGS: &str = r#"(module
  (type $chars (array (mut i16)))
  (import "wasm:js-string" "cast" (func $cast (param externref) (result (ref extern))))
  (import "wasm:js-string" "test" (func $test (param externref) (result i32)))
  (import "wasm:js-string" "fromCharCodeArray"
    (func $from (param (ref null $chars) i32 i32) (result (ref extern))))
  (import "wasm:js-string" "intoCharCodeArray"
    (func $into (param externref (ref null $chars) i32) (result i32)))
  (import "wasm:js-string" "fromCharCode" (func $unit (param i32) (result (ref extern))))
  (import "wasm:js-string" "fromCodePoint" (func $point (param i32) (result (ref extern))))
  (import "wasm:js-string" "charCodeAt" (func $charCodeAt (param externref i32) (result i32)))
  (import "wasm:js-string" "codePointAt" (func $codePointAt (param externref i32) (result i32)))
  (import "wasm:js-string" "length" (func $length (param externref) (result i32)))
  (import "wasm:js-string" "concat" (func $concat (param externref externref) (result (ref extern))))
  (import "wasm:js-string" "substring" (func $substring (param externref i32 i32) (result (ref extern))))
  (import "wasm:js-string" "equals" (func $equals (param externref externref) (result i32)))
  (import "wasm:js-string" "compare" (func $compare (param externref externref) (result i32)))
  (import "strings" "héllo" (global $hello (ref extern)))
  (export "cast" (func $cast)) (export "test" (func $test))
  (export "fromCharCode" (func $unit)) (export "fromCodePoint" (func $point))
  (export "charCodeAt" (func $charCodeAt)) (export "codePointAt" (func $codePointAt))
  (export "length" (func $length)) (export "concat" (func $concat))
  (export "substring" (func $substring)) (export "equals" (func $equals))
  (export "compare" (func $compare)) (export "hello" (global $hello))
  (export "from" (func $from))
  (func (export "copy") (param externref i32 i32 i32) (result externref)
    (local $chars (ref $chars))
    local.get 1 array.new_default $chars local.set $chars
    local.get 0 local.get $chars i32.const 0 call $into drop
    local.get $chars local.get 2 local.get 3 call $from))"#;

const INSTANCE: &str = "
  const caught = (f) => { try { return f(); } catch (e) { return e.name; } };
  const options = { builtins: ['js-string'], importedStringConstants: 'strings' };";

fn check<H: Harness>(body: &str, expected: &str) {
    let mut engine = H::with_module(STRINGS);
    if !has_wasm3() {
        assert_eq!(engine.run("return WebAssembly.validate(bytes);"), "false");
        return;
    }
    assert_eq!(engine.run(&format!("{INSTANCE}\n{body}")), expected);
}

pub fn string_builtins_do_what_strings_do<H: Harness>() {
    check::<H>(
        "const e = new WebAssembly.Instance(new WebAssembly.Module(bytes, options), {}).exports;
         const lone = '\\ud83d', smile = '\\ud83d\\ude00';
         return [e.hello.value, e.cast('a'), e.test('a'), e.test(1), e.test(null),
                 e.fromCharCode(0x10041), e.fromCodePoint(0x1f600) === smile,
                 e.charCodeAt(smile, 1).toString(16), e.codePointAt(smile, 0).toString(16),
                 e.length(smile), e.concat(lone, '\\ude00') === smile, e.substring('hello', 1, 3),
                 `<${e.substring('hello', 3, 1)}>`, e.substring('hello', 2, -1),
                 e.equals('a', 'a'), e.equals(null, null), e.equals('a', null), e.compare('a', 'b'),
                 e.compare('b', 'a'), e.compare('b', 'b'), e.copy('hello', 5, 1, 4),
                 e.copy(lone, 1, 0, 1) === lone].join('|');",
        "héllo|a|1|0|0|A|true|de00|1f600|2|true|el|<>|llo|1|1|0|-1|1|0|ell|true",
    );
}

pub fn string_builtins_trap_on_what_is_not_a_string<H: Harness>() {
    check::<H>(
        "const e = new WebAssembly.Instance(new WebAssembly.Module(bytes, options), {}).exports;
         return [() => e.cast(1), () => e.cast(null), () => e.length({}), () => e.concat('a', 1),
                 () => e.equals('a', 1), () => e.compare(null, 'a'), () => e.charCodeAt('a', 1),
                 () => e.charCodeAt('a', -1), () => e.fromCodePoint(0x110000), () => e.from(null, 0, 0),
                 () => e.copy('long', 2, 0, 1), () => e.copy('a', 1, 0, 2),
                 () => e.copy('ab', 2, 2, 1)].map(caught).join('|');",
        &["RuntimeError"; 13].join("|"),
    );
}

pub fn builtins_and_constants_are_asked_for_when_compiling<H: Harness>() {
    check::<H>(
        "const { Module, Instance, CompileError, validate } = WebAssembly;
         const imports = (options) => Module.imports(new Module(bytes, options)).length;
         const strings = { 'héllo': 'given' };
         const e = new Instance(new Module(bytes, { builtins: ['js-string'] }), { strings }).exports;
         return [imports(), imports({ builtins: ['js-string'] }), imports(options),
                 imports({ builtins: ['js/string', 'unknown'] }), e.hello.value,
                 validate(bytes, { builtins: ['js-string', 'js-string'] }),
                 caught(() => new Module(bytes, { builtins: ['js-string', 'js-string'] })),
                 validate(bytes, { importedStringConstants: 'wasm:js-string' }),
                 caught(() => new Module(bytes, 1)), caught(() => new Module(bytes, { builtins: 1 })),
                 caught(() => new Instance(new Module(bytes, options)))].join('|');",
        "14|1|0|14|given|false|CompileError|false|TypeError|TypeError|TypeError",
    );
}

pub fn a_builtin_of_the_wrong_type_does_not_validate<H: Harness>() {
    let mut engine = H::with_module(
        r#"(module (import "wasm:js-string" "length" (func (param externref) (result i64))))"#,
    );
    let out = engine.run(
        "return [WebAssembly.validate(bytes), WebAssembly.validate(bytes, { builtins: ['js-string'] })].join('|');",
    );
    assert_eq!(out, "true|false");
}

pub fn string_constants_work_as_plain_externrefs<H: Harness>() {
    let mut engine = H::with_module(
        r#"(module (import "'" "one" (global $one externref))
             (import "wasm:js-string" "length" (func $length (param externref) (result i32)))
             (export "one" (global $one))
             (func (export "size") (result i32) global.get $one call $length))"#,
    );
    let out = engine.run(
        "const options = { builtins: ['js-string'], importedStringConstants: \"'\" };
         const { exports } = new WebAssembly.Instance(new WebAssembly.Module(bytes, options), {});
         return [exports.one.value, exports.size()].join('|');",
    );
    assert_eq!(out, "one|3");
}
