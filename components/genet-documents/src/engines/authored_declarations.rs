// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::collections::{HashMap, HashSet};

use genet_events::bindings::{BindingAttribute, BindingKey, Bindings, binding_attribute};
use genet_events::{Registry, TargetKey};
use genet_scripted_dom::{NodeId, ScriptedDom, source_reconcile::ReconcileReport};
use layout_dom_api::{LayoutDom, LocalName, Namespace};

type Declaration = (NodeId, String);
type Resolver<C> = Box<dyn FnMut(NodeId, &BindingAttribute) -> Option<C>>;

/// Authored syntax supplies a logical name only; a document owner decides
/// whether to resolve it to a trusted callable.
pub(super) struct DeclarationSlots<C> {
    live: HashMap<Declaration, (BindingKey, BindingAttribute)>,
    resolver: Option<Resolver<C>>,
}

impl<C> Default for DeclarationSlots<C> {
    fn default() -> Self {
        Self {
            live: HashMap::new(),
            resolver: None,
        }
    }
}

impl<C> DeclarationSlots<C> {
    pub fn set_resolver(
        &mut self,
        resolver: impl FnMut(NodeId, &BindingAttribute) -> Option<C> + 'static,
    ) {
        self.resolver = Some(Box::new(resolver));
    }

    pub fn record(&mut self, node: NodeId, name: &str, key: BindingKey, decl: BindingAttribute) {
        self.live.insert((node, name.into()), (key, decl));
    }

    pub fn forget(&mut self, key: BindingKey) {
        self.live.retain(|_, (current, _)| *current != key);
    }

    pub fn reconcile(
        &mut self,
        dom: &ScriptedDom,
        report: &ReconcileReport,
        bindings: &mut Bindings,
        registry: &mut Registry,
        callbacks: &mut HashMap<u64, C>,
    ) {
        let mut affected = Vec::new();
        let mut seen = HashSet::new();
        let mut add = |node, name: &str| {
            let declaration = (node, name.to_owned());
            if seen.insert(declaration.clone()) {
                affected.push(declaration);
            }
        };
        for &(node, ref name) in &report.binding_changes {
            if name != "data-handlers" {
                add(node, name);
            }
        }
        for &root in &report.binding_scopes {
            if !dom.is_live(root) || !dom.is_connected(root) {
                continue;
            }
            let mut pending = vec![root];
            while let Some(node) = pending.pop() {
                for attr in dom.attributes(node) {
                    let name = attr.name.local.as_str();
                    if attr.name.ns.as_str().is_empty()
                        && (name.starts_with("data-on-") || name.starts_with("data-oncapture-"))
                    {
                        add(node, name);
                    }
                }
                let children: Vec<_> = dom.dom_children(node).collect();
                pending.extend(children.into_iter().rev());
                pending.extend(dom.shadow_root(node));
            }
        }
        for &(node, ref name) in self.live.keys() {
            if !dom.is_live(node) || !dom.is_connected(node) {
                add(node, name);
            }
        }
        for (node, name) in affected {
            let next = live_declaration(dom, node, &name);
            let declaration = (node, name);
            let existing = self.live.get(&declaration);
            if existing.is_some_and(|(_, old)| Some(old) == next.as_ref()) {
                continue;
            }
            let admitted = next.and_then(|next| {
                let callback = self.resolver.as_mut()?(node, &next)?;
                Some((next, callback))
            });
            if let Some((next, callback)) = admitted {
                let key = if let Some(&(key, _)) = existing {
                    bindings.retarget(key).map(|_| key)
                } else {
                    bindings.bind(registry, TargetKey::Node(node), &next.action, next.capture)
                };
                if let Ok(key) = key {
                    callbacks.insert(key.token, callback);
                    self.live.insert(declaration, (key, next));
                    continue;
                }
            }
            if let Some((key, _)) = self.live.remove(&declaration) {
                bindings.unbind(registry, key);
                callbacks.remove(&key.token);
            }
        }
    }
}

fn live_declaration(dom: &ScriptedDom, node: NodeId, name: &str) -> Option<BindingAttribute> {
    (dom.is_live(node) && dom.is_connected(node)).then_some(())?;
    let value = dom.attribute(node, &Namespace::default(), &LocalName::from(name))?;
    let decl = binding_attribute(dom, node, name, &value)?;
    (decl.module.is_some() && !decl.entry.is_empty()).then_some(decl)
}
