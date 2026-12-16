// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use document_session_api::session_engine::HostTarget;
use genet_events::bindings::{
    BindingAttribute, BindingError, BindingKey, Bindings, binding_attribute,
};
use genet_events::{
    DispatchTrace, Invocation, InvokeResult, Invoker, Listener, Owner, Registry, TargetKey,
};
use genet_scripted_dom::{NodeId, ScriptedDom, source_reconcile::ReconcileReport};
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use script_engine_api::ScriptEngine;

use super::super::authored_declarations::DeclarationSlots;
use super::ScriptedDocumentSession;

pub type DeferredDomWork = Box<dyn FnOnce(&mut ScriptedDom)>;
pub type AuthoredScriptedCallback =
    Box<dyn FnMut(&str, HostTarget) -> (InvokeResult, Option<DeferredDomWork>)>;

pub(super) type BindingsHandle = Rc<RefCell<ForeignBindings>>;

pub(super) struct ForeignBindings {
    mount: u64,
    bindings: Bindings,
    callbacks: HashMap<u64, AuthoredScriptedCallback>,
    declarations: DeclarationSlots<AuthoredScriptedCallback>,
    work: HashMap<u64, Vec<DeferredDomWork>>,
}

impl ForeignBindings {
    pub(super) fn reconcile_callbacks(
        &mut self,
        dom: &ScriptedDom,
        report: &ReconcileReport,
        registry: &mut Registry,
    ) {
        self.declarations.reconcile(
            dom,
            report,
            &mut self.bindings,
            registry,
            &mut self.callbacks,
        );
    }
}

struct ForeignInvoker(BindingsHandle);

impl Invoker for ForeignInvoker {
    fn invoke(&mut self, call: Invocation<'_>) -> InvokeResult {
        if call.listener.owner != Owner::AUTHORED {
            return InvokeResult::default();
        }
        let Some(TargetKey::Node(target)) = call.target else {
            return InvokeResult::default();
        };
        let Ok(mut bound) = self.0.try_borrow_mut() else {
            return InvokeResult::default();
        };
        let Some(callback) = bound.callbacks.get_mut(&call.listener.token) else {
            return InvokeResult::default();
        };
        let (flags, work) = callback(&call.listener.event_type, HostTarget::Node(target.raw()));
        if let Some(work) = work {
            bound.work.entry(call.dispatch).or_default().push(work);
        }
        flags
    }

    fn listener_generation(&self, _: TargetKey, listener: &Listener) -> Option<u64> {
        self.0
            .try_borrow()
            .ok()?
            .bindings
            .lookup(listener.owner, listener.token)
            .map(|slot| slot.generation)
    }
}

impl<E: ScriptEngine> ScriptedDocumentSession<E> {
    pub fn bind_authored_callback(
        &mut self,
        raw_node: u64,
        attribute: &str,
        callback: impl FnMut(&str, HostTarget) -> (InvokeResult, Option<DeferredDomWork>) + 'static,
    ) -> Result<BindingKey, BindingError> {
        let node = NodeId::from_raw(raw_node);
        let (mount, binding) = self.doc.with_dom(|dom| {
            if !dom.is_live(node) {
                return Err(BindingError::UnknownBinding);
            }
            let value = dom
                .attribute(node, &Namespace::default(), &LocalName::from(attribute))
                .ok_or(BindingError::UnknownBinding)?;
            let binding = binding_attribute(dom, node, attribute, value)
                .ok_or(BindingError::InvalidAction)?;
            if binding.module.is_none() || binding.entry.is_empty() {
                return Err(BindingError::UnknownBinding);
            }
            Ok((u64::from(dom.arena_id()), binding))
        })?;
        let registry = self.doc.event_registry();
        let mut bound = self.ensure_authored_events(mount).borrow_mut();
        let key = bound.bindings.bind(
            &mut registry.borrow_mut(),
            TargetKey::Node(node),
            &binding.action,
            binding.capture,
        )?;
        bound.callbacks.insert(key.token, Box::new(callback));
        bound.declarations.record(node, attribute, key, binding);
        Ok(key)
    }

    /// Resolve updated source declarations with the document owner's grants.
    pub fn set_authored_callback_resolver(
        &mut self,
        resolver: impl FnMut(NodeId, &BindingAttribute) -> Option<AuthoredScriptedCallback> + 'static,
    ) {
        let mount = self.doc.with_dom(|dom| u64::from(dom.arena_id()));
        self.ensure_authored_events(mount)
            .borrow_mut()
            .declarations
            .set_resolver(resolver);
    }

    fn ensure_authored_events(&mut self, mount: u64) -> &BindingsHandle {
        if self
            .authored_events
            .as_ref()
            .is_none_or(|current| current.borrow().mount != mount)
        {
            let bound = Rc::new(RefCell::new(ForeignBindings {
                mount,
                bindings: Bindings::new(mount),
                callbacks: HashMap::new(),
                declarations: DeclarationSlots::default(),
                work: HashMap::new(),
            }));
            let work = bound.clone();
            self.doc.install_authored_events(
                Box::new(ForeignInvoker(bound.clone())),
                move |dispatch| work.borrow_mut().work.remove(&dispatch).unwrap_or_default(),
            );
            self.authored_events = Some(bound);
        }
        self.authored_events.as_ref().expect("mount was installed")
    }

    pub fn unbind_authored_callback(&mut self, key: BindingKey) -> bool {
        let Some(bound) = self.authored_events.as_ref() else {
            return false;
        };
        let mut bound = bound.borrow_mut();
        if !bound
            .bindings
            .unbind(&mut self.doc.event_registry().borrow_mut(), key)
        {
            return false;
        }
        bound.callbacks.remove(&key.token);
        bound.declarations.forget(key);
        true
    }

    pub fn trace_authored_events(&mut self) -> DispatchTrace {
        self.doc.trace_authored_events()
    }
}
