// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Event handler content attributes (HTML §8.1.8.1): parser-set and
//! script-set `on*` attributes compile lazily, keep their listener place,
//! cancel on `false`, and deactivate when removed. `<body>` window-reflecting
//! handlers land on the Window.

use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime};

fn runtime<E: ScriptEngine>(html: &str) -> Runtime<E> {
    let mut rt = Runtime::<E>::new().unwrap();
    rt.set_base_url("https://handlers.test/page.html").unwrap();
    rt.parse_document_interleaved(html, &NoScriptLoader);
    rt
}

fn text<E: ScriptEngine>(rt: &mut Runtime<E>, expression: &str) -> String {
    let value = rt.eval(expression).expect(expression);
    rt.value_to_string(&value).unwrap()
}

/// Parsing to the end fires the window's load event once.
fn body_onload_runs_before_later_window_listeners<E: ScriptEngine>() {
    let mut rt = runtime::<E>(
        "<html><body onload=\"log.push('attr:' + typeof event)\">\
         <script>var log = []; window.addEventListener('load', function(){ log.push('listener'); });</script>\
         </body></html>",
    );
    assert_eq!(text(&mut rt, "log.join()"), "attr:object,listener");
    assert_eq!(
        text(
            &mut rt,
            "typeof window.onload + ',' + (document.body.onload === window.onload)"
        ),
        "function,true",
    );
}

fn element_attribute_cancel_and_removal<E: ScriptEngine>() {
    let mut rt = runtime::<E>(
        "<html><body><input id=i value=v onclick=\"log.push(this.value + ':' + event.type); return false\">\
         <script>var log = [];</script></body></html>",
    );
    assert_eq!(
        text(
            &mut rt,
            "var i = document.getElementById('i'); i.addEventListener('click', function(){ log.push('listener'); }); \
             var r = i.dispatchEvent(new Event('click', {cancelable: true})); log.push(r); log.join()",
        ),
        "v:click,listener,false",
    );
    // Removing the attribute deactivates; setting it again takes a new place.
    assert_eq!(
        text(
            &mut rt,
            "log = []; i.removeAttribute('onclick'); i.dispatchEvent(new Event('click')); \
             i.setAttribute('onclick', \"log.push('again')\"); i.dispatchEvent(new Event('click')); log.join()",
        ),
        "listener,listener,again",
    );
    // The IDL attribute overrides the content attribute until it is set again.
    assert_eq!(
        text(
            &mut rt,
            "log = []; i.onclick = function(){ log.push('idl'); }; i.dispatchEvent(new Event('click')); \
             i.setAttribute('onclick', \"log.push('attr')\"); i.dispatchEvent(new Event('click')); log.join()",
        ),
        "listener,idl,listener,attr",
    );
}

/// The element, form owner and document scope. Boa only: Vano's `with` does
/// not bind its object, so Vano compiles handlers against the global scope.
fn element_form_document_scope<E: ScriptEngine>() {
    let mut rt = runtime::<E>(
        "<html><body><form id=f><input id=i value=v \
         onclick=\"log.push(value + ':' + typeof action + ':' + typeof getElementById)\"></form>\
         <script>var log = [];</script></body></html>",
    );
    assert_eq!(
        text(
            &mut rt,
            "document.getElementById('i').dispatchEvent(new Event('click')); log.join()"
        ),
        "v:string:function",
    );
}

fn compile_error_reports_and_reads_null<E: ScriptEngine>() {
    let mut rt = runtime::<E>(
        "<html><body><div id=d onclick=\"return )\"></div>\
         <script>var log = []; window.addEventListener('error', function(e){ log.push('error'); });</script>\
         </body></html>",
    );
    assert_eq!(
        text(
            &mut rt,
            "var d = document.getElementById('d'); var v = d.onclick; log.push(v === null); \
             d.dispatchEvent(new Event('click')); log.join()",
        ),
        "error,true",
    );
}

macro_rules! engines {
    ($body:ident, $boa:ident, $nova:ident) => {
        #[test]
        fn $boa() {
            $body::<script_engine_boa::BoaEngine>();
        }
        #[cfg(target_pointer_width = "64")]
        #[test]
        fn $nova() {
            $body::<script_engine_nova::NovaEngine>();
        }
    };
}

engines!(
    body_onload_runs_before_later_window_listeners,
    body_onload_boa,
    body_onload_nova
);
engines!(
    element_attribute_cancel_and_removal,
    element_attribute_boa,
    element_attribute_nova
);
engines!(
    compile_error_reports_and_reads_null,
    compile_error_boa,
    compile_error_nova
);

#[test]
fn element_form_document_scope_boa() {
    element_form_document_scope::<script_engine_boa::BoaEngine>();
}
