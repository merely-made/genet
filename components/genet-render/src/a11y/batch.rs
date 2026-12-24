use std::collections::HashSet;
use std::hash::Hash;

use layout_dom_api::{DomMutation, LayoutDom, flat_parent};

use super::name::REFERENCE_ATTRIBUTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    NoRestyledSet,
    ScrollOffsetsChanged,
    UnsupportedMutation,
    ReferenceAttributeWritten,
    ReferenceChanged,
    ReferenceLeavesSubtree,
    RemovedReferenceToKeptNode,
    ChangeInsideReferencedNode,
    ChangeInsideLabel,
    ShadowTree,
    ProjectionChanged,
    NativeTable,
}

/// What a set of mutations comes down to.
pub(super) struct Batch<Id> {
    pub(super) inserted: HashSet<Id>,
    /// What was taken from its place. It can be somewhere else now.
    pub(super) uprooted: Vec<Id>,
    pub(super) touched: Vec<Id>,
}

impl<Id: Copy + Eq + Hash> Batch<Id> {
    pub(super) fn classify<D: LayoutDom<NodeId = Id>>(
        dom: &D,
        mutations: &[DomMutation<Id>],
    ) -> Result<Self, Refusal> {
        let mut batch = Self {
            inserted: HashSet::new(),
            uprooted: Vec::new(),
            touched: Vec::new(),
        };
        let mut written = Vec::new();
        for mutation in mutations {
            match mutation {
                DomMutation::Inserted { node, .. } => {
                    batch.inserted.insert(*node);
                },
                DomMutation::Removed {
                    node,
                    former_parent,
                } => {
                    batch.uprooted.push(*node);
                    batch.touched.push(*former_parent);
                },
                DomMutation::Moved {
                    node, from_parent, ..
                } => {
                    batch.inserted.insert(*node);
                    batch.uprooted.push(*node);
                    batch.touched.push(*from_parent);
                },
                DomMutation::AttributeChanged { node, name, .. } => {
                    written.push((*node, REFERENCE_ATTRIBUTES.contains(&&*name.local)));
                },
                DomMutation::CharacterDataChanged { node } => written.push((*node, false)),
                _ => return Err(Refusal::UnsupportedMutation),
            }
        }
        for (node, reference) in written {
            if !dom.is_live(node) || batch.root_of(dom, node).is_some() {
                continue;
            }
            if reference {
                return Err(Refusal::ReferenceAttributeWritten);
            }
            batch.touched.push(node);
        }
        Ok(batch)
    }

    /// The top of the inserted part that a node lies in.
    pub(super) fn root_of<D: LayoutDom<NodeId = Id>>(&self, dom: &D, node: Id) -> Option<Id> {
        let mut at = node;
        loop {
            let parent = flat_parent(dom, at);
            if self.inserted.contains(&at) && parent.is_none_or(|p| !self.inserted.contains(&p)) {
                return Some(at);
            }
            at = parent?;
        }
    }
}
