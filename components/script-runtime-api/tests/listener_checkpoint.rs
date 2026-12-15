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

/// Flags a listener's microtask sets reach the dispatch: stop-immediate skips
/// the next listener and a cancel reaches the host.
fn microtask_flags_reach_the_dispatch<E: ScriptEngine>() {
    let (mut rt, document) = runtime::<E>();
    rt.eval(
        r#"
        globalThis.log = [];
        document.addEventListener('ping', function(e) {
          log.push('a');
          Promise.resolve().then(function() { e.preventDefault(); e.stopImmediatePropagation(); });
        });
        document.addEventListener('ping', function() { log.push('b'); });
    "#,
    )
    .expect("listeners");
    let proceed = rt.dispatch_event(document, "ping").expect("dispatch");
    assert_eq!(read(&mut rt, "log.join(',')"), "a");
    assert!(!proceed, "a cancel from the listener's microtask reaches the host");
}

/// The passive flag holds through the listener's cleanup, so its microtask
/// cannot cancel the event.
fn passive_listener_microtask_cannot_cancel<E: ScriptEngine>() {
    let (mut rt, document) = runtime::<E>();
    rt.eval(
        r#"
        globalThis.log = [];
        document.addEventListener('ping', function(e) {
          Promise.resolve().then(function() { e.preventDefault(); });
        }, {passive: true});
        document.addEventListener('ping', function(e) { log.push(String(e.defaultPrevented)); });
    "#,
    )
    .expect("listeners");
    assert!(rt.dispatch_event(document, "ping").expect("dispatch"));
    assert_eq!(read(&mut rt, "log.join(',')"), "false");
}

/// A message is delivered by a task: each listener gets its checkpoint.
fn message_delivery_checkpoints_after_each_listener<E: ScriptEngine>() {
    let (mut rt, _) = runtime::<E>();
    rt.eval(
        r#"
        globalThis.log = [];
        var mc = new MessageChannel();
        ['a', 'b'].forEach(function(name) {
          mc.port2.addEventListener('message', function() {
            log.push(name);
            Promise.resolve().then(function() { log.push(name + '-micro'); });
          });
        });
        mc.port2.start();
        mc.port1.postMessage(1);
    "#,
    )
    .expect("listeners");
    rt.run_event_loop(10).expect("drain");
    assert_eq!(read(&mut rt, "log.join(',')"), "a,a-micro,b,b-micro");
}

/// The delivering transaction spans the dispatch, while a transaction
/// created by a listener lasts through just that listener's checkpoint.
fn indexeddb_request_listener_cleanup<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_base_url("https://example.test/").unwrap();
    rt.eval(
        r#"
        globalThis.log = [];
        var open = indexedDB.open('listener-cleanup');
        open.onupgradeneeded = function() { open.result.createObjectStore('store'); };
        open.onsuccess = function() {
          var db = open.result;
          var tx = db.transaction('store');
          var store = tx.objectStore('store');
          var req = store.get(0);
          var other;
          req.addEventListener('nested', function() {
            Promise.resolve().then(function() {
              other.get(1);
              log.push('micro');
            });
          });
          req.onsuccess = function() {
            other = db.transaction('store').objectStore('store');
            req.dispatchEvent(new Event('nested'));
            log.push('returned');
          };
          req.addEventListener('success', function() {
            store.get(2);
            log.push('active');
            try { other.get(3); log.push('unexpected request'); }
            catch (e) { log.push(e.name); }
          });
          tx.oncomplete = function() { log.push('complete'); db.close(); };
        };
    "#,
    )
    .expect("request");
    rt.run_event_loop(50).expect("drain");
    assert_eq!(
        read(&mut rt, "log.join(',')"),
        "returned,micro,active,TransactionInactiveError,complete"
    );
}

/// Cancellation during callback cleanup reaches the bubbling event and
/// prevents the default action (aborting the delivering transaction).
fn indexeddb_error_listener_can_cancel_in_microtask<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_base_url("https://example.test/").unwrap();
    rt.eval(
        r#"
        globalThis.log = [];
        var open = indexedDB.open('listener-cancel');
        open.onupgradeneeded = function() { open.result.createObjectStore('store'); };
        open.onsuccess = function() {
          var db = open.result;
          var tx = db.transaction('store', 'readwrite');
          var store = tx.objectStore('store');
          store.add('first', 1);
          store.add('duplicate', 1).onerror = function(e) {
            Promise.resolve().then(function() {
              log.push(e.target.error.name);
              e.preventDefault();
            });
          };
          tx.addEventListener('error', function(e) { log.push(e.defaultPrevented); });
          tx.onabort = function() { log.push('abort'); db.close(); };
          tx.oncomplete = function() { log.push('complete'); db.close(); };
        };
    "#,
    )
    .expect("request");
    rt.run_event_loop(50).expect("drain");
    assert_eq!(
        read(&mut rt, "log.join(',')"),
        "ConstraintError,true,complete"
    );
}

/// A timer callback is script: a dispatch it makes keeps its microtasks.
fn timer_dispatch_keeps_microtasks_for_the_timer<E: ScriptEngine>() {
    let (mut rt, _) = runtime::<E>();
    rt.eval(LISTENERS).expect("listeners");
    rt.eval("setTimeout(function() { document.dispatchEvent(new Event('ping', {bubbles: true})); log.push('after'); }, 0);")
        .expect("timer");
    rt.run_timers(1, 1.0).expect("timers");
    rt.run_microtasks();
    assert_eq!(
        read(&mut rt, "log.join(',')"),
        "a,b,w,after,a-micro,b-micro,w-micro"
    );
}

fn window_event_tracks_invocation_and_cleanup<E: ScriptEngine>() {
    let (mut rt, document) = runtime::<E>();
    rt.eval(
        r#"
        var log = [], host = document.createElement('div');
        document.body.appendChild(host);
        var child = host.attachShadow({mode:'open'}).appendChild(document.createElement('span'));
        child.addEventListener('inside', function(e) {
          log.push(window.event.type);
          host.appendChild(child);
        });
        child.addEventListener('inside', function(e) { log.push(window.event.type); });
        host.addEventListener('inside', {get handleEvent() {
          log.push(window.event.type);
          return function(e) { log.push(window.event === e); };
        }});
        document.addEventListener('ping', function(e) {
          log.push(window.event === e);
          child.dispatchEvent(new Event('inside', {composed:true, bubbles:true}));
          log.push(window.event === e);
          Promise.resolve().then(function() { log.push(window.event === e); });
        });
        "#,
    )
    .expect("listeners");
    rt.dispatch_event(document, "ping").expect("dispatch");
    assert_eq!(
        read(&mut rt, "log.concat(window.event === undefined).join(',')"),
        "true,ping,ping,inside,true,true,true,true"
    );
    assert_eq!(
        read(&mut rt, "window.event = 42; document.dispatchEvent(new Event('other')); window.event"),
        "42"
    );
}

macro_rules! backend {
    ($module:ident, $engine:ty) => {
        mod $module {
            #[test]
            fn window_event_tracks_invocation_and_cleanup() {
                super::window_event_tracks_invocation_and_cleanup::<$engine>();
            }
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
            #[test]
            fn microtask_flags_reach_the_dispatch() {
                super::microtask_flags_reach_the_dispatch::<$engine>();
            }
            #[test]
            fn passive_listener_microtask_cannot_cancel() {
                super::passive_listener_microtask_cannot_cancel::<$engine>();
            }
            #[test]
            fn message_delivery_checkpoints_after_each_listener() {
                super::message_delivery_checkpoints_after_each_listener::<$engine>();
            }
            #[test]
            fn indexeddb_request_listener_cleanup() {
                super::indexeddb_request_listener_cleanup::<$engine>();
            }
            #[test]
            fn indexeddb_error_listener_can_cancel_in_microtask() {
                super::indexeddb_error_listener_can_cancel_in_microtask::<$engine>();
            }
            #[test]
            fn timer_dispatch_keeps_microtasks_for_the_timer() {
                super::timer_dispatch_keeps_microtasks_for_the_timer::<$engine>();
            }
        }
    };
}
backend!(boa, script_engine_boa::BoaEngine);
#[cfg(target_pointer_width = "64")]
backend!(nova, script_engine_nova::NovaEngine);
