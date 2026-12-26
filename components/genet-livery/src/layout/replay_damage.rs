//! What a batch of DOM changes reaches.

use layout_dom_api::DomMutation;

use super::*;
use crate::shown_children::opens_details;

pub(super) struct Damage<Id> {
    pub(super) nodes: HashSet<Id>,
    pub(super) structural: bool,
}

pub(super) fn damage<D: LayoutDom>(
    dom: &D,
    mutations: &[DomMutation<D::NodeId>],
) -> Damage<D::NodeId>
where
    D::NodeId: Copy + Eq + Hash,
{
    let mut damage = Damage {
        nodes: HashSet::new(),
        structural: false,
    };
    for mutation in mutations {
        let (nodes, structural) = match mutation {
            DomMutation::AttributeChanged { name, .. } if only_styles_read(name) => continue,
            DomMutation::AttributeChanged { node, .. } if opens_details(dom, mutation) => {
                ([Some(*node), None], true)
            },
            DomMutation::AttributeChanged { node, .. }
            | DomMutation::CharacterDataChanged { node }
            | DomMutation::FormControlStateChanged { node }
            | DomMutation::FormControlInteractionStateChanged { node }
            | DomMutation::OptionStateChanged { node }
            | DomMutation::FormControlCustomValidityChanged { node } => {
                ([Some(*node), None], false)
            },
            DomMutation::Inserted { parent, .. } => ([Some(*parent), None], true),
            DomMutation::Removed { former_parent, .. } => ([Some(*former_parent), None], true),
            DomMutation::SubtreeReplaced { node } => ([Some(*node), None], true),
            DomMutation::Moved {
                from_parent,
                to_parent,
                ..
            } => ([Some(*from_parent), Some(*to_parent)], true),
        };
        damage.structural |= structural;
        damage.nodes.extend(
            nodes
                .into_iter()
                .flatten()
                .filter(|node| dom.is_live(*node)),
        );
    }
    damage
}

/// Attributes that reach layout only through the cascade.
fn only_styles_read(name: &layout_dom_api::QualName) -> bool {
    let local = name.local.as_str();
    name.ns.as_str().is_empty()
        && (matches!(
            local,
            "class" | "id" | "style" | "title" | "role" | "tabindex"
        ) || local.starts_with("data-")
            || local.starts_with("aria-"))
}

/// The boxes of a node, or of the nearest ancestor that has any.
pub(super) fn boxes_reached_by<D: LayoutDom>(
    dom: &D,
    boxes: &buckram::CssBoxTree<D::NodeId>,
    node: D::NodeId,
) -> Vec<BoxId>
where
    D::NodeId: Copy + Eq + Hash,
{
    let mut current = Some(node);
    while let Some(node) = current {
        let own = boxes.boxes_for_node(node);
        if !own.is_empty() {
            return own.to_vec();
        }
        current = dom.assigned_slot(node).or_else(|| dom.parent(node));
    }
    boxes.roots().to_vec()
}

/// The nearest boxes under a node that has none, as with `display: contents`.
pub(super) fn boxes_below<D: LayoutDom>(
    dom: &D,
    boxes: &buckram::CssBoxTree<D::NodeId>,
    node: D::NodeId,
) -> Vec<BoxId>
where
    D::NodeId: Copy + Eq + Hash,
{
    let mut found = Vec::new();
    let mut pending = dom.flat_children(node).collect::<Vec<_>>();
    while let Some(node) = pending.pop() {
        let own = boxes.boxes_for_node(node);
        if own.is_empty() {
            pending.extend(dom.flat_children(node));
        } else {
            found.extend_from_slice(own);
        }
    }
    found
}
