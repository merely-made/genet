// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! HTML "clean up after running script": a listener of an event dispatched
//! from a task returns to an empty JavaScript stack, so microtasks run before
//! the next listener. A dispatch from script keeps them for its caller's
//! checkpoint.

use layout_dom_api::LayoutDom;
use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime};

const LISTENERS: &str = r#"
    globalThis.log = [];
    function listener(name) {
      return function() {
        log.push(name);
        Promise.resolve().then(function() { log.push(name + '-micro'); });
      };
    }
    document.addEventListener('ping', listener('a'));
    document.addEventListener('ping', listener('b'));
    window.addEventListener('ping', listener('w'));
"#;

fn runtime<E: ScriptEngine>() -> (Runtime<E>, u64) {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.parse_document_interleaved("<body><p id=p>x</p></body>", &NoScriptLoader);
    let document = rt.host().borrow().dom.document().raw();
    (rt, document)
}

fn read<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) -> String {
    let value = rt.eval(source).expect("eval");
    rt.value_to_string(&value).expect("string")
}

fn task_dispatch_checkpoints_after_each_listener<E: ScriptEngine>() {
    let (mut rt, document) = runtime::<E>();
    rt.eval(LISTENERS).expect("listeners");
    rt.dispatch_event(document, "ping").expect("dispatch");
    assert_eq!(
        read(&mut rt, "log.join(',')"),
        "a,a-micro,b,b-micro,w,w-micro"
    );
}

fn script_dispatch_keeps_microtasks_for_its_caller<E: ScriptEngine>() {
    let (mut rt, _) = runtime::<E>();
    rt.eval(LISTENERS).expect("listeners");
    rt.eval("document.dispatchEvent(new Event('ping', {bubbles: true})); log.push('after');")
        .expect("dispatch");
    rt.run_microtasks();
    assert_eq!(
        read(&mut rt, "log.join(',')"),
        "a,b,w,after,a-micro,b-micro,w-micro"
    );
}

/// A dispatch a listener starts runs from script, inside the task's dispatch:
/// its listeners get no checkpoint, the outer listener's return does.
fn nested_dispatch_waits_for_the_outer_listener<E: ScriptEngine>() {
    let (mut rt, document) = runtime::<E>();
    rt.eval(
        r#"
        globalThis.log = [];
        var p = document.getElementById('p');
        p.addEventListener('inner', function() {
          log.push('inner');
          Promise.resolve().then(function() { log.push('inner-micro'); });
        });
        document.addEventListener('ping', function() {
          p.dispatchEvent(new Event('inner'));
          log.push('outer');
        });
        document.addEventListener('ping', function() { log.push('next'); });
    "#,
    )
    .expect("listeners");
    rt.dispatch_event(document, "ping").expect("dispatch");
    assert_eq!(read(&mut rt, "log.join(',')"), "inner,outer,inner-micro,next");
}

/// "Report the exception" follows the callback's cleanup, so the microtask a
/// throwing listener queued runs before `error` fires.
fn listener_exception_is_reported_after_the_checkpoint<E: ScriptEngine>() {
    let (mut rt, document) = runtime::<E>();
    rt.eval(
        r#"
        globalThis.log = [];
        window.addEventListener('error', function(e) { log.push('error:' + e.message); });
        document.addEventListener('ping', function() {
          Promise.resolve().then(function() { log.push('micro'); });
          throw new Error('boom');
        });
        document.addEventListener('ping', function() { log.push('next'); });
    "#,
    )
    .expect("listeners");
    rt.dispatch_event(document, "ping").expect("dispatch");
    assert_eq!(read(&mut rt, "log.join(',')"), "micro,error:boom,next");
}

/// From script, the report still comes before the next listener, and the
/// microtask waits for the caller.
fn script_dispatch_reports_before_the_next_listener<E: ScriptEngine>() {
    let (mut rt, _) = runtime::<E>();
    rt.eval(
        r#"
        globalThis.log = [];
        window.addEventListener('error', function(e) { log.push('error:' + e.message); });
        document.addEventListener('ping', function() {
          Promise.resolve().then(function() { log.push('micro'); });
          throw new Error('boom');
        });
        document.addEventListener('ping', function() { log.push('next'); });
        document.dispatchEvent(new Event('ping'));
    "#,
    )
    .expect("dispatch");
    rt.run_microtasks();
    assert_eq!(read(&mut rt, "log.join(',')"), "error:boom,next,micro");
}

/// A MutationObserver record a listener caused is delivered at that
/// listener's checkpoint, before the next listener.
fn mutation_records_deliver_between_listeners<E: ScriptEngine>() {
    let (mut rt, document) = runtime::<E>();
    rt.eval(
        r#"
        globalThis.log = [];
        var p = document.getElementById('p');
        new MutationObserver(function() { log.push('observed'); }).observe(p, {attributes: true});
        document.addEventListener('ping', function() { p.setAttribute('data-x', '1'); log.push('a'); });
        document.addEventListener('ping', function() { log.push('b'); });
    "#,
    )
    .expect("listeners");
    rt.dispatch_event(document, "ping").expect("dispatch");
    assert_eq!(read(&mut rt, "log.join(',')"), "a,observed,b");
}

macro_rules! backend {
    ($module:ident, $engine:ty) => {
        mod $module {
            #[test]
            fn task_dispatch_checkpoints_after_each_listener() {
                super::task_dispatch_checkpoints_after_each_listener::<$engine>();
            }
            #[test]
            fn script_dispatch_keeps_microtasks_for_its_caller() {
                super::script_dispatch_keeps_microtasks_for_its_caller::<$engine>();
            }
            #[test]
            fn nested_dispatch_waits_for_the_outer_listener() {
                super::nested_dispatch_waits_for_the_outer_listener::<$engine>();
            }
            #[test]
            fn listener_exception_is_reported_after_the_checkpoint() {
                super::listener_exception_is_reported_after_the_checkpoint::<$engine>();
            }
            #[test]
            fn script_dispatch_reports_before_the_next_listener() {
                super::script_dispatch_reports_before_the_next_listener::<$engine>();
            }
            #[test]
            fn mutation_records_deliver_between_listeners() {
                super::mutation_records_deliver_between_listeners::<$engine>();
            }
        }
    };
}
backend!(boa, script_engine_boa::BoaEngine);
#[cfg(target_pointer_width = "64")]
backend!(nova, script_engine_nova::NovaEngine);
