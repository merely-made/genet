// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use document_session_api::session_engine::{
    HostMutation, HostMutationOp, HostMutationReport, HostNewNode, HostTarget,
};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, NodeKind, QualName};

use super::livery::element_with_id;

pub(super) struct MutationPlan<'a> {
    writes: Vec<(NodeId, &'a HostMutationOp)>,
    unresolved: usize,
}

impl<'a> MutationPlan<'a> {
    pub(super) fn resolve(dom: &ScriptedDom, mutations: &'a [HostMutation]) -> Self {
        let writes: Vec<_> = mutations
            .iter()
            .filter_map(|mutation| {
                let node = match &mutation.target {
                    HostTarget::Id(id) => element_with_id(dom, id),
                    HostTarget::Node(raw) => {
                        let node = NodeId::from_raw(*raw);
                        dom.is_live(node).then_some(node)
                    },
                }?;
                Some((node, &mutation.op))
            })
            .collect();
        Self {
            unresolved: mutations.len() - writes.len(),
            writes,
        }
    }

    pub(super) fn empty_report(&self) -> Option<HostMutationReport> {
        self.writes.is_empty().then_some(HostMutationReport {
            missed: self.unresolved,
            ..Default::default()
        })
    }

    pub(super) fn apply(self, dom: &mut ScriptedDom) -> HostMutationReport {
        let mut report = HostMutationReport {
            missed: self.unresolved,
            ..Default::default()
        };
        for (node, op) in self.writes {
            // An earlier write may have removed a previously resolved target.
            if dom.is_live(node) && apply_one(dom, node, op) {
                report.applied += 1;
            } else {
                report.missed += 1;
            }
        }
        report
    }
}

fn apply_one(dom: &mut ScriptedDom, target: NodeId, op: &HostMutationOp) -> bool {
    match op {
        HostMutationOp::SetAttribute { name, value } => {
            dom.set_attribute(target, qual(name), value)
        },
        HostMutationOp::RemoveAttribute { name } => dom.remove_attribute(target, qual(name)),
        HostMutationOp::AppendChild { tag, class, text } => {
            let child = element(dom, tag, class.as_deref(), text.as_deref());
            dom.append_child(target, child);
        },
        HostMutationOp::AppendNode { node } => {
            let child = new_node(dom, node);
            dom.append_child(target, child);
        },
        HostMutationOp::InsertBefore { node } => {
            let Some(parent) = dom.parent(target) else {
                return false;
            };
            let child = new_node(dom, node);
            dom.insert_before(parent, child, Some(target));
        },
        HostMutationOp::SetText { text } => {
            if !matches!(dom.kind(target), NodeKind::Text | NodeKind::Comment) {
                return false;
            }
            dom.set_text(target, text);
        },
        HostMutationOp::Remove => {
            if dom.parent(target).is_none() {
                return false;
            }
            dom.remove(target);
        },
        HostMutationOp::RemoveLastChild => {
            let last = dom
                .dom_children(target)
                .filter(|child| dom.kind(*child) == NodeKind::Element)
                .last();
            let Some(child) = last else { return false };
            dom.remove(child);
        },
    }
    true
}

fn qual(name: &str) -> QualName {
    QualName::new(None, Namespace::default(), LocalName::from(name))
}

fn new_node(dom: &mut ScriptedDom, node: &HostNewNode) -> NodeId {
    match node {
        HostNewNode::Element { tag, class, text } => {
            element(dom, tag, class.as_deref(), text.as_deref())
        },
        HostNewNode::Text(text) => dom.create_text(text),
        HostNewNode::Comment(text) => dom.create_comment(text),
    }
}

fn element(dom: &mut ScriptedDom, tag: &str, class: Option<&str>, text: Option<&str>) -> NodeId {
    let child = dom.create_element(qual(tag));
    if let Some(class) = class {
        dom.set_attribute(child, qual("class"), class);
    }
    if let Some(text) = text {
        let text = dom.create_text(text);
        dom.append_child(child, text);
    }
    child
}
