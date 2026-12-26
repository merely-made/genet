use std::collections::HashSet;
use std::hash::Hash;

use layout_dom_api::{DomMutation, LayoutDom, NodeKind, flat_parent};

use super::attributes::html_tag;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    NoRestyledSet,
    ScrollOffsetsChanged,
    ShadowTree,
    ProjectionChanged,
    NativeTable,
}

/// What a set of mutations comes down to.
pub(super) struct Batch<Id> {
    pub(super) inserted: HashSet<Id>,
    /// What was taken from its place. It can be somewhere else now.
    pub(super) uprooted: Vec<Id>,
    /// What got other nodes for all it held.
    pub(super) refilled: Vec<Id>,
    pub(super) touched: Vec<Id>,
}

impl<Id: Copy + Eq + Hash> Batch<Id> {
    pub(super) fn classify<D: LayoutDom<NodeId = Id>>(
        dom: &D,
        mutations: &[DomMutation<Id>],
    ) -> Self {
        let mut batch = Self {
            inserted: HashSet::new(),
            uprooted: Vec::new(),
            refilled: Vec::new(),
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
                    written.push(*node);
                    // The text right in a `details` has a box only while it is open.
                    if name.local.as_str() == "open" && html_tag(dom, *node) == Some("details") {
                        let children = dom.flat_children(*node);
                        written.extend(children.filter(|child| dom.kind(*child).is_text()));
                    }
                },
                DomMutation::CharacterDataChanged { node }
                | DomMutation::FormControlStateChanged { node }
                | DomMutation::FormControlInteractionStateChanged { node }
                | DomMutation::FormControlCustomValidityChanged { node }
                | DomMutation::OptionStateChanged { node } => written.push(*node),
                DomMutation::SubtreeReplaced { node } => {
                    batch.refilled.push(*node);
                    batch.touched.push(*node);
                },
            }
        }
        let kept = |node: &Id| dom.is_live(*node) && batch.root_of(dom, *node).is_none();
        let written: Vec<_> = written.into_iter().filter(kept).collect();
        batch.touched.extend(written);
        batch
    }

    /// Whether an element stayed where it was.
    pub(super) fn was_there<D: LayoutDom<NodeId = Id>>(&self, dom: &D, node: Id) -> bool {
        dom.is_live(node)
            && dom.kind(node) == NodeKind::Element
            && self.root_of(dom, node).is_none()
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
