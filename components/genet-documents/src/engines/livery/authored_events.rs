// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::collections::HashMap;

use document_session_api::session_engine::HostTarget;
use genet_events::bindings::{
    BindingAttribute, BindingError, BindingKey, Bindings, binding_attribute,
};
use genet_events::{
    DispatchOutcome, DispatchTrace, EventInit, Invocation, InvokeResult, Invoker, Listener, Owner,
    Registry, TargetKey, TraceId, build_path, dispatch_walk,
};
use genet_scripted_dom::{NodeId, ScriptedDom};

use super::super::authored_declarations::DeclarationSlots;
use super::*;

/// Return work to the session only after the walk. Genet does not define or
/// interpret the host's command representation.
pub type DeferredDocumentWork = Box<dyn FnOnce(&mut LiveryDocumentSession)>;
pub type AuthoredDocumentCallback =
    Box<dyn FnMut(&str, HostTarget, &[u8]) -> (InvokeResult, Option<DeferredDocumentWork>)>;

pub(super) struct AuthoredEvents {
    bindings: Bindings,
    registry: RefCell<Registry>,
    callbacks: HashMap<u64, AuthoredDocumentCallback>,
    declarations: DeclarationSlots<AuthoredDocumentCallback>,
    trace: Option<DispatchTrace>,
    walking: Cell<bool>,
}

impl AuthoredEvents {
    pub(super) fn new(mount: u64) -> Self {
        Self {
            bindings: Bindings::new(mount),
            registry: RefCell::new(Registry::new()),
            callbacks: HashMap::new(),
            declarations: DeclarationSlots::default(),
            trace: None,
            walking: Cell::new(false),
        }
    }

    fn walk(
        &mut self,
        dom: &ScriptedDom,
        target: NodeId,
        event: &str,
        payload: &[u8],
        activation: Option<NodeId>,
    ) -> Result<Turn, AuthoredDispatchRefusal> {
        if self.walking.replace(true) {
            return Err(AuthoredDispatchRefusal::Reentrant);
        }
        let _reset = WalkGuard(&self.walking);
        let path = build_path(dom, TargetKey::Node(target), None, event, true);
        let event = EventInit {
            event_type: event.into(),
            bubbles: true,
            stop_propagation: false,
            stop_immediate: false,
            canceled: false,
            activation_event: activation.is_some(),
        };
        let mut runner = Runner {
            callbacks: &mut self.callbacks,
            bindings: &self.bindings,
            trace: self.trace.as_ref(),
            work: Vec::new(),
            payload,
            activation,
            cancelable: !matches!(event.event_type.as_str(), "input" | "change"),
        };
        let (trace, outcome) = if let Some(trace) = &self.trace {
            let (id, outcome) = trace.walk(&self.registry, path, &event, &mut runner);
            (Some((trace.clone(), id)), outcome)
        } else {
            (
                None,
                dispatch_walk(&self.registry, path, &event, &mut runner),
            )
        };
        Ok(Turn {
            outcome,
            trace,
            work: runner.work,
        })
    }
}

struct WalkGuard<'a>(&'a Cell<bool>);
impl Drop for WalkGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

struct Runner<'a> {
    callbacks: &'a mut HashMap<u64, AuthoredDocumentCallback>,
    bindings: &'a Bindings,
    trace: Option<&'a DispatchTrace>,
    work: Vec<(Option<TraceId>, DeferredDocumentWork)>,
    payload: &'a [u8],
    activation: Option<NodeId>,
    cancelable: bool,
}

impl Invoker for Runner<'_> {
    fn invoke(&mut self, call: Invocation<'_>) -> InvokeResult {
        let Some(TargetKey::Node(target)) = call.target else {
            return InvokeResult::default();
        };
        if call.listener.owner != Owner::AUTHORED {
            return InvokeResult::default();
        }
        let Some(callback) = self.callbacks.get_mut(&call.listener.token) else {
            return InvokeResult::default();
        };
        let (mut result, work) = callback(
            &call.listener.event_type,
            HostTarget::Node(target.raw()),
            self.payload,
        );
        result.canceled &= self.cancelable;
        if let Some(work) = work {
            self.work
                .push((self.trace.and_then(DispatchTrace::current_call), work));
        }
        result
    }

    fn listener_generation(&self, _target: TargetKey, listener: &Listener) -> Option<u64> {
        self.bindings
            .lookup(listener.owner, listener.token)
            .map(|slot| slot.generation)
    }

    fn is_activation_target(&mut self, target: &TargetKey) -> bool {
        self.activation
            .is_some_and(|node| *target == TargetKey::Node(node))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthoredDispatchRefusal {
    TargetGone,
    Reentrant,
}

pub(super) struct Turn {
    outcome: DispatchOutcome,
    trace: Option<(DispatchTrace, TraceId)>,
    work: Vec<(Option<TraceId>, DeferredDocumentWork)>,
}

impl Turn {
    pub(super) fn apply<R>(
        self,
        session: &mut LiveryDocumentSession,
        default: impl FnOnce(&mut LiveryDocumentSession, bool) -> R,
    ) -> R {
        for (parent, work) in self.work {
            if let Some(((trace, _), parent)) = self.trace.as_ref().zip(parent) {
                trace.with_parent_call(parent, || work(session));
            } else {
                work(session);
            }
        }
        if let Some((trace, id)) = &self.trace
            && !self.outcome.canceled
            && let Some(target) = self.outcome.activation
        {
            trace.record_activation(*id, target);
        }
        let result = default(session, !self.outcome.canceled);
        if let Some((trace, id)) = self.trace {
            trace.record_completion(id, &self.outcome);
        }
        result
    }
}

impl LiveryDocumentSession {
    pub(super) fn authored_click(
        &mut self,
        target: NodeId,
        default: impl FnOnce(&mut Self) -> SessionClick,
    ) -> SessionClick {
        let checked = self
            .ancestor_matching(target, |node, tag| {
                tag == "input"
                    && self
                        .attribute(node, "type")
                        .is_some_and(|kind| kind.eq_ignore_ascii_case("checkbox"))
                    && !self.is_disabled_control(node)
            })
            .and_then(|node| {
                let old = self.doc.dom().form_control_clone_state(node)?;
                self.doc
                    .mutate_dom(|dom| dom.set_form_control_checked(node, !old.checked));
                Some((node, old))
            });
        match self.walk_authored(target, "click", &[], Some(target)) {
            Ok(Some(turn)) => turn.apply(self, |session, allowed| {
                if let Some((node, old)) = checked
                    && session.doc.dom().is_live(node)
                {
                    if !allowed {
                        session
                            .doc
                            .mutate_dom(|dom| dom.set_form_control_state(node, old));
                    } else {
                        let _ = session.dispatch_authored_action(node.raw(), "input", &[]);
                        let _ = session.dispatch_authored_action(node.raw(), "change", &[]);
                    }
                }
                if allowed {
                    default(session)
                } else {
                    SessionClick::Handled
                }
            }),
            Ok(None) => default(self),
            Err(_) => {
                if let Some((node, old)) = checked {
                    self.doc
                        .mutate_dom(|dom| dom.set_form_control_state(node, old));
                }
                SessionClick::Handled
            },
        }
    }

    pub(super) fn edit_with_authored_events(
        &mut self,
        node: NodeId,
        command: FormEditCommand<'_>,
    ) -> bool {
        use genet_scripted_dom::FormEditOutcome;
        let data = match command {
            FormEditCommand::Insert(text) => Some(text.as_bytes()),
            FormEditCommand::DeleteBackward | FormEditCommand::DeleteForward => Some(&[][..]),
            _ => None,
        };
        if let Some(data) = data
            && self.events.is_some()
            && !matches!(
                self.dispatch_authored_action(node.raw(), "beforeinput", data),
                Ok(true)
            )
        {
            return true;
        }
        if !self.doc.dom().is_live(node) {
            return true;
        }
        let outcome = self
            .doc
            .mutate_dom(|dom| dom.apply_form_control_user_edit(node, command))
            .0;
        if let Some(data) = data
            && self.events.is_some()
            && outcome == FormEditOutcome::ValueEdited
        {
            let _ = self.dispatch_authored_action(node.raw(), "input", data);
        }
        outcome.accepted()
    }

    pub fn bind_authored_callback(
        &mut self,
        target: u64,
        attribute: &str,
        callback: impl FnMut(&str, HostTarget, &[u8]) -> (InvokeResult, Option<DeferredDocumentWork>)
        + 'static,
    ) -> Result<BindingKey, BindingError> {
        let dom = self.doc.dom();
        let node = NodeId::from_raw(target);
        if !dom.is_live(node) {
            return Err(BindingError::UnknownBinding);
        }
        let value = self
            .attribute(node, attribute)
            .ok_or(BindingError::UnknownBinding)?;
        let binding =
            binding_attribute(dom, node, attribute, value).ok_or(BindingError::InvalidAction)?;
        if binding.module.is_none() || binding.entry.is_empty() {
            return Err(BindingError::UnknownBinding);
        }
        let events = self
            .events
            .get_or_insert_with(|| AuthoredEvents::new(u64::from(dom.arena_id())));
        let key = events.bindings.bind(
            events.registry.get_mut(),
            TargetKey::Node(node),
            &binding.action,
            binding.capture,
        )?;
        events.callbacks.insert(key.token, Box::new(callback));
        events.declarations.record(node, attribute, key, binding);
        Ok(key)
    }

    /// Resolve declarations changed by a source revision. Owners may refuse
    /// a name; stale callbacks are retired instead of retaining old authority.
    pub fn set_authored_callback_resolver(
        &mut self,
        resolver: impl FnMut(NodeId, &BindingAttribute) -> Option<AuthoredDocumentCallback> + 'static,
    ) {
        let mount = u64::from(self.doc.dom().arena_id());
        self.events
            .get_or_insert_with(|| AuthoredEvents::new(mount))
            .declarations
            .set_resolver(resolver);
    }

    pub(super) fn reconcile_authored_callbacks(
        &mut self,
        report: &genet_scripted_dom::source_reconcile::ReconcileReport,
    ) {
        if let Some(events) = self.events.as_mut() {
            events.declarations.reconcile(
                self.doc.dom(),
                report,
                &mut events.bindings,
                events.registry.get_mut(),
                &mut events.callbacks,
            );
        }
    }

    pub fn retarget_authored_callback(
        &mut self,
        key: BindingKey,
        callback: impl FnMut(&str, HostTarget, &[u8]) -> (InvokeResult, Option<DeferredDocumentWork>)
        + 'static,
    ) -> Result<u64, BindingError> {
        let events = self.events.as_mut().ok_or(BindingError::UnknownBinding)?;
        let generation = events.bindings.retarget(key)?;
        events.callbacks.insert(key.token, Box::new(callback));
        Ok(generation)
    }

    pub fn unbind_authored_callback(&mut self, key: BindingKey) -> bool {
        let Some(events) = self.events.as_mut() else {
            return false;
        };
        if !events.bindings.unbind(events.registry.get_mut(), key) {
            return false;
        }
        events.callbacks.remove(&key.token);
        events.declarations.forget(key);
        true
    }

    pub fn trace_authored_events(&mut self) -> DispatchTrace {
        let mount = u64::from(self.doc.dom().arena_id());
        self.events
            .get_or_insert_with(|| AuthoredEvents::new(mount))
            .trace
            .get_or_insert_with(DispatchTrace::default)
            .clone()
    }

    pub fn dispatch_authored_action(
        &mut self,
        target: u64,
        name: &str,
        payload: &[u8],
    ) -> Result<bool, AuthoredDispatchRefusal> {
        let target = NodeId::from_raw(target);
        if !self.doc.dom().is_live(target) {
            return Err(AuthoredDispatchRefusal::TargetGone);
        }
        let Some(turn) = self.walk_authored(target, name, payload, None)? else {
            return Ok(true);
        };
        Ok(turn.apply(self, |_, allowed| allowed))
    }

    pub(super) fn walk_authored(
        &mut self,
        target: NodeId,
        name: &str,
        payload: &[u8],
        activation: Option<NodeId>,
    ) -> Result<Option<Turn>, AuthoredDispatchRefusal> {
        self.events
            .as_mut()
            .map(|events| events.walk(self.doc.dom(), target, name, payload, activation))
            .transpose()
    }
}
