// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Authored listener identity. A host decides which logical module names are
//! admitted and owns the callables, grants and commands behind these slots.

use std::collections::HashMap;
use std::fmt;

use genet_scripted_dom::ScriptedDom;
use layout_dom_api::{LayoutDom, LocalName, Namespace};

use crate::{ListenerSpec, Owner, Registry, TargetKey};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct BindingKey {
    pub mount: u64,
    pub owner: Owner,
    pub token: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BindingSlot {
    pub target: TargetKey,
    pub owner: Owner,
    pub token: u64,
    pub event_type: Box<str>,
    pub capture: bool,
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindingError {
    InvalidAction,
    Duplicate,
    UnknownBinding,
    Exhausted,
}

impl fmt::Display for BindingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidAction => "invalid authored action name",
            Self::Duplicate => "this authored action and phase already have a binding",
            Self::UnknownBinding => "binding is not registered in this mount",
            Self::Exhausted => "binding identities exhausted",
        })
    }
}

impl std::error::Error for BindingError {}

/// One mount's registration map. Tokens remain stable across a retarget and
/// are never issued again after unbind. A historical generation can be used
/// to refuse lookup rather than opening a replacement definition.
pub struct Bindings {
    mount: u64,
    next_token: u64,
    slots: HashMap<(Owner, u64), BindingSlot>,
}

impl Bindings {
    pub fn new(mount: u64) -> Self {
        Self {
            mount,
            next_token: 0,
            slots: HashMap::new(),
        }
    }

    pub fn lookup(&self, owner: Owner, token: u64) -> Option<&BindingSlot> {
        self.slots.get(&(owner, token))
    }

    pub fn lookup_generation(&self, key: BindingKey, generation: u64) -> Option<&BindingSlot> {
        (key.mount == self.mount).then_some(())?;
        self.lookup(key.owner, key.token)
            .filter(|slot| slot.generation == generation)
    }

    /// Attach source tooling to a script slot already installed in the same
    /// dispatch registry. JavaScript owns callable identity and weak aliases.
    pub fn record_script(&mut self, target: TargetKey, token: u64, event_type: &str, capture: bool) {
        self.slots.entry((Owner::SCRIPT, token)).or_insert_with(|| BindingSlot {
            target, owner: Owner::SCRIPT, token, event_type: event_type.into(), capture, generation: 1,
        });
    }

    pub fn script_keys(&self, target: TargetKey, event_type: &str, capture: bool) -> Vec<BindingKey> {
        let mut keys: Vec<_> = self.slots.values().filter(|slot| {
            slot.owner == Owner::SCRIPT && slot.target == target && slot.event_type.as_ref() == event_type && slot.capture == capture
        }).map(|slot| BindingKey { mount: self.mount, owner: slot.owner, token: slot.token }).collect();
        keys.sort_by_key(|key| key.token);
        keys
    }

    pub fn forget_script(&mut self, token: u64) {
        self.slots.remove(&(Owner::SCRIPT, token));
    }

    pub fn forget_script_target(&mut self, target: TargetKey) {
        self.slots.retain(|_, slot| slot.owner != Owner::SCRIPT || slot.target != target);
    }

    pub fn retain_script_slots(&mut self, mut live: impl FnMut(&BindingSlot) -> bool) {
        self.slots.retain(|_, slot| slot.owner != Owner::SCRIPT || live(slot));
    }

    pub fn bind(
        &mut self,
        registry: &mut Registry,
        target: TargetKey,
        event_type: &str,
        capture: bool,
    ) -> Result<BindingKey, BindingError> {
        if !valid_action(event_type) {
            return Err(BindingError::InvalidAction);
        }
        let owner = Owner::AUTHORED;
        if registry
            .snapshot(target, event_type)
            .iter()
            .any(|item| item.owner == owner && item.capture == capture)
        {
            return Err(BindingError::Duplicate);
        }
        let token = self
            .next_token
            .checked_add(1)
            .ok_or(BindingError::Exhausted)?;
        registry
            .add(
                target,
                ListenerSpec {
                    owner,
                    token,
                    event_type: event_type.into(),
                    capture,
                    once: false,
                    passive: false,
                },
            )
            .ok_or(BindingError::Duplicate)?;
        self.next_token = token;
        self.slots.insert(
            (owner, token),
            BindingSlot {
                target,
                owner,
                token,
                event_type: event_type.into(),
                capture,
                generation: 1,
            },
        );
        Ok(BindingKey {
            mount: self.mount,
            owner,
            token,
        })
    }

    /// Advance one registration's callable generation without removing that
    /// listener or changing its phase/order in the event registry.
    pub fn retarget(&mut self, key: BindingKey) -> Result<u64, BindingError> {
        if key.mount != self.mount {
            return Err(BindingError::UnknownBinding);
        }
        let slot = self
            .slots
            .get_mut(&(key.owner, key.token))
            .ok_or(BindingError::UnknownBinding)?;
        slot.generation = slot
            .generation
            .checked_add(1)
            .ok_or(BindingError::Exhausted)?;
        Ok(slot.generation)
    }

    pub fn unbind(&mut self, registry: &mut Registry, key: BindingKey) -> bool {
        if key.mount != self.mount {
            return false;
        }
        let Some(slot) = self.slots.remove(&(key.owner, key.token)) else {
            return false;
        };
        registry.remove(
            slot.target,
            slot.owner,
            slot.token,
            &slot.event_type,
            slot.capture,
        );
        true
    }
}

/// The authored attribute and its unresolved logical entry. There is no file
/// or runtime lookup here; a missing module is inspectable but inert.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BindingAttribute {
    pub action: Box<str>,
    pub capture: bool,
    pub scope: TargetKey,
    pub module: Option<Box<str>>,
    pub entry: Box<str>,
}

pub fn binding_attribute(
    dom: &ScriptedDom,
    target: genet_scripted_dom::NodeId,
    name: &str,
    value: &str,
) -> Option<BindingAttribute> {
    let (action, capture) = if let Some(action) = name.strip_prefix("data-oncapture-") {
        (action, true)
    } else {
        (name.strip_prefix("data-on-")?, false)
    };
    if !valid_action(action) {
        return None;
    }
    let (module, entry, scope) = match value.split_once('#') {
        Some((explicit, entry)) => (nonempty(explicit), entry, target),
        None => {
            let mut cursor = Some(target);
            let mut inherited = (None, value, target);
            while let Some(node) = cursor {
                if let Some(module) = dom.attribute(
                    node,
                    &Namespace::default(),
                    &LocalName::from("data-handlers"),
                ) {
                    inherited = (nonempty(module.as_ref()), value, node);
                    break;
                }
                cursor = dom.parent(node);
            }
            inherited
        },
    };
    Some(BindingAttribute {
        action: action.into(),
        capture,
        scope: TargetKey::Node(scope),
        module,
        entry: entry.into(),
    })
}

fn nonempty(value: &str) -> Option<Box<str>> {
    (!value.is_empty()).then(|| value.into())
}

fn valid_action(action: &str) -> bool {
    !action.is_empty()
        && action
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

#[cfg(test)]
mod tests;
