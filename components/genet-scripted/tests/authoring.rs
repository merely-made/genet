// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

#![cfg(feature = "livery")]

use genet_scripted::LiveryScriptedDocument;
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, NodeKind, QualName};
use script_engine_api::ScriptEngine;

fn by_id(dom: &ScriptedDom, node: NodeId, id: &str) -> Option<NodeId> {
    if dom
        .attribute(node, &Namespace::default(), &LocalName::from("id"))
        .as_deref()
        == Some(id)
    {
        return Some(node);
    }
    dom.dom_children(node)
        .find_map(|child| by_id(dom, child, id))
}

fn set_attr(dom: &mut ScriptedDom, id: &str, name: &str, value: &str) {
    let node = by_id(dom, dom.document(), id).expect("edited element");
    dom.set_attribute(
        node,
        QualName::new(None, Namespace::default(), LocalName::from(name)),
        value,
    );
}

fn observer<E: ScriptEngine>() {
    let mut doc =
        LiveryScriptedDocument::<E>::parse(r#"<p id="target" class="old">text</p>"#).unwrap();
    doc.evaluate(
        r#"
        const target = document.getElementById('target');
        globalThis.seen = [];
        new MutationObserver(rs => seen.push(...rs.map(r => `${r.attributeName}:${r.oldValue}`)))
          .observe(target, {attributes: true, attributeOldValue: true});
    "#,
    )
    .unwrap();
    doc.mutate_authoring_dom(|dom| set_attr(dom, "target", "class", "new"));
    assert_eq!(
        doc.evaluate_to_string("seen.join(',')").unwrap(),
        "class:old"
    );
}

fn custom_element<E: ScriptEngine>() {
    let mut doc =
        LiveryScriptedDocument::<E>::parse(r#"<x-authored id="target"></x-authored>"#).unwrap();
    doc.evaluate(
        r#"
        globalThis.seen = [];
        customElements.define('x-authored', class extends HTMLElement {
            static get observedAttributes() { return ['class']; }
            attributeChangedCallback(name, prev, next) { seen.push(name + '=' + next); }
        });
    "#,
    )
    .unwrap();
    doc.mutate_authoring_dom(|dom| set_attr(dom, "target", "class", "new"));
    assert_eq!(
        doc.evaluate_to_string("seen.join(',')").unwrap(),
        "class=new"
    );
}

fn inline_sheet<E: ScriptEngine>() {
    let mut doc = LiveryScriptedDocument::<E>::parse(
        r#"
        <style id="sheet">#target { color: red }</style>
        <p id="target">text</p>
    "#,
    )
    .unwrap();
    let color = "getComputedStyle(document.getElementById('target')).color";
    assert_eq!(doc.evaluate_to_string(color).unwrap(), "rgb(255, 0, 0)");
    doc.mutate_authoring_dom(|dom| {
        let sheet = by_id(dom, dom.document(), "sheet").expect("stylesheet element");
        let text = dom
            .dom_children(sheet)
            .find(|node| dom.kind(*node) == NodeKind::Text)
            .expect("CSS text");
        dom.set_text(text, "#target { color: blue }");
    });
    assert_eq!(doc.evaluate_to_string(color).unwrap(), "rgb(0, 0, 255)");
}

fn dirty_value<E: ScriptEngine>() {
    let mut doc =
        LiveryScriptedDocument::<E>::parse(r#"<input id="target" value="default">"#).unwrap();
    doc.evaluate("globalThis.editor = document.getElementById('target'); editor.value = 'draft';")
        .unwrap();
    doc.mutate_authoring_dom(|dom| set_attr(dom, "target", "value", "new default"));
    assert_eq!(
        doc.evaluate_to_string("editor.value + '/' + editor.defaultValue")
            .unwrap(),
        "draft/new default"
    );
}

fn stylesheet_draft<E: ScriptEngine>() {
    let mut doc = LiveryScriptedDocument::<E>::parse(
        "<!doctype html><style id=sheet>#editor { color: red }</style><input id=editor value=default>",
    ).unwrap();
    let editor = doc.with_dom(|dom| by_id(dom, dom.document(), "editor").unwrap());
    assert!(doc.focus_host_node(editor));
    doc.evaluate("globalThis.editor = document.getElementById('editor'); editor.value = 'draft'; globalThis.timer = 0; setTimeout(() => ++timer, 10)").unwrap();
    let color = "getComputedStyle(editor).color";
    assert_eq!(doc.evaluate_to_string(color).unwrap(), "rgb(255, 0, 0)");
    let owner = doc.with_dom(|dom| by_id(dom, dom.document(), "sheet").unwrap().raw());
    let sheet = doc
        .resource_set()
        .unwrap()
        .stylesheets
        .into_iter()
        .find(|sheet| sheet.owner_node == Some(owner))
        .unwrap();
    assert!(
        doc.replace_author_stylesheet(
            sheet.sheet_id,
            sheet.owner_node,
            "#editor { color: 'unterminated }"
        )
        .is_err()
    );
    assert_eq!(doc.evaluate_to_string(color).unwrap(), "rgb(255, 0, 0)");
    assert!(
        doc.replace_author_stylesheet(sheet.sheet_id, sheet.owner_node, "#editor { color: blue }")
            .unwrap()
    );
    assert_eq!(doc.evaluate_to_string(color).unwrap(), "rgb(0, 0, 255)");
    assert_eq!(
        doc.evaluate_to_string("[document.activeElement === editor, editor.value].join('/')")
            .unwrap(),
        "true/draft"
    );
    doc.pump(1000.0);
    assert_eq!(doc.evaluate_to_string("timer").unwrap(), "1");
}

fn script_focus_routes_host_input<E: ScriptEngine>() {
    let mut doc = LiveryScriptedDocument::<E>::parse(
        "<!doctype html><input id=first><button id=second>second</button>",
    ).unwrap();
    doc.evaluate(r#"
        globalThis.keys = [];
        const a = document.getElementById('first'), b = document.getElementById('second');
        document.addEventListener('keydown', e => {
            keys.push(e.target.id + ':' + e.key);
            if (e.key === 'a') b.focus();
            e.preventDefault();
        });
        a.focus();
    "#).unwrap();
    assert!(doc.host_editable_focus());
    for key in ["a", "b"] {
        assert!(doc.dispatch_host_key(key, true, false, false, false, false, false));
    }
    assert!(!doc.host_editable_focus());
    assert_eq!(doc.evaluate_to_string("keys.join('|')").unwrap(), "first:a|second:b");
    doc.clear_host_focus();
    assert!(!doc.host_has_focus());
}

macro_rules! checks {
    ($engine:ty) => {
        #[test]
        fn script_focus_routes_host_input() {
            super::script_focus_routes_host_input::<$engine>();
        }
        #[test]
        fn mutation_observer_runs() {
            super::observer::<$engine>();
        }
        #[test]
        fn custom_element_reaction_runs() {
            super::custom_element::<$engine>();
        }
        #[test]
        fn inline_sheet_is_re_evaluated() {
            super::inline_sheet::<$engine>();
        }
        #[test]
        fn dirty_control_keeps_its_value() {
            super::dirty_value::<$engine>();
        }
        #[test]
        fn draft_sheet_keeps_live_focus_values_and_timers() {
            super::stylesheet_draft::<$engine>();
        }
    };
}

mod bole {
    checks!(script_engine_boa::BoaEngine);
}

#[cfg(genet_vano)]
mod vano {
    checks!(script_engine_nova::NovaEngine);
}
