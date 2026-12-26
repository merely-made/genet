use genet_static_dom::StaticDocument;
use layout_dom_api::LayoutDom;
use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

#[path = "support/network.rs"]
#[allow(dead_code)]
mod network;
#[path = "support/workers.rs"]
#[allow(dead_code)]
mod workers;

use network::{File, Network};

const ANSWERS: &str = include_str!("fixtures/event_types.txt");

const SHOW: &str = r#"
    function show(value) {
      if (typeof value === 'string') return JSON.stringify(value);
      if (Object.is(value, -0)) return '-0';
      if (Array.isArray(value)) return '[' + value.map(show).join(', ') + ']';
      return String(value);
    }
    function answer(question) {
      try { return show((0, eval)(question)); } catch (error) { return error.name; }
    }
"#;

fn page<E: ScriptEngine>(html: &str) -> Runtime<E> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse(html));
    rt.eval(SHOW).expect("helpers");
    rt
}

fn read<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) -> String {
    let value = rt.eval(source).expect("eval");
    rt.value_to_string(&value).expect("string")
}

fn ask<E: ScriptEngine>(rt: &mut Runtime<E>, cases: &[(&str, &str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(question, expected)| {
            let quoted = serde_json::to_string(question).expect("text");
            let answer = read(rt, &format!("answer({quoted})"));
            (answer != *expected)
                .then(|| format!("{question}\n  expected {expected}\n  got      {answer}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn constructors_and_members<E: ScriptEngine>() {
    let cases: Vec<(&str, &str)> = ANSWERS
        .lines()
        .map(|line| line.rsplit_once('\t').expect("a question and its answer"))
        .collect();
    assert_eq!(cases.len(), 172);
    ask(&mut page::<E>("<!DOCTYPE html><body></body>"), &cases);
}

fn events_of_the_browser_have_their_own_classes<E: ScriptEngine>() {
    let mut rt = page::<E>("<!DOCTYPE html><body><input id=field><form id=form></form></body>");
    rt.eval(
        r#"
        var log = [], field = document.getElementById('field'), form = document.getElementById('form');
        function note(event) {
          log.push([event.type, event.constructor.name, event.isTrusted, event.bubbles,
            event.cancelable, event.composed]);
        }
        ['focus', 'focusin', 'input', 'change', 'select'].forEach(function(type) {
          field.addEventListener(type, note);
        });
        ['reset', 'submit', 'formdata'].forEach(function(type) { form.addEventListener(type, note); });
        form.addEventListener('submit', function(event) { event.preventDefault(); });
        "#,
    )
    .expect("listeners");
    ask(
        &mut rt,
        &[
            (
                "field.focus(); log.splice(0)",
                "[[\"focus\", \"FocusEvent\", true, false, false, true], \
                 [\"focusin\", \"FocusEvent\", true, true, false, true]]",
            ),
            (
                "form.reset(); form.requestSubmit(); new FormData(form); log.splice(0)",
                "[[\"reset\", \"Event\", true, true, true, false], \
                 [\"submit\", \"SubmitEvent\", true, true, true, false], \
                 [\"formdata\", \"FormDataEvent\", true, true, false, false]]",
            ),
            (
                "var clicked; field.addEventListener('click', function(event) { clicked = event; }); \
                 field.click(); [clicked.constructor.name, clicked.isTrusted, clicked.composed, \
                 clicked.pointerId, clicked.pointerType, clicked.view === window, clicked.detail]",
                "[\"PointerEvent\", false, true, -1, \"\", true, 0]",
            ),
        ],
    );
}

fn load_and_unload_events_name_the_document<E: ScriptEngine>() {
    let mut rt = page::<E>("<!DOCTYPE html><body></body>");
    rt.eval(
        "var seen = []; function note(event) { seen.push(event.type, event.constructor.name, \
           event.target === document, event.currentTarget === window, event.eventPhase); } \
         ['load', 'hashchange', 'popstate'].forEach(function(type) { addEventListener(type, note); });",
    )
    .expect("listeners");
    let window = rt.host().borrow().dom.document().raw();
    rt.dispatch_event(window, "ping").expect("dispatch");
    ask(
        &mut rt,
        &[
            (
                "dispatchEvent(new Event('load')); seen.splice(0)",
                "[\"load\", \"Event\", false, true, 2]",
            ),
            (
                "var change = new HashChangeEvent('hashchange', { oldURL: 'a', newURL: 'b' }); \
                 [change.oldURL, change.newURL, change.bubbles]",
                "[\"a\", \"b\", false]",
            ),
            (
                "[new PopStateEvent('popstate').state, new PopStateEvent('x', { state: 5 }).state, \
                 new PageTransitionEvent('x', { persisted: 1 }).persisted]",
                "[null, 5, true]",
            ),
        ],
    );
}

fn an_event_keeps_its_values_to_itself<E: ScriptEngine>() {
    ask(
        &mut page::<E>("<!DOCTYPE html><body></body>"),
        &[
            (
                "Object.getOwnPropertyNames(new MouseEvent('x'))",
                "[\"isTrusted\"]",
            ),
            (
                "Object.keys(new KeyboardEvent('x', { key: 'a' }))",
                "[\"isTrusted\"]",
            ),
            (
                "var copy = Object.create(new Event('x')); copy.type",
                "TypeError",
            ),
            (
                "var event = new Event('x', { cancelable: true }); event.type = 'y'; \
                 event.defaultPrevented = true; [event.type, event.defaultPrevented]",
                "[\"x\", false]",
            ),
            (
                "WeakMap.prototype.get = function() { return { Event: true, type: 'stolen' }; }; \
                 new Event('mine').type",
                "\"mine\"",
            ),
            (
                "['ToggleEvent', 'ClipboardEvent', 'SubmitEvent', 'FormDataEvent', 'MouseEvent', \
                 'CustomEvent'].map(function(name) { \
                   return name in window && !Object.getOwnPropertyDescriptor(window, name).enumerable; })",
                "[true, true, true, true, true, true]",
            ),
            (
                "['new FormDataEvent(\"x\")', 'new FormDataEvent(\"x\", {})', 'new SubmitEvent()', \
                 'new SubmitEvent(\"x\", { submitter: {} })', 'new ToggleEvent(\"x\", { source: {} })', \
                 'new ClipboardEvent(\"x\", { clipboardData: {} })', 'new BeforeUnloadEvent(\"x\")', \
                 'new TextEvent(\"x\")'].map(answer)",
                "[\"TypeError\", \"TypeError\", \"TypeError\", \"TypeError\", \"TypeError\", \
                 \"TypeError\", \"TypeError\", \"TypeError\"]",
            ),
            (
                "var data = new DataTransfer(); [new DragEvent('x', { dataTransfer: data }).dataTransfer === data, \
                 new InputEvent('x', { dataTransfer: data }).dataTransfer === data, \
                 new ClipboardEvent('x', { clipboardData: data }).clipboardData === data, \
                 new ToggleEvent('x', { source: document.body }).source === document.body]",
                "[true, true, true, true]",
            ),
        ],
    );
}

fn some_members_are_for_secure_pages<E: ScriptEngine>() {
    const MEMBERS: &str = "['getCoalescedEvents' in PointerEvent.prototype, \
        'getPredictedEvents' in PointerEvent.prototype, 'onpointerrawupdate' in window, \
        'onpointerrawupdate' in document, 'onpointerrawupdate' in document.body]";
    let mut rt = page::<E>("<!DOCTYPE html><body></body>");
    for (address, expected) in [
        ("https://page.test/", "[true, true, true, true, true]"),
        ("http://page.test/", "[false, true, false, false, false]"),
        ("http://localhost/", "[true, true, true, true, true]"),
    ] {
        rt.set_base_url(address).expect("address");
        ask(&mut rt, &[(MEMBERS, expected)]);
    }
    ask(
        &mut rt,
        &[(
            "new PointerEvent('x', { coalescedEvents: [new PointerEvent('y')] }) \
               .getCoalescedEvents().map(function(event) { return event.type; })",
            "[\"y\"]",
        )],
    );
}

fn workers_have_the_classes_that_need_no_page<E: ScriptEngine>() {
    let net = Network::new(&[]);
    net.serve(
        "w.js",
        File::script(
            "postMessage(Object.getOwnPropertyNames(self).filter(function(name) { \
               return /^([A-Z].*)?Event$/.test(name); }).sort().join(' '));",
        ),
    );
    let mut rt = workers::page::<E>(&net);
    rt.eval("start('w.js');").expect("start");
    assert_eq!(
        workers::answers(&mut rt, 1),
        "CloseEvent CustomEvent ErrorEvent Event IDBVersionChangeEvent MessageEvent \
         ProgressEvent WebGLContextEvent"
    );
}

macro_rules! both {
    ($($case:ident),* $(,)?) => {
        mod boa {
            $(#[test]
            fn $case() {
                super::$case::<script_engine_boa::BoaEngine>();
            })*
        }
        #[cfg(target_pointer_width = "64")]
        mod nova {
            $(#[test]
            fn $case() {
                super::$case::<script_engine_nova::NovaEngine>();
            })*
        }
    };
}

both!(
    constructors_and_members,
    events_of_the_browser_have_their_own_classes,
    load_and_unload_events_name_the_document,
    an_event_keeps_its_values_to_itself,
    some_members_are_for_secure_pages,
    workers_have_the_classes_that_need_no_page,
);
