// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::cell::Cell;

use genet_scripted_dom::ScriptedDom;
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, QualName};

use super::*;
use crate::{Listener, ListenerSpec, build_path};

fn spec(token: u64, event_type: &str, capture: bool) -> ListenerSpec {
    ListenerSpec {
        owner: Owner::SCRIPT,
        token,
        event_type: event_type.into(),
        capture,
        once: false,
        passive: false,
    }
}

fn event(action: &str) -> EventInit {
    EventInit {
        event_type: action.into(),
        bubbles: true,
        stop_propagation: false,
        stop_immediate: false,
        canceled: false,
        activation_event: true,
    }
}

struct Invokes<'a> {
    target: TargetKey,
    activation: &'a Cell<usize>,
    invoke: &'a mut dyn FnMut(Invocation<'_>) -> InvokeResult,
}

impl Invoker for Invokes<'_> {
    fn invoke(&mut self, call: Invocation<'_>) -> InvokeResult {
        (self.invoke)(call)
    }

    fn listener_generation(&self, _: TargetKey, listener: &Listener) -> Option<u64> {
        Some(100 + listener.token)
    }

    fn is_activation_target(&mut self, target: &TargetKey) -> bool {
        *target == self.target
    }

    fn activate(&mut self, target: &TargetKey) {
        assert_eq!(*target, self.target);
        self.activation.set(self.activation.get() + 1);
    }
}

fn tree() -> (ScriptedDom, TargetKey, TargetKey) {
    let mut dom = ScriptedDom::new();
    let outer = dom.document();
    let inner = dom.create_element(QualName::new(
        None,
        Namespace::from("http://www.w3.org/1999/xhtml"),
        LocalName::from("button"),
    ));
    dom.append_child(outer, inner);
    (dom, TargetKey::Node(outer), TargetKey::Node(inner))
}

#[test]
fn traces_capture_once_pending_removal_bubble_and_activation_in_order() {
    let (dom, outer, inner) = tree();
    let registry = RefCell::new(Registry::new());
    let trace = DispatchTrace::default();
    for (target, listener) in [
        (outer, spec(1, "click", true)),
        (
            inner,
            ListenerSpec {
                once: true,
                ..spec(2, "click", false)
            },
        ),
        (inner, spec(3, "click", false)),
        (outer, spec(4, "click", false)),
    ] {
        registry.borrow_mut().add(target, listener);
    }
    let activated = Cell::new(0);
    let mut invoke = |call: Invocation<'_>| {
        if call.listener.token == 2 {
            assert!(!registry.borrow().token_in_use(inner, Owner::SCRIPT, 2));
            assert!(
                registry
                    .borrow_mut()
                    .remove(inner, Owner::SCRIPT, 3, "click", false)
            );
        }
        InvokeResult::default()
    };
    let mut runner = Invokes {
        target: inner,
        activation: &activated,
        invoke: &mut invoke,
    };
    for _ in 0..2 {
        let outcome = trace.dispatch(
            &registry,
            build_path(&dom, inner, None, "click", true),
            &event("click"),
            &mut runner,
        );
        assert!(!outcome.canceled);
    }
    let entries = trace.entries();
    let calls: Vec<_> = entries
        .iter()
        .filter_map(|entry| match entry {
            TraceEntry::Call(call) => Some((call.token, call.phase, call.current_target)),
            _ => None,
        })
        .collect();
    assert_eq!(
        calls,
        [
            (1, Phase::Capturing, outer),
            (2, Phase::AtTarget, inner),
            (4, Phase::Bubbling, outer),
            (1, Phase::Capturing, outer),
            (4, Phase::Bubbling, outer),
        ]
    );
    for entry in &entries {
        if let TraceEntry::Call(call) = entry {
            assert_eq!(call.owner, Owner::SCRIPT);
            assert_eq!(call.generation, Some(100 + call.token));
            assert_eq!(call.target, Some(inner));
            assert_eq!(call.result, Some(InvokeResult::default()));
        }
    }
    assert_eq!(
        entries[4],
        TraceEntry::Activation {
            dispatch: TraceId(0),
            target: inner
        }
    );
    assert_eq!(activated.get(), 2);
}

#[test]
fn traces_a_nested_cancel_to_its_parent_without_canceling_the_parent() {
    let (dom, outer, inner) = tree();
    let registry = RefCell::new(Registry::new());
    registry.borrow_mut().add(inner, spec(1, "click", false));
    registry.borrow_mut().add(outer, spec(2, "click", false));
    registry
        .borrow_mut()
        .add(inner, spec(3, "beforeclear", false));
    let trace = DispatchTrace::default();
    let activated = Cell::new(0);
    let mut outer_call = |call: Invocation<'_>| {
        assert_eq!(call.listener.token, 1);
        let nested = trace.dispatch(
            &registry,
            build_path(&dom, inner, None, "beforeclear", true),
            &event("beforeclear"),
            &mut Invokes {
                target: inner,
                activation: &activated,
                invoke: &mut |_| InvokeResult {
                    canceled: true,
                    ..Default::default()
                },
            },
        );
        assert!(nested.canceled);
        InvokeResult {
            stop_propagation: true,
            ..Default::default()
        }
    };
    let result = trace.dispatch(
        &registry,
        build_path(&dom, inner, None, "click", true),
        &event("click"),
        &mut Invokes {
            target: inner,
            activation: &activated,
            invoke: &mut outer_call,
        },
    );
    assert!(!result.canceled);
    assert_eq!(activated.get(), 1);
    let entries = trace.entries();
    assert_eq!(entries.len(), 7);
    assert!(
        matches!(&entries[1], TraceEntry::Call(call) if call.token == 1 &&
        call.result.is_some_and(|flags| flags.stop_propagation))
    );
    assert_eq!(
        entries[2],
        TraceEntry::Dispatch {
            action: "beforeclear".into(),
            target: Some(inner),
            parent: Some(TraceId(1)),
        }
    );
    assert!(
        matches!(&entries[3], TraceEntry::Call(call) if call.token == 3 &&
        call.result.is_some_and(|flags| flags.canceled))
    );
    assert_eq!(
        entries[4],
        TraceEntry::Complete {
            dispatch: TraceId(2),
            canceled: true,
            activation_target: Some(inner),
        }
    );
    assert_eq!(
        entries[5],
        TraceEntry::Activation {
            dispatch: TraceId(0),
            target: inner
        }
    );
}
