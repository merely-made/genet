use script_engine_api::ExecutionObservation::{self, Completed, Failed, Pending};
use script_engine_api::{ExecutionPhase, NativeErrorKind, RealmError, ScriptEngine};
use script_runtime_api::{ModuleRun, Runtime};

#[path = "support/network.rs"]
mod network;

use network::{File, Network, log, read, resolve};

fn start<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) -> ModuleRun {
    let realm = rt.top_realm();
    rt.start_module(realm, source, &resolve("main.js"))
        .expect(source)
}

fn state<E: ScriptEngine>(rt: &mut Runtime<E>, run: ModuleRun) -> (ExecutionObservation, String) {
    let observed = rt.observe_module(run);
    let thrown = observed
        .thrown
        .map(|error| rt.value_to_string(&error).expect("text"));
    (observed.observation, thrown.unwrap_or_default())
}

fn completed() -> (ExecutionObservation, String) {
    (Completed, String::new())
}

fn a_module_whose_files_are_there_finishes_at_once<E: ScriptEngine>() {
    let net = Network::new(&[("dep.js", "export const answer = 42; log.push('dep');")]);
    let mut rt = net.page::<E>();
    let run = start(
        &mut rt,
        "import { answer } from './dep.js';
         import * as self from './main.js';
         export const mine = 'mine';
         log.push(answer, self.mine, import.meta.url);",
    );
    assert_eq!(state(&mut rt, run), completed());
    assert_eq!(
        log(&mut rt),
        "dep | 42 | mine | https://page.test/dir/main.js"
    );
    assert_eq!(net.requested(), ["dep.js"]);
}

fn a_failure_names_its_phase<E: ScriptEngine>() {
    let net = Network::new(&[
        ("broken.js", "let let = 1;"),
        ("empty.js", ""),
        ("throws.js", "throw new RangeError('deep');"),
    ]);
    let mut rt = net.page::<E>();
    let missing = "TypeError: Failed to load the module https://page.test/dir/not-there.js \
                   (from https://page.test/dir/main.js): the request failed";
    for (source, phase, native_error, text) in [
        (
            "let let = 1;",
            ExecutionPhase::Parse,
            Some(NativeErrorKind::SyntaxError),
            "SyntaxError: ",
        ),
        (
            "import './broken.js';",
            ExecutionPhase::Resolution,
            Some(NativeErrorKind::SyntaxError),
            "SyntaxError: ",
        ),
        (
            "import { missing } from './empty.js';",
            ExecutionPhase::Resolution,
            Some(NativeErrorKind::SyntaxError),
            "SyntaxError: ",
        ),
        (
            "import 'bare';",
            ExecutionPhase::Resolution,
            Some(NativeErrorKind::TypeError),
            "TypeError: ",
        ),
        (
            "import './not-there.js';",
            ExecutionPhase::Load,
            Some(NativeErrorKind::TypeError),
            missing,
        ),
        (
            "import './throws.js';",
            ExecutionPhase::Runtime,
            Some(NativeErrorKind::RangeError),
            "RangeError: deep",
        ),
        ("throw 'text';", ExecutionPhase::Runtime, None, "text"),
        (
            "await 0; throw new URIError('after');",
            ExecutionPhase::Runtime,
            Some(NativeErrorKind::URIError),
            "URIError: after",
        ),
    ] {
        let run = start(&mut rt, source);
        let (observation, thrown) = state(&mut rt, run);
        let failed = Failed {
            phase,
            native_error,
        };
        assert_eq!(observation, failed, "{source}");
        assert!(thrown.starts_with(text), "{source}: {thrown}");
        rt.leave_module(run);
        rt.run_event_loop(50).expect("tasks");
        assert_eq!(log(&mut rt), "", "{source}: the host has the error");
    }
}

fn a_module_can_wait<E: ScriptEngine>() {
    let net = Network::new(&[]);
    let mut rt = net.page::<E>();
    let run = start(
        &mut rt,
        "await new Promise(done => setTimeout(done, 5)); log.push('ran');",
    );
    assert_eq!(state(&mut rt, run), (Pending, String::new()));
    rt.run_event_loop(50).expect("tasks");
    assert_eq!(state(&mut rt, run), completed());
    assert_eq!(log(&mut rt), "ran");
}

fn files_can_come_later<E: ScriptEngine>() {
    let net = Network::new(&[
        ("a.js", "export const n = 1; import './b.js';"),
        ("b.js", "log.push('b');"),
    ]);
    net.answers_later.set(true);
    let mut rt = net.page::<E>();
    let run = start(
        &mut rt,
        "import { n } from './a.js'; import './missing.js'; log.push(n);",
    );
    net.serve("missing.js", File::script("log.push('found');"));
    for url in ["missing.js", "a.js"] {
        assert_eq!(state(&mut rt, run), (Pending, String::new()), "{url}");
        net.answer(&mut rt, url);
    }
    assert_eq!(state(&mut rt, run), (Pending, String::new()));
    assert_eq!(log(&mut rt), "");
    net.answer(&mut rt, "b.js");
    assert_eq!(state(&mut rt, run), completed());
    assert_eq!(log(&mut rt), "b | found | 1");
}

fn the_page_hears_what_the_host_did_not_wait_for<E: ScriptEngine>() {
    let net = Network::new(&[("late.js", "")]);
    let mut rt = net.page::<E>();
    let run = start(
        &mut rt,
        "await new Promise(done => setTimeout(done, 5)); throw new Error('late');",
    );
    rt.leave_module(run);
    rt.run_event_loop(50).expect("tasks");
    assert_eq!(log(&mut rt), "uncaught Error: late");

    net.answers_later.set(true);
    let run = start(&mut rt, "import './late.js'; throw new Error('after');");
    rt.leave_module(run);
    net.answer(&mut rt, "late.js");
    assert_eq!(log(&mut rt), "uncaught Error: after");

    let run = start(&mut rt, "import './gone.js';");
    rt.leave_module(run);
    net.answer(&mut rt, "gone.js");
    assert_eq!(log(&mut rt), "");
    let console = rt.host().borrow().console.join("\n");
    assert!(console.contains("dir/gone.js"), "{console}");
}

fn an_address_can_be_used_again<E: ScriptEngine>() {
    let net = Network::new(&[("dep.js", "log.push('dep');")]);
    let mut rt = net.page::<E>();
    for n in [1, 2] {
        let run = start(
            &mut rt,
            &format!(
                "import './dep.js'; import * as self from './main.js'; export const n = {n};
                 log.push(self.n);"
            ),
        );
        assert_eq!(state(&mut rt, run), completed());
        rt.leave_module(run);
    }
    assert_eq!(log(&mut rt), "dep | 1 | 2");
    assert_eq!(net.requested(), ["dep.js"]);
}

fn a_module_runs_in_the_page_it_was_given<E: ScriptEngine>() {
    let net = Network::new(&[]);
    let mut rt = net.open::<E>("<body><iframe srcdoc='<p>'></iframe></body>");
    let top = rt.top_realm();
    let (_, frame) = rt.frame_realms(top)[0];
    let source = "globalThis.ran = document.querySelector('p') !== null;";
    let run = rt
        .start_module(frame, source, &resolve("main.js"))
        .expect("frame");
    assert_eq!(state(&mut rt, run), completed());
    assert_eq!(read(&mut rt, "String(globalThis.ran)"), "undefined");
    assert_eq!(read(&mut rt, "String(frames[0].ran)"), "true");

    let relative = rt.start_module(top, "", "main.js").unwrap_err();
    assert!(matches!(relative, RealmError::Refused(_)), "{relative}");
    let nowhere = rt.start_module(999, "", &resolve("main.js")).unwrap_err();
    assert_eq!(nowhere, RealmError::NoSuchRealm(999));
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
    a_module_whose_files_are_there_finishes_at_once,
    a_failure_names_its_phase,
    a_module_can_wait,
    files_can_come_later,
    the_page_hears_what_the_host_did_not_wait_for,
    an_address_can_be_used_again,
    a_module_runs_in_the_page_it_was_given,
);
