// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use genet_events::bindings::{BindingKey, Bindings};
use script_engine_api::RealmError;

use super::*;

pub(super) fn record(cx: &impl CallCx, target: TargetKey, event: &str, token: u64, capture: bool) {
    let Some(host) = current_host(cx) else { return };
    let mount = match target {
        TargetKey::Node(node) => owner_host(&host, node).map_or_else(
            || host.borrow().dom.arena_id(),
            |(_, owner)| owner.borrow().dom.arena_id(),
        ),
        _ => host.borrow().dom.arena_id(),
    };
    let agent = host.borrow().agent.upgrade();
    if let Some(agent) = agent {
        let mount = u64::from(mount);
        agent
            .borrow_mut()
            .script_bindings
            .entry(mount)
            .or_insert_with(|| Bindings::new(mount))
            .record_script(target, token, event, capture);
    }
}

pub(super) fn forget(agent: &mut AgentState, token: u64) {
    for bindings in agent.script_bindings.values_mut() {
        bindings.forget_script(token);
    }
}

impl<E: ScriptEngine> Runtime<E> {
    pub fn script_listener_bindings(
        &self,
        target: NodeId,
        event: &str,
        capture: bool,
    ) -> Vec<BindingKey> {
        let agent = self.agent.borrow();
        agent
            .script_bindings
            .values()
            .flat_map(|bindings| bindings.script_keys(TargetKey::Node(target), event, capture))
            .collect()
    }

    pub fn is_script_binding_current(&self, key: BindingKey, generation: u64) -> bool {
        self.agent
            .borrow()
            .script_bindings
            .get(&key.mount)
            .is_some_and(|bindings| bindings.lookup_generation(key, generation).is_some())
    }

    /// Replace the function behind a live listener without changing its DOM
    /// registration. Its realm holds old identities weakly and remains the
    /// authority for duplicate and removal checks.
    pub fn rebind_script_listener(
        &mut self,
        key: BindingKey,
        replacement: E::Value,
    ) -> Result<u64, RealmError> {
        const GONE: RealmError = RealmError::Refused("script listener is no longer registered");
        let target = {
            let agent = self.agent.borrow();
            let slot = agent
                .script_bindings
                .get(&key.mount)
                .and_then(|bindings| bindings.lookup(key.owner, key.token))
                .ok_or(GONE)?;
            if slot.owner != Owner::SCRIPT || slot.generation == u64::MAX {
                return Err(RealmError::Refused("script listener cannot be rebound"));
            }
            slot.target
        };
        let TargetKey::Node(node) = target else {
            return Err(RealmError::Refused("binding is not on a DOM node"));
        };
        let (realm, _) = owner_host(&self.host, node).ok_or(GONE)?;
        let function = self
            .agent
            .borrow()
            .task_hooks
            .get(&(realm, "__rebindEventListener"))
            .cloned()
            .ok_or(RealmError::Refused("listener realm is no longer available"))?;
        let function = function
            .downcast_ref::<E::Value>()
            .ok_or(RealmError::Unsupported)?;
        let args = [
            self.engine.host_string(&node.raw().to_string())?,
            self.engine.host_string(&key.token.to_string())?,
            replacement,
        ];
        let result = self.engine.call_function(function, function, &args)?;
        if !self
            .task_boolean(&result)
            .map_err(|error| RealmError::Engine(self.engine.describe_error(&error)))?
        {
            return Err(RealmError::Refused(
                "replacement is invalid or belongs to another live registration",
            ));
        }
        self.agent
            .borrow_mut()
            .script_bindings
            .get_mut(&key.mount)
            .ok_or(GONE)?
            .retarget(key)
            .map_err(|_| RealmError::Refused("script listener cannot be rebound"))
    }
}
