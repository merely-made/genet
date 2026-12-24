use script_engine_api::ScriptEngine;

#[path = "support/network.rs"]
#[allow(dead_code)]
mod network;

use network::{File, Network, log, run};

const ATTEMPT: &str = "<script>
  function attempt(specifier) {
    return import(specifier).then(
      function(ns) { log.push('loaded'); return ns; },
      function(e) {
        var home = WebAssembly[e.constructor.name] === e.constructor ? 'WebAssembly.' : '';
        log.push(home + e.constructor.name);
        return e;
      });
  }
</script>";

fn wasm(text: &str) -> File {
    File::new("application/wasm", wat::parse_str(text).expect("wat"))
}

fn network(files: &[(&str, &str)]) -> std::rc::Rc<Network> {
    let net = Network::new(&[]);
    for (url, text) in files {
        let file = if url.ends_with(".wasm") {
            wasm(text)
        } else {
            File::script(text)
        };
        net.serve(url, file);
    }
    net
}

fn a_wasm_file_is_a_module_with_its_exports<E: ScriptEngine>() {
    let net = network(&[
        (
            "a.wasm",
            r#"(module
                 (func (export "add") (param i32 i32) (result i32)
                   (i32.add (local.get 0) (local.get 1)))
                 (memory (export "a memory") 1)
                 (table (export "table") 1 funcref)
                 (global (export "default") i64 (i64.const 7)))"#,
        ),
        (
            "a.js",
            "import seven, * as a from './a.wasm';
             import { add, 'a memory' as memory } from './a.wasm';
             log.push(Object.keys(a), add(2, 3), seven);
             log.push(memory instanceof WebAssembly.Memory, a.table instanceof WebAssembly.Table);
             try { a.add = 1; } catch (e) { log.push(e.name); }
             export { add } from './a.wasm';",
        ),
    ]);
    let mut rt = net.open::<E>("<script type=module src=a.js></script>");
    assert_eq!(
        log(&mut rt),
        "a memory,add,default,table | 5 | 7 | true | true | TypeError"
    );
    assert_eq!(
        run(
            &mut rt,
            "Promise.all([import('./a.js'), import('./a.wasm')])
               .then(function(ns) { log.push(ns[0].add === ns[1].add, ns[1].add.name); });",
        ),
        "true | 0"
    );
    assert_eq!(net.requested(), ["a.js", "a.wasm"]);
}

fn a_script_element_runs_a_wasm_file<E: ScriptEngine>() {
    let net = network(&[
        (
            "a.wasm",
            r#"(module
                 (import "./log.js" "note" (func $note (param i32)))
                 (func $start (call $note (i32.const 42)))
                 (start $start))"#,
        ),
        (
            "log.js",
            "log.push('log'); export function note(n) { log.push(n); }",
        ),
    ]);
    let mut rt = net.open::<E>(
        "<script>document.addEventListener('load', function(e) { log.push('load'); }, true);</script>
         <script type=module src=a.wasm></script>",
    );
    assert_eq!(log(&mut rt), "log | 42 | load");
}

fn exported_globals_are_values_that_stay_current<E: ScriptEngine>() {
    let net = network(&[
        (
            "counter.wasm",
            r#"(module
                 (import "./script.js" "before" (func $before))
                 (global $n (export "n") (mut i32) (i32.const 1))
                 (global $r (export "r") (mut externref) (ref.null extern))
                 (func (export "count") (call $before) (global.set $n (i32.add (global.get $n) (i32.const 1))))
                 (func (export "keep") (param externref)
                   (global.set $r (local.get 0)) (global.set $n (i32.const 90)) (call $before)))"#,
        ),
        (
            "script.js",
            "import { n } from './counter.wasm';
             export function before() { log.push('saw ' + n); }",
        ),
        (
            "again.wasm",
            r#"(module
                 (import "./counter.wasm" "n" (global $n (mut i32)))
                 (export "m" (global $n))
                 (func (export "set") (param i32) (global.set $n (local.get 0))))"#,
        ),
    ]);
    let mut rt = net.open::<E>(
        "<script type=module>
           import { n, r, count, keep } from './counter.wasm';
           import { m, set } from './again.wasm';
           import * as counter from './counter.wasm';
           count(); count();
           log.push(n, m);
           var thing = {};
           keep(thing);
           log.push(r === thing, n, m);
           set(5);
           log.push(n, m, counter.n);
           WebAssembly.namespaceInstance(counter).exports.n.value = 6;
           log.push(n, m);
         </script>",
    );
    assert_eq!(
        log(&mut rt),
        "saw 1 | saw 2 | 3 | 3 | saw 90 | true | 90 | 90 | 5 | 5 | 5 | 6 | 6"
    );
}

fn script_values_are_converted_like_an_import_object<E: ScriptEngine>() {
    let net = network(&[
        (
            "values.js",
            "export let number = 5, big = 6n, memory = new WebAssembly.Memory({ initial: 1 });
             export let global = new WebAssembly.Global({ value: 'i32', mutable: true }, 7);
             export let twice = function(x) { return 2 * x; };
             export function change() { number = 50; twice = null; global = null; }",
        ),
        (
            "a.wasm",
            r#"(module
                 (import "./values.js" "number" (global $number i32))
                 (import "./values.js" "big" (global $big i64))
                 (import "./values.js" "global" (global $global (mut i32)))
                 (import "./values.js" "twice" (func $twice (param i32) (result i32)))
                 (import "./values.js" "memory" (memory 1))
                 (func (export "sum") (result i32)
                   (i32.add (i32.add (global.get $number) (i32.wrap_i64 (global.get $big)))
                            (call $twice (global.get $global)))))"#,
        ),
        (
            "wrong.wasm",
            r#"(module (import "./values.js" "number" (func)))"#,
        ),
    ]);
    let mut rt = net.open::<E>(ATTEMPT);
    assert_eq!(
        run(
            &mut rt,
            "Promise.all([import('./a.wasm'), import('./values.js')]).then(function(ns) {
               log.push(ns[0].sum());
               ns[1].change();
               log.push(ns[0].sum());
             });",
        ),
        "25 | 25"
    );
    assert_eq!(
        run(&mut rt, "attempt('./wrong.wasm');"),
        "WebAssembly.LinkError"
    );
}

fn cycles_with_script_and_wasm<E: ScriptEngine>() {
    let net = network(&[
        (
            "top.js",
            "import { ask } from './low.wasm';
             export function answer() { return 42; }
             answer = function() { return 24; };
             log.push(ask());",
        ),
        (
            "low.wasm",
            r#"(module
                 (import "./top.js" "answer" (func $answer (result i32)))
                 (func (export "ask") (result i32) (call $answer)))"#,
        ),
        ("early.js", "import './early.wasm'; export let n = 1;"),
        (
            "early.wasm",
            r#"(module (import "./early.js" "n" (global i32)))"#,
        ),
        (
            "top.wasm",
            r#"(module
                 (import "./low.js" "n" (global $n i32))
                 (func (export "ask") (result i32) (global.get $n)))"#,
        ),
        (
            "low.js",
            "import { ask } from './top.wasm';
             export let n = 3;
             try { ask; } catch (e) { log.push(e.name); }",
        ),
        (
            "one.wasm",
            r#"(module (import "./two.wasm" "f" (func $f)) (export "f" (func $f)))"#,
        ),
        (
            "two.wasm",
            r#"(module (import "./one.wasm" "f" (func $f)) (export "f" (func $f)))"#,
        ),
    ]);
    let mut rt = net.open::<E>(ATTEMPT);
    for (call, answer) in [
        ("import('./top.js')", "42"),
        ("attempt('./early.js')", "ReferenceError"),
        (
            "import('./top.wasm').then(function(ns) { log.push(ns.ask()); })",
            "ReferenceError | 3",
        ),
        ("attempt('./one.wasm')", "WebAssembly.LinkError"),
    ] {
        assert_eq!(run(&mut rt, &format!("{call};")), answer, "{call}");
    }
}

fn faulty_wasm_files_reject_with_the_right_error<E: ScriptEngine>() {
    let net = network(&[
        (
            "missing.wasm",
            r#"(module (import "./empty.js" "f" (func)))"#,
        ),
        ("empty.js", ""),
        (
            "orphan.wasm",
            r#"(module (import "./nowhere.js" "f" (func)))"#,
        ),
        ("bare.wasm", r#"(module (import "bare" "f" (func)))"#),
        ("trap.wasm", "(module (func $f unreachable) (start $f))"),
        (
            "reserved-import.wasm",
            r#"(module (import "./empty.js" "wasm:f" (func)))"#,
        ),
        (
            "reserved-module.wasm",
            r#"(module (import "wasm-js:x" "f" (func)))"#,
        ),
        (
            "reserved-export.wasm",
            r#"(module (func (export "wasm-js:f")))"#,
        ),
        ("parent.js", "import './broken.wasm';"),
        ("reexport.js", "export { nothing } from './fine.wasm';"),
        ("fine.wasm", "(module)"),
    ]);
    net.serve(
        "broken.wasm",
        File::new("application/wasm", *b"\0asm\x01\0\0\0\xff"),
    );
    net.serve(
        "plain.wasm",
        File::new("application/octet-stream", *b"\0asm\x01\0\0\0"),
    );
    let mut rt = net.open::<E>(ATTEMPT);
    for (specifier, answer) in [
        ("fine.wasm", "loaded"),
        ("missing.wasm", "SyntaxError"),
        ("reexport.js", "SyntaxError"),
        ("orphan.wasm", "TypeError"),
        ("bare.wasm", "TypeError"),
        ("plain.wasm", "TypeError"),
        ("trap.wasm", "WebAssembly.RuntimeError"),
        ("broken.wasm", "WebAssembly.CompileError"),
        ("reserved-import.wasm", "WebAssembly.LinkError"),
        ("reserved-module.wasm", "WebAssembly.LinkError"),
        ("reserved-export.wasm", "WebAssembly.LinkError"),
    ] {
        assert_eq!(
            run(&mut rt, &format!("attempt('./{specifier}');")),
            answer,
            "{specifier}"
        );
    }
    assert_eq!(
        run(
            &mut rt,
            "Promise.all(['parent.js', 'broken.wasm', 'trap.wasm', 'trap.wasm'].map(function(file) {
               return import('./' + file).catch(function(error) { return error; });
             })).then(function(errors) {
               log.push(errors[0] === errors[1], errors[1] instanceof WebAssembly.CompileError);
               log.push(errors[2] === errors[3], errors[3] instanceof WebAssembly.RuntimeError);
             });",
        ),
        "true | true | true | true"
    );
}

fn a_source_import_gives_the_compiled_module<E: ScriptEngine>() {
    let net = network(&[
        (
            "a.wasm",
            r#"(module (import "./nowhere.js" "f" (func $f)) (func (export "run") (call $f)))"#,
        ),
        ("a.js", "import source a from './a.wasm'; export { a };"),
        ("b.js", "export let b = 1;"),
        ("static.js", "import source b from './b.js';"),
    ]);
    let mut rt = net.open::<E>(ATTEMPT);
    assert_eq!(
        run(
            &mut rt,
            "Promise.all([import('./a.js'), import.source('./a.wasm')]).then(async function(found) {
               var module = found[1];
               log.push(module === found[0].a, module instanceof WebAssembly.Module);
               var base = Object.getPrototypeOf(WebAssembly.Module);
               log.push(base.name, module instanceof base);
               log.push(WebAssembly.Module.exports(module)[0].name);
               var given = { './nowhere.js': { f: function() { log.push('ran'); } } };
               (await WebAssembly.instantiate(module, given)).exports.run();
             });",
        ),
        "true | true | AbstractModuleSource | true | run | ran"
    );
    assert_eq!(net.requested(), ["a.js", "a.wasm"]);
    assert_eq!(
        run(
            &mut rt,
            "import.source('./b.js').catch(function(e) { log.push(e.name); });
             attempt('./static.js');",
        ),
        "SyntaxError | SyntaxError"
    );
}

fn a_namespace_leads_to_its_instance<E: ScriptEngine>() {
    let net = network(&[
        (
            "a.wasm",
            r#"(module
                 (import "./early.js" "note" (func $note))
                 (func $start (call $note))
                 (func (export "f"))
                 (start $start))"#,
        ),
        (
            "early.js",
            "import * as a from './a.wasm';
             export function note() { attempt(); }
             function attempt() {
               try { WebAssembly.namespaceInstance(a); } catch (e) { log.push(e.name); }
             }",
        ),
    ]);
    let mut rt = net.open::<E>("");
    assert_eq!(
        run(
            &mut rt,
            "Promise.all([import('./a.wasm'), import('./early.js')]).then(function(ns) {
               var instance = WebAssembly.namespaceInstance(ns[0]);
               log.push(instance instanceof WebAssembly.Instance, instance.exports.f === ns[0].f);
               log.push(instance === WebAssembly.namespaceInstance(ns[0]));
               for (var wrong of [ns[1], {}, null, 1, 'x']) {
                 try { WebAssembly.namespaceInstance(wrong); } catch (e) { log.push(e.name); }
               }
             });",
        ),
        "ReferenceError | true | true | true | TypeError | TypeError | TypeError | TypeError | TypeError"
    );
}

fn wasm_modules_have_the_string_builtins<E: ScriptEngine>() {
    let net = network(&[(
        "a.wasm",
        r#"(module
             (import "wasm:js-string" "length" (func $length (param externref) (result i32)))
             (import "wasm:js/string" "test" (func $test (param externref) (result i32)))
             (import "wasm:js/string-constants" "caf\u{e9}" (global $word externref))
             (export "word" (global $word))
             (func (export "count") (result i32) (call $length (global.get $word)))
             (func (export "is") (param externref) (result i32) (call $test (local.get 0))))"#,
    )]);
    let mut rt = net.open::<E>("");
    assert_eq!(
        run(
            &mut rt,
            "import('./a.wasm').then(function(ns) {
               log.push(ns.word, ns.count(), ns.is('x'), ns.is(1));
             });",
        ),
        "caf\u{e9} | 4 | 1 | 0"
    );
    assert_eq!(net.requested(), ["a.wasm"]);
}

macro_rules! both {
    ($($case:ident),* $(,)?) => {
        mod boa {
            $(#[test] fn $case() { super::$case::<script_engine_boa::BoaEngine>(); })*
        }
        #[cfg(target_pointer_width = "64")]
        mod nova {
            $(#[test] fn $case() { super::$case::<script_engine_nova::NovaEngine>(); })*
        }
    };
}

both!(
    a_wasm_file_is_a_module_with_its_exports,
    a_script_element_runs_a_wasm_file,
    exported_globals_are_values_that_stay_current,
    script_values_are_converted_like_an_import_object,
    cycles_with_script_and_wasm,
    faulty_wasm_files_reject_with_the_right_error,
    a_source_import_gives_the_compiled_module,
    a_namespace_leads_to_its_instance,
    wasm_modules_have_the_string_builtins,
);
