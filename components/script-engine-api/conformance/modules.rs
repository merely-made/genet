use script_engine_api::{
    CallCx, ExportTarget, ImportPhase, ImportRequest, ModuleError, ScriptEngine, ScriptSource,
};

use super::Host;

pub fn requests_keep_their_order_and_details<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let module = host.module(
        "import first, { b } from 'a';
         export * from 'b';
         import 'a';
         import source code from 'c';
         import data from 'd' with { type: 'json' };
         export { first } from 'e';",
    );
    let requests = host
        .enter(move |cx| E::module_requests_from_call(cx, module))
        .unwrap();
    let plain = |specifier: &str| ImportRequest {
        specifier: specifier.to_owned(),
        ..ImportRequest::default()
    };
    assert_eq!(
        requests,
        [
            plain("a"),
            plain("b"),
            ImportRequest {
                phase: ImportPhase::Source,
                ..plain("c")
            },
            ImportRequest {
                attributes: vec![("type".to_owned(), "json".to_owned())],
                ..plain("d")
            },
            plain("e"),
        ]
    );
}

pub fn a_cycle_runs_once_in_order<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let modules = host.graph(&[
        ("entry", "import 'a'; import 'b'; log('entry');"),
        (
            "a",
            "import { b } from 'b'; export function early() { return 'early'; } log('a' + b);",
        ),
        (
            "b",
            "import { early } from 'a'; import 'c'; export const b = early(); log('b');",
        ),
        ("c", "log('c');"),
    ]);
    host.start(modules["entry"], "entry");
    host.pump();
    assert_eq!(host.lines(), "c,b,aearly,entry,entry done");
    host.start(modules["entry"], "again");
    host.start(modules["a"], "a");
    host.pump();
    assert_eq!(host.lines(), "again done,a done");
}

pub fn a_missing_export_is_a_syntax_error<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let modules = host.graph(&[
        ("entry", "import 'fine'; import { none } from 'empty';"),
        ("fine", "log('fine');"),
        ("empty", ""),
    ]);
    let first = host.link(modules["entry"]);
    host.thrown(first, "first");
    let second = host.link(modules["entry"]);
    host.thrown(second, "second");
    assert_eq!(
        host.eval("[first instanceof SyntaxError, second instanceof SyntaxError].join()"),
        "true,true"
    );
    host.start(modules["fine"], "fine");
    host.pump();
    assert_eq!(host.lines(), "fine,fine done");
}

pub fn a_request_without_an_answer_is_reported<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let modules = host.graph(&[("entry", "import 'a'; log('entry');"), ("a", "import 'b';")]);
    let entry = modules["entry"];
    assert!(matches!(host.link(entry), Err(ModuleError::Engine(_))));
    let (a, b) = (modules["a"], host.module(""));
    host.enter(move |cx| {
        assert!(matches!(
            E::answer_module_request_from_call(cx, a, 1, b),
            Err(ModuleError::NoSuchRequest(1))
        ));
        assert!(matches!(
            E::answer_module_request_from_call(cx, a, 0, b + 1),
            Err(ModuleError::NoSuchModule(id)) if id == b + 1
        ));
        E::answer_module_request_from_call(cx, a, 0, b).unwrap();
    });
    host.pump();
    host.start(entry, "entry");
    host.pump();
    assert_eq!(host.lines(), "entry,entry done");
}

pub fn a_thrown_value_keeps_its_identity<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let modules = host.graph(&[
        ("entry", "import 'thrower'; log('entry');"),
        (
            "thrower",
            "globalThis.thrown = { name: 'thrown' }; throw thrown;",
        ),
    ]);
    for name in ["entry", "thrower", "entry"] {
        host.start(modules[name], name);
        host.pump();
        assert_eq!(host.lines(), format!("{name} failed"));
        assert_eq!(host.eval("failure === thrown"), "true");
    }
}

pub fn importers_wait_for_top_level_await<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    host.eval("globalThis.gate = new Promise(resolve => { globalThis.open = resolve; });");
    let modules = host.graph(&[
        (
            "entry",
            "import { value } from 'slow'; import 'side'; log('entry ' + value);",
        ),
        ("slow", "export const value = await gate; log('slow');"),
        ("side", "log('side');"),
    ]);
    host.start(modules["entry"], "entry");
    host.pump();
    assert_eq!(host.lines(), "side");
    host.eval("open('opened')");
    host.pump();
    assert_eq!(host.lines(), "slow,entry opened,entry done");
}

pub fn a_namespace_is_live<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let modules = host.graph(&[
        (
            "a",
            "export let count = 1; export const add = () => { count += 1; }; export default 'd';",
        ),
        ("entry", "import * as ns from 'a'; globalThis.inner = ns;"),
    ]);
    let (a, entry) = (modules["a"], modules["entry"]);
    assert!(host.link(entry).is_ok());
    let early = host.enter(move |cx| E::module_namespace_from_call(cx, a).unwrap());
    host.engine.set_global("early", &early).unwrap();
    assert_eq!(
        host.eval("try { early.count } catch (error) { error.name }"),
        "ReferenceError"
    );
    host.start(entry, "entry");
    host.pump();
    let late = host.enter(move |cx| E::module_namespace_from_call(cx, a).unwrap());
    host.engine.set_global("late", &late).unwrap();
    assert_eq!(
        host.eval("late.add(); [early === late, inner === late, late.count, Object.keys(late)]"),
        "true,true,2,add,count,default"
    );
}

pub fn a_running_module_has_its_namespace<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let modules = host.graph(&[
        (
            "running",
            "export let early = 1; enter(); export let later = 2; log('ran');",
        ),
        (
            "entry",
            "import * as ns from 'running'; globalThis.ns = ns; log(ns.early + ns.later);",
        ),
    ]);
    let running = modules["running"];
    let seen = host.when_entered(move |cx| E::module_namespace_from_call(cx, running).unwrap());
    host.start(modules["entry"], "entry");
    host.pump();
    assert_eq!(host.lines(), "ran,3,entry done");
    let seen = seen
        .borrow_mut()
        .take()
        .expect("the module enters the host");
    host.engine.set_global("seen", &seen).unwrap();
    assert_eq!(host.eval("seen === ns"), "true");
}

pub fn exports_are_resolved_to_their_module<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let modules = host.graph(&[
        (
            "entry",
            "import { b as local } from 'b';
             import * as ns from 'b';
             import source code from 'b';
             export { local as again, ns, code };
             export * from 'b';
             export * from 'c';
             let own;
             export { own as 'its own' };",
        ),
        ("b", "export let b = 1; export const same = 1;"),
        ("c", "export const same = 2;"),
    ]);
    let (entry, b) = (modules["entry"], modules["b"]);
    let named = |module, name: &str| ExportTarget::Binding(module, name.to_owned());
    for (name, target) in [
        ("again", named(b, "b")),
        ("b", named(b, "b")),
        ("its own", named(entry, "own")),
        ("ns", ExportTarget::Namespace(b)),
        ("code", ExportTarget::Source(b)),
        ("same", ExportTarget::Ambiguous),
        ("none", ExportTarget::Missing),
        ("default", ExportTarget::Missing),
    ] {
        let found = host.enter(move |cx| E::module_export_from_call(cx, entry, name).unwrap());
        assert_eq!(found, target, "{name}");
    }
}

pub fn a_binding_can_be_cleared<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let modules = host.graph(&[
        ("host", "let e0 = 1, e1 = 2; export { e0 as x, e1 as y };"),
        (
            "entry",
            "import { x, y } from 'host'; globalThis.x = () => x; globalThis.y = () => y;",
        ),
    ]);
    host.start(modules["entry"], "entry");
    host.pump();
    let module = modules["host"];
    host.enter(move |cx| E::clear_module_binding_from_call(cx, module, "e0").unwrap());
    assert_eq!(
        host.eval("try { x() } catch (error) { [error.name, y()] }"),
        "ReferenceError,2"
    );
}

pub fn import_meta_gets_the_properties_of_the_host<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let modules = host.graph(&[
        (
            "entry",
            "import 'plain';
             const first = import.meta;
             log(Object.keys(first));
             log(first.url);
             log(first.resolve('x'));
             log(first === import.meta);
             log(Object.getPrototypeOf(first));",
        ),
        ("plain", "log(Object.keys(import.meta).length);"),
    ]);
    let resolve = host
        .engine
        .eval("(name => 'resolved ' + name)")
        .expect("a function");
    let entry = modules["entry"];
    host.enter(move |cx| {
        let url = cx.make_string("https://meta.test/entry.js").unwrap();
        let properties = vec![("url".to_owned(), url), ("resolve".to_owned(), resolve)];
        E::set_import_meta_from_call(cx, entry, properties).unwrap();
    });
    host.start(entry, "entry");
    host.pump();
    assert_eq!(
        host.lines(),
        "0,url,resolve,https://meta.test/entry.js,resolved x,true,null,entry done"
    );
}

pub fn a_source_is_imported_without_running_the_module<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let modules = host.graph(&[
        (
            "entry",
            "import source code from 'wasm'; log(code === globalThis.code);",
        ),
        ("wasm", "import 'nowhere'; log('ran');"),
        ("missing", "import source code from 'plain';"),
        ("plain", ""),
    ]);
    let constructor = host.enter(|cx| E::abstract_module_source_from_call(cx).unwrap());
    host.engine.set_global("Source", &constructor).unwrap();
    assert_eq!(
        host.eval(
            "const calls = [() => Source(), () => new Source()].map(call => {
                 try { call(); } catch (error) { return error.name; }
             });
             [Source.name, ...calls]"
        ),
        "AbstractModuleSource,TypeError,TypeError"
    );
    let code = host
        .engine
        .eval("globalThis.code = Object.create(Source.prototype)")
        .expect("an object");
    let wasm = modules["wasm"];
    host.enter(move |cx| E::set_module_source_from_call(cx, wasm, &code).unwrap());
    host.start(modules["entry"], "entry");
    host.pump();
    assert_eq!(host.lines(), "true,entry done");
    let missing = host.link(modules["missing"]);
    host.thrown(missing, "missing");
    assert_eq!(host.eval("missing.name"), "SyntaxError");
}

pub fn released_modules_are_collected<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let modules = host.graph(&[
        ("entry", "import { held } from 'a'; log(typeof held);"),
        (
            "a",
            "export const held = {}; globalThis.weak = new WeakRef(held);",
        ),
    ]);
    let (entry, a) = (modules["entry"], modules["a"]);
    host.start(entry, "entry");
    host.pump();
    assert_eq!(host.lines(), "object,entry done");
    host.eval("delete globalThis.promise;");
    assert_eq!(host.eval("typeof weak.deref()"), "object");
    host.enter(move |cx| E::release_module_from_call(cx, entry));
    host.pump();
    assert_eq!(host.eval("typeof weak.deref()"), "object");
    host.enter(move |cx| E::release_module_from_call(cx, a));
    host.pump();
    assert_eq!(host.eval("typeof weak.deref()"), "undefined");
    assert!(matches!(
        host.link(entry),
        Err(ModuleError::NoSuchModule(id)) if id == entry
    ));
}

pub fn a_discarded_realm_takes_its_modules_along<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let child = host.child();
    let module = host.module_in(
        child,
        "export const held = {}; log(held instanceof Object); globalThis.weak = new WeakRef(held);",
    );
    host.enter_realm(child, move |cx| {
        E::link_module_from_call(cx, module).unwrap();
        E::evaluate_module_from_call(cx, module).unwrap();
    });
    host.pump();
    assert_eq!(host.lines(), "true");
    let weak = host.engine.eval_in_realm(child, "weak").unwrap();
    host.engine.set_global("weak", &weak).unwrap();
    drop(weak);
    host.pump();
    assert_eq!(host.eval("typeof weak.deref()"), "object");
    host.engine.discard_realm(child).unwrap();
    host.pump();
    assert_eq!(host.eval("typeof weak.deref()"), "undefined");
    assert!(matches!(
        host.link(module),
        Err(ModuleError::NoSuchModule(id)) if id == module
    ));
}

pub fn a_parse_error_is_a_thrown_syntax_error<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let result = host.enter(|cx| {
        let source = ScriptSource {
            text: "export const broken = ;",
            url: Some("https://broken.test/a.js"),
            origin: Some(1),
        };
        E::create_module_from_call(cx, source).map(|_| ())
    });
    host.thrown(result, "error");
    assert_eq!(
        host.eval("[error instanceof SyntaxError, error.message.length > 0]"),
        "true,true"
    );
}
