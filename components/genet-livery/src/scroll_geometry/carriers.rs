use std::{collections::HashMap, hash::Hash};

use buckram::{ContainingBlock, PositioningScheme};

use crate::LiveryLayout;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Carrier<Id> {
    Node(Id),
    Page,
    Window,
}

pub fn carrier<Id>(fragments: &LiveryLayout<Id>, node: Id) -> Carrier<Id>
where
    Id: Copy + Eq + Hash,
{
    let boxes = fragments.boxes();
    let Some(css_box) = fragments.outer_box(node).or_else(|| {
        boxes
            .boxes_for_node(node)
            .iter()
            .map(|id| &boxes[*id])
            .find(|part| matches!(part.origin, buckram::BoxOrigin::Text(_)))
    }) else {
        return Carrier::Page;
    };
    let holder = match (css_box.positioning, css_box.containing_block) {
        (scheme, _) if scheme.is_in_flow() => css_box.parent(),
        (_, ContainingBlock::Box(holder)) => Some(holder),
        (PositioningScheme::Fixed, ContainingBlock::Initial) => return Carrier::Window,
        (_, ContainingBlock::Initial) => None,
    };
    std::iter::successors(holder, |id| boxes[*id].parent())
        .filter_map(|id| boxes.origin_node(id))
        .find(|owner| *owner != node)
        .map_or(Carrier::Page, Carrier::Node)
}

pub fn carriers<Id>(fragments: &LiveryLayout<Id>, node: Id) -> impl Iterator<Item = Id> + '_
where
    Id: Copy + Eq + Hash,
{
    let next = move |id: Id| match carrier(fragments, id) {
        Carrier::Node(holder) => Some(holder),
        Carrier::Page | Carrier::Window => None,
    };
    std::iter::successors(next(node), move |id| next(*id))
}

pub fn ancestor_scroll<Id>(
    fragments: &LiveryLayout<Id>,
    offsets: &HashMap<Id, (f32, f32)>,
    node: Id,
) -> (f32, f32)
where
    Id: Copy + Eq + Hash,
{
    let mut sum = (0.0, 0.0);
    let mut current = node;
    loop {
        match carrier(fragments, current) {
            Carrier::Node(holder) => {
                let (x, y) = offsets.get(&holder).copied().unwrap_or_default();
                sum = (sum.0 + x, sum.1 + y);
                current = holder;
            },
            Carrier::Page => return sum,
            Carrier::Window => {
                let (x, y) = fragments.page_scroll();
                return (sum.0 - x, sum.1 - y);
            },
        }
    }
}
