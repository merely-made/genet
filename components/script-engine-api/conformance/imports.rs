use std::cell::RefCell;
use std::rc::Rc;

use script_engine_api::{
    CallCx, ImportAnswer, ImportCall, ImportPhase, MAIN_REALM, ModuleError, NativeErrorKind,
    ScriptEngine, ScriptSource,
};

use super::Host;

type Calls = Rc<RefCell<Vec<ImportCall>>>;

fn keep_calls<E: ScriptEngine + 'static>(host: &mut Host<E>) -> Calls {
    let calls = Calls::default();
    let kept = calls.clone();
    host.on_import(move |call| {
        kept.borrow_mut().push(call);
        ImportAnswer::Later
    });
    calls
}

fn take(calls: &Calls, specifier: &str) -> ImportCall {
    let index = calls
        .borrow()
        .iter()
        .position(|call| call.request.specifier == specifier)
        .unwrap_or_else(|| panic!("no import of {specifier}"));
    calls.borrow_mut().remove(index)
}

const REPORT: &str = "globalThis.show = promise => promise.then(
         value => { globalThis.imported = value; log('got ' + Object.keys(value)); },
         error => { globalThis.failure = error; log(error.name + ': ' + error.message); });";

pub fn an_import_is_answered_at_once<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    host.eval(REPORT);
    let modules = host.graph(&[
        ("a", "import 'b'; export const a = 1; log('a');"),
        ("b", "log('b');"),
        (
            "thrower",
            "globalThis.thrown = new Error('thrown'); throw thrown;",
        ),
        ("unlinked", "import { none } from 'b';"),
    ]);
    host.on_import(move |call| ImportAnswer::Module(modules[&call.request.specifier]));
    host.eval("show(import('a')); log('sync');");
    host.pump();
    assert_eq!(host.lines(), "sync,b,a,got a");
    host.eval("const before = imported; show(import('a').then(ns => { log(ns === before); return ns; }));");
    host.pump();
    assert_eq!(host.lines(), "true,got a");
    host.eval("show(import('thrower'));");
    host.pump();
    assert_eq!(host.lines(), "Error: thrown");
    assert_eq!(host.eval("failure === thrown"), "true");
    host.eval("import('unlinked').catch(error => log(error instanceof SyntaxError));");
    host.pump();
    assert_eq!(host.lines(), "true");
}

pub fn an_import_is_answered_later<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    host.eval(REPORT);
    let calls = keep_calls(&mut host);
    host.eval("show(import('a')); show(import('b')); log('sync');");
    host.pump();
    assert_eq!(host.lines(), "sync");
    let modules = host.graph(&[
        ("a", "export const a = 1; log('a');"),
        ("b", "export const b = 1; log('b');"),
    ]);
    for name in ["b", "a"] {
        let (token, module) = (take(&calls, name).token, modules[name]);
        host.enter(move |cx| E::finish_import_from_call(cx, token, Ok(module)).unwrap());
        assert_eq!(host.lines(), "");
        host.pump();
        assert_eq!(host.lines(), format!("{name},got {name}"));
        host.enter(move |cx| {
            assert!(matches!(
                E::finish_import_from_call(cx, token, Ok(module)),
                Err(ModuleError::NoSuchImport(open)) if open == token
            ));
        });
    }
}

pub fn a_refused_import_gets_an_error_of_its_realm<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let child = host.child();
    let realms = Rc::new(RefCell::new(Vec::new()));
    let seen = realms.clone();
    host.on_import(move |call| {
        seen.borrow_mut().push(call.realm);
        ImportAnswer::Fail(NativeErrorKind::TypeError, "no such module".to_owned())
    });
    let source = "import('a').catch(error => log(error instanceof TypeError && error.message));";
    host.eval_in(child, source);
    host.eval(source);
    host.pump();
    assert_eq!(host.lines(), "no such module,no such module");
    assert_eq!(*realms.borrow(), [child, MAIN_REALM]);
}

pub fn an_import_can_reject_with_a_value<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    host.eval(REPORT);
    let value = host
        .engine
        .eval("globalThis.kept = { name: 'kept', message: 'value' }")
        .expect("an object");
    let value = RefCell::new(Some(value));
    host.on_import(move |_| match value.borrow_mut().take() {
        Some(value) => ImportAnswer::Throw(value),
        None => ImportAnswer::Later,
    });
    host.eval("show(import('a'));");
    host.pump();
    assert_eq!(host.lines(), "kept: value");
    assert_eq!(host.eval("failure === kept"), "true");
    let calls = keep_calls(&mut host);
    host.eval("globalThis.failure = null; show(import('b'));");
    let token = take(&calls, "b").token;
    let value = host.engine.eval("kept").expect("an object");
    host.enter(move |cx| E::finish_import_from_call(cx, token, Err(&value)).unwrap());
    host.pump();
    assert_eq!(host.lines(), "kept: value");
    assert_eq!(host.eval("failure === kept"), "true");
}

pub fn both_answers_take_the_same_number_of_turns<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    host.eval(
        "globalThis.count = () => {
             let turn = Promise.resolve();
             for (let index = 1; index < 6; index += 1) turn = turn.then(() => log(index));
         };",
    );
    let module = host.module("log('run');");
    host.on_import(move |_| ImportAnswer::Module(module));
    host.eval("import('a').then(() => log('got')); count();");
    host.pump();
    assert_eq!(host.lines(), "run,1,2,got,3,4,5");
    let module = host.module("log('run');");
    let calls = keep_calls(&mut host);
    host.eval("import('a').then(() => log('got'));");
    host.pump();
    let token = take(&calls, "a").token;
    host.enter(move |cx| {
        E::finish_import_from_call(cx, token, Ok(module)).unwrap();
        E::run_script_from_call(
            cx,
            ScriptSource {
                text: "count()",
                ..ScriptSource::default()
            },
        )
        .map(|_| ())
        .unwrap();
    });
    host.pump();
    assert_eq!(host.lines(), "run,1,2,got,3,4,5");
}

pub fn an_import_knows_where_its_code_comes_from<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let calls = keep_calls(&mut host);
    host.enter(|cx| {
        let script = ScriptSource {
            text: "import('script');
                   globalThis.later = () => import('later');
                   Function('return import(`made`)')();
                   (0, eval)('import(`indirect`)');
                   eval('import(`direct`)');",
            url: Some("https://origin.test/script.js"),
            origin: Some(7),
        };
        E::run_script_from_call(cx, script).unwrap();
        let module = ScriptSource {
            text: "import('module'); globalThis.kept = () => import('kept');",
            url: Some("https://origin.test/module.js"),
            origin: Some(8),
        };
        let module = E::create_module_from_call(cx, module).unwrap();
        E::link_module_from_call(cx, module).unwrap();
        E::evaluate_module_from_call(cx, module).unwrap();
        E::release_module_from_call(cx, module);
    });
    host.pump();
    host.eval("later(); kept(); import('plain');");
    host.enter(|cx| {
        let script = ScriptSource {
            text: "later(); import('nameless');",
            ..ScriptSource::default()
        };
        E::run_script_from_call(cx, script).unwrap();
    });
    let origins: Vec<(String, Option<u64>)> = calls
        .borrow()
        .iter()
        .map(|call| (call.request.specifier.clone(), call.origin))
        .collect();
    let expected = [
        ("script", Some(7)),
        ("made", Some(7)),
        ("indirect", Some(7)),
        ("direct", Some(7)),
        ("module", Some(8)),
        ("later", Some(7)),
        ("kept", Some(8)),
        ("plain", None),
        ("later", Some(7)),
        ("nameless", None),
    ];
    assert_eq!(
        origins,
        expected.map(|(specifier, origin)| (specifier.to_owned(), origin))
    );
}

pub fn an_import_carries_attributes_and_phase<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let calls = keep_calls(&mut host);
    host.eval("import('a', { with: { type: 'json' } }); import.source('b');");
    let call = take(&calls, "a");
    assert_eq!(call.request.phase, ImportPhase::Evaluation);
    assert_eq!(
        call.request.attributes,
        [("type".to_owned(), "json".to_owned())]
    );
    let call = take(&calls, "b");
    assert_eq!(call.request.phase, ImportPhase::Source);
    assert!(call.request.attributes.is_empty());
    assert!(calls.borrow().is_empty());
}

pub fn an_import_of_a_source_gets_the_object<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    host.eval(REPORT);
    let modules = host.graph(&[("wasm", "import 'nowhere'; log('ran');"), ("plain", "")]);
    let code = host
        .engine
        .eval("globalThis.code = { code: 1 }")
        .expect("an object");
    let wasm = modules["wasm"];
    host.enter(move |cx| E::set_module_source_from_call(cx, wasm, &code).unwrap());
    host.on_import(move |call| ImportAnswer::Module(modules[&call.request.specifier]));
    host.eval("show(import.source('wasm'));");
    host.pump();
    assert_eq!(host.lines(), "got code");
    assert_eq!(host.eval("imported === code"), "true");
    host.eval("import.source('plain').catch(error => log(error.name));");
    host.pump();
    assert_eq!(host.lines(), "SyntaxError");
}

pub fn an_open_import_dies_with_its_realm<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let calls = keep_calls(&mut host);
    let child = host.child();
    host.eval_in(child, "import('a').finally(() => log('settled'));");
    host.engine.discard_realm(child).unwrap();
    let token = take(&calls, "a").token;
    let module = host.module("log('ran');");
    host.enter(move |cx| {
        assert!(matches!(
            E::finish_import_from_call(cx, token, Ok(module)),
            Err(ModuleError::NoSuchImport(_))
        ));
    });
    host.pump();
    assert_eq!(host.lines(), "");
}

pub fn scripts_share_their_top_level_declarations<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let value = host.enter(|cx| {
        let script = |text| ScriptSource {
            text,
            url: Some("https://script.test/a.js"),
            origin: Some(1),
        };
        E::run_script_from_call(cx, script("let one = 1; var two = this === globalThis;")).unwrap();
        let value =
            E::run_script_from_call(cx, script("[one, two, typeof globalThis.one]")).unwrap();
        let again = E::run_script_from_call(cx, script("log('no'); let one = 2;"));
        let Err(ModuleError::Thrown(error) | ModuleError::Unparsed(error)) = again else {
            panic!("a second declaration should fail");
        };
        assert!(
            cx.value_to_string(&error)
                .unwrap()
                .starts_with("SyntaxError")
        );
        cx.value_to_string(&value).unwrap()
    });
    assert_eq!(value, "1,true,undefined");
    assert_eq!(host.lines(), "");
}

pub fn a_script_error_is_the_thrown_value<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    for (text, parses, check) in [
        (
            "globalThis.thrown = {}; throw thrown;",
            true,
            "error === globalThis.thrown",
        ),
        ("none", true, "error instanceof ReferenceError"),
        (
            "eval('const broken = ;')",
            true,
            "error instanceof SyntaxError",
        ),
        ("const broken = ;", false, "error instanceof SyntaxError"),
        ("throw null", true, "error === null"),
    ] {
        let result = host.enter(move |cx| {
            let script = ScriptSource {
                text,
                ..ScriptSource::default()
            };
            E::run_script_from_call(cx, script).map(|_| ())
        });
        let (parsed, error) = match result {
            Err(ModuleError::Thrown(error)) => (true, error),
            Err(ModuleError::Unparsed(error)) => (false, error),
            _ => panic!("{text} should fail"),
        };
        assert_eq!(parsed, parses, "{text}");
        host.engine.set_global("error", &error).unwrap();
        assert_eq!(host.eval(check), "true", "{text}");
    }
}

pub fn errors_are_made_in_the_current_realm<E: ScriptEngine + 'static>() {
    let mut host = Host::<E>::new();
    let child = host.child();
    for kind in [
        NativeErrorKind::Error,
        NativeErrorKind::AggregateError,
        NativeErrorKind::EvalError,
        NativeErrorKind::RangeError,
        NativeErrorKind::ReferenceError,
        NativeErrorKind::SyntaxError,
        NativeErrorKind::TypeError,
        NativeErrorKind::URIError,
    ] {
        for realm in [MAIN_REALM, child] {
            let error = host.enter_realm(realm, move |cx| {
                E::make_error_from_call(cx, kind, "made here").unwrap()
            });
            host.engine
                .set_global_in_realm(realm, "error", &error)
                .unwrap();
            let name = kind.name();
            let check = format!(
                "[Object.getPrototypeOf(error) === {name}.prototype, error.message, 'stack' in error]"
            );
            assert_eq!(host.eval_in(realm, &check), "true,made here,true", "{name}");
        }
    }
}
