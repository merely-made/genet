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

/// The Window's IDL attribute set by script registers on the Window.
fn window_onload_idl<E: ScriptEngine>() {
    let mut rt = runtime::<E>(
        "<html><body><script>var log = []; window.onload = function(){ log.push('idl:' + (this === window)); };\
         window.addEventListener('load', function(){ log.push('listener'); });</script></body></html>",
    );
    assert_eq!(text(&mut rt, "log.join()"), "idl:true,listener");
}

/// A `beforeunload` handler's string return cancels only a
/// `BeforeUnloadEvent`, which Genet lacks; a plain `Event` follows the
/// ordinary rule, where only `false` cancels.
fn beforeunload_return_cancels<E: ScriptEngine>() {
    let mut rt = runtime::<E>("<html><body></body></html>");
    assert_eq!(
        text(
            &mut rt,
            "var out = [];             [function(){ return 'x'; }, function(){ return false; }, function(){}].forEach(function(h){               window.onbeforeunload = h; var e = new Event('beforeunload', {cancelable: true});               window.dispatchEvent(e); out.push(e.defaultPrevented); });             out.join()"
        ),
        "false,true,false"
    );
}

/// `<body onerror>` is the Window's five-argument handler; `return true`
/// cancels the error event.
fn window_onerror_five_arguments<E: ScriptEngine>() {
    let mut rt = runtime::<E>(
        "<html><body onerror=\"log.push(typeof event + ':' + (error instanceof Error)); return true\">\
         <script>var log = []; window.addEventListener('error', function(e){ log.push(e.defaultPrevented); });</script>\
         <script>throw new Error('boom');</script></body></html>",
    );
    assert_eq!(text(&mut rt, "log.join()"), "string:true,true");
}

/// A removal queued before a set deactivates first, so the handler moves
/// behind listeners added while it was active; a removal by an earlier
/// listener of the same dispatch takes effect at once.
fn remove_then_set_and_mid_dispatch<E: ScriptEngine>() {
    let mut rt =
        runtime::<E>("<html><body><div id=d></div><script>var log = [];</script></body></html>");
    assert_eq!(
        text(
            &mut rt,
            "var d = document.getElementById('d'); d.setAttribute('onclick', \"log.push('h1')\"); \
             d.addEventListener('click', function(){ log.push('L'); }); \
             d.removeAttribute('onclick'); d.setAttribute('onclick', \"log.push('h2')\"); \
             d.dispatchEvent(new Event('click')); log.join()",
        ),
        "L,h2",
    );
    assert_eq!(
        text(
            &mut rt,
            "log = []; var e = document.createElement('span'); document.body.appendChild(e); \
             e.addEventListener('click', function(){ e.removeAttribute('onclick'); log.push('L'); }); \
             e.setAttribute('onclick', \"log.push('h')\"); e.dispatchEvent(new Event('click')); log.join()",
        ),
        "L",
    );
}

/// Fragment parsing records handlers like any other attribute set.
fn inner_html_handlers<E: ScriptEngine>() {
    let mut rt =
        runtime::<E>("<html><body><div id=d></div><script>var log = [];</script></body></html>");
    assert_eq!(
        text(
            &mut rt,
            "var d = document.getElementById('d'); \
             d.innerHTML = '<button id=b onclick=\"log.push(1)\"></button>'; \
             document.getElementById('b').dispatchEvent(new Event('click')); \
             var s = d.appendChild(document.createElement('i')); s.outerHTML = '<i id=x onclick=\"log.push(2)\"></i>'; \
             document.getElementById('x').dispatchEvent(new Event('click')); log.join()",
        ),
        "1,2",
    );
}

/// A document without a browsing context reaches neither this Window nor
/// its own elements' handlers.
fn foreign_document_handlers_stay_inert<E: ScriptEngine>() {
    let mut rt = runtime::<E>("<html><body><script>var log = [];</script></body></html>");
    assert_eq!(
        text(
            &mut rt,
            "var doc = new DOMParser().parseFromString(\
               '<body onfocus=\"log.push(1)\"><div onclick=\"log.push(2)\"></div></body>', 'text/html'); \
             var div = doc.body.firstChild; div.dispatchEvent(new Event('click')); \
             [window.onfocus === null, doc.body.onfocus === null, div.onclick === null, log.length].join()",
        ),
        "true,true,true,0",
    );
}

/// A Window-reflecting handler has no element scope. Boa only, as above.
fn window_reflecting_scope_is_global<E: ScriptEngine>() {
    let mut rt = runtime::<E>(
        "<html><body title=t onload=\"log.push(typeof title)\"><script>var log = [];</script></body></html>",
    );
    assert_eq!(text(&mut rt, "log.join()"), "undefined");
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

engines!(
    window_onload_idl,
    window_onload_idl_boa,
    window_onload_idl_nova
);
engines!(
    beforeunload_return_cancels,
    beforeunload_boa,
    beforeunload_nova
);
engines!(
    window_onerror_five_arguments,
    window_onerror_boa,
    window_onerror_nova
);
engines!(
    remove_then_set_and_mid_dispatch,
    remove_then_set_boa,
    remove_then_set_nova
);
engines!(inner_html_handlers, inner_html_boa, inner_html_nova);
engines!(
    foreign_document_handlers_stay_inert,
    foreign_document_boa,
    foreign_document_nova
);

#[test]
fn element_form_document_scope_boa() {
    element_form_document_scope::<script_engine_boa::BoaEngine>();
}

#[test]
fn window_reflecting_scope_is_global_boa() {
    window_reflecting_scope_is_global::<script_engine_boa::BoaEngine>();
}
