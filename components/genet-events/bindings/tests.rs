// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::cell::RefCell;

use layout_dom_api::{LayoutDomMut, QualName};

use super::*;
use crate::{EventInit, Invocation, InvokeResult, Invoker, build_path, dispatch_walk};

#[test]
fn retarget_preserves_registration_order_but_old_generation_is_not_resolvable() {
    let mut registry = Registry::new();
    let mut bindings = Bindings::new(101);
    let target = TargetKey::Object(5);
    let key = bindings
        .bind(&mut registry, target, "clear-draft", true)
        .unwrap();
    let id = registry.snapshot(target, "clear-draft")[0].id;
    assert!(bindings.lookup_generation(key, 1).is_some());
    assert_eq!(bindings.retarget(key), Ok(2));
    assert!(bindings.lookup_generation(key, 1).is_none());
    assert!(bindings.lookup_generation(key, 2).is_some());
    assert_eq!(registry.snapshot(target, "clear-draft")[0].id, id);
    assert_eq!(
        bindings.bind(&mut registry, target, "clear-draft", true),
        Err(BindingError::Duplicate)
    );
    assert!(bindings.unbind(&mut registry, key));
    assert!(registry.snapshot(target, "clear-draft").is_empty());
    let next = bindings
        .bind(&mut registry, target, "clear-draft", true)
        .unwrap();
    assert!(next.token > key.token);
    assert!(!bindings.unbind(&mut registry, key));
}

#[test]
fn nearest_scope_supplies_implicit_module_and_explicit_module_uses_its_own_scope() {
    let mut dom = ScriptedDom::new();
    let qual = |name: &str| QualName::new(None, Namespace::default(), LocalName::from(name));
    let scope = dom.create_element(qual("div"));
    let inner = dom.create_element(qual("button"));
    dom.append_child(dom.document(), scope);
    dom.append_child(scope, inner);
    dom.set_attribute(scope, qual("data-handlers"), "draft");
    let inherited = binding_attribute(&dom, inner, "data-oncapture-click", "clear").unwrap();
    assert_eq!(inherited.action.as_ref(), "click");
    assert!(inherited.capture);
    assert_eq!(inherited.scope, TargetKey::Node(scope));
    assert_eq!(inherited.module.as_deref(), Some("draft"));
    assert_eq!(inherited.entry.as_ref(), "clear");

    let explicit = binding_attribute(&dom, inner, "data-on-click", "model#check").unwrap();
    assert!(!explicit.capture);
    assert_eq!(explicit.scope, TargetKey::Node(inner));
    assert_eq!(explicit.module.as_deref(), Some("model"));
    assert_eq!(explicit.entry.as_ref(), "check");
    assert!(binding_attribute(&dom, inner, "data-on-CLEAR", "clear").is_none());
}

#[test]
fn walk_defers_activation_until_the_caller_applies_collected_work() {
    #[derive(Default)]
    struct Steps(Vec<&'static str>);
    impl Invoker for Steps {
        fn invoke(&mut self, _: Invocation<'_>) -> InvokeResult {
            self.0.push("listener");
            InvokeResult {
                stop_propagation: true,
                ..Default::default()
            }
        }

        fn is_activation_target(&mut self, _: &TargetKey) -> bool {
            true
        }

        fn activate(&mut self, _: &TargetKey) {
            self.0.push("activate");
        }
    }

    let dom = ScriptedDom::new();
    let target = TargetKey::Node(dom.document());
    let mut registry = Registry::new();
    let mut bindings = Bindings::new(1);
    bindings
        .bind(&mut registry, target, "click", false)
        .unwrap();
    let path = build_path(&dom, target, None, "click", true);
    let event = EventInit {
        event_type: "click".into(),
        bubbles: true,
        stop_propagation: false,
        stop_immediate: false,
        canceled: false,
        activation_event: true,
    };
    let mut steps = Steps::default();
    let outcome = dispatch_walk(&RefCell::new(registry), path, &event, &mut steps);
    assert_eq!(steps.0, ["listener"]);
    assert!(!outcome.canceled);
    steps.0.push("apply");
    steps.activate(&outcome.activation.unwrap());
    assert_eq!(steps.0, ["listener", "apply", "activate"]);
}
