// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use genet_events::TraceEntry;
use layout_dom_api::{LayoutDom, LocalName, Namespace};

use script_engine_api::ScriptEngine;
use script_runtime_api::{NoScriptLoader, Runtime};

fn rebind_retains_order_aliases_and_pending_old_work<E: ScriptEngine>() {
    let mut runtime = Runtime::<E>::new().expect("live runtime");
    runtime.parse_document_interleaved("<!doctype html><body></body>", &NoScriptLoader);
    runtime.eval(r#"
        globalThis.log = [];
        globalThis.node = document.createElement('button');
        node.id = 'editable'; document.body.append(node);
        globalThis.old = function() { log.push('old'); setTimeout(() => log.push('old timer'), 0); };
        globalThis.next = function() { log.push('replacement'); };
        node.addEventListener('authoring', old);
    "#).unwrap();
    let node = {
        let host = runtime.host().borrow();
        let mut nodes = vec![host.dom.document()];
        loop {
            let node = nodes.pop().expect("connected editable");
            if host
                .dom
                .attribute(node, &Namespace::default(), &LocalName::from("id"))
                == Some("editable")
            {
                break node;
            }
            nodes.extend(host.dom.dom_children(node));
        }
    };
    let trace = runtime.trace_authoring_events();
    let [key] = runtime
        .script_listener_bindings(node, "authoring", false)
        .try_into()
        .unwrap();
    assert!(runtime.dispatch_event(node.raw(), "authoring").unwrap());
    let next = runtime.eval("next").unwrap();
    assert_eq!(runtime.rebind_script_listener(key, next).unwrap(), 2);
    assert!(!runtime.is_script_binding_current(key, 1));
    assert!(runtime.is_script_binding_current(key, 2));
    runtime
        .eval("node.addEventListener('authoring', old); node.addEventListener('authoring', next)")
        .unwrap();
    assert_eq!(
        runtime.script_listener_bindings(node, "authoring", false),
        [key]
    );
    assert!(runtime.dispatch_event(node.raw(), "authoring").unwrap());
    runtime.run_timers(32, 1000.0).unwrap();
    let value = runtime.eval("log.join('/')").unwrap();
    assert_eq!(
        runtime.value_to_string(&value).unwrap(),
        "old/replacement/old timer"
    );
    let generations: Vec<_> = trace
        .entries()
        .into_iter()
        .filter_map(|entry| match entry {
            TraceEntry::Call(call) if call.token == key.token => call.generation,
            _ => None,
        })
        .collect();
    assert_eq!(generations, [1, 2]);
    runtime
        .eval("node.removeEventListener('authoring', old)")
        .unwrap();
    assert!(
        runtime
            .script_listener_bindings(node, "authoring", false)
            .is_empty()
    );
    runtime
        .eval("node.addEventListener('authoring', old)")
        .unwrap();
    let [second] = runtime
        .script_listener_bindings(node, "authoring", false)
        .try_into()
        .unwrap();
    assert_ne!(second.token, key.token);
    let next = runtime.eval("next").unwrap();
    runtime.rebind_script_listener(second, next).unwrap();
    // Both callback globals go away. The live registration must keep its
    // replacement alive without retaining the original via the alias map.
    // End the WeakRef construction job before testing either direction.
    runtime
        .eval(
            "globalThis.firstRef = new WeakRef(old); globalThis.liveRef = new WeakRef(next);
             old = next = null; Promise.resolve().then(() => { globalThis.jobDone = true; }); 0",
        )
        .unwrap();
    runtime.run_microtasks();
    runtime.collect_garbage();
    runtime.collect_garbage();
    let state = runtime
        .eval("[jobDone, typeof firstRef.deref(), typeof liveRef.deref()].join('/')")
        .unwrap();
    assert_eq!(
        runtime.value_to_string(&state).unwrap(),
        "true/undefined/function"
    );
    runtime
        .eval("node.removeEventListener('authoring', liveRef.deref())")
        .unwrap();
    assert!(
        runtime
            .script_listener_bindings(node, "authoring", false)
            .is_empty()
    );
}

#[test]
fn bole_rebinds_in_place() {
    rebind_retains_order_aliases_and_pending_old_work::<script_engine_boa::BoaEngine>();
}

#[cfg(genet_vano)]
#[test]
fn vano_rebinds_in_place() {
    rebind_retains_order_aliases_and_pending_old_work::<script_engine_nova::NovaEngine>();
}

use std::rc::Rc;

use genet_scripted_dom::{
    html_authoring::{HtmlElementOrigin, SourceFileKey, parse_script_free_html},
    html_source::decode_html_document_with_map,
};

use genet_scripted_dom::html_authoring::LiveHtmlSourceCapture;

#[test]
fn mixed_document_write_retires_only_the_rest_of_the_file_map() {
    let html = "<script>document.write('<written')</script><p>body</p><aside>tail</aside>";
    let decoded = Rc::new(decode_html_document_with_map(
        html.as_bytes(),
        None,
        Default::default(),
    ));
    let dry = parse_script_free_html(decoded.clone());
    let capture = LiveHtmlSourceCapture::new(SourceFileKey(1), decoded, dry.tokens);
    let mut runtime = Runtime::<script_engine_boa::BoaEngine>::new().expect("runtime");
    runtime
        .parse_document_with_source_capture(html, &NoScriptLoader, capture.clone())
        .expect("same decoded input");
    let projection = capture.snapshot();
    assert!(
        projection.first_difference.is_some(),
        "the mixed tag diverges from the script-free parse"
    );
    let host = runtime.host().borrow();
    let tail = projection.elements.iter().find(|(node, _)| {
        host.dom.is_live(*node)
            && host
                .dom
                .element_name(*node)
                .is_some_and(|name| name.local.as_str() == "aside")
    });
    assert!(matches!(
        tail.map(|(_, source)| &source.origin),
        Some(HtmlElementOrigin::Unmapped)
    ));
}
