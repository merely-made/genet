// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Pointer candidates follow the same bounded stacking phases and inverse
//! plane geometry as paint, including flattened descendants of scroll containers.

use super::*;
use crate::{
    paint::{StackingOrder, sort_preserve_3d_runs, stacking_order},
    placement::PlacementState,
};

/// Topmost pointer-enabled element at a document-space CSS pixel position.
pub fn hit_test<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    x: f32,
    y: f32,
) -> Option<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    hit_test_with_scroll(dom, styles, fragments, &HashMap::new(), x, y)
}

/// Numeric z-index starts a context only on positioned boxes or flex/grid items.
pub(crate) fn z_index_stacking_level<Id>(
    styles: &StylePlane<Id>,
    id: Id,
    flex_grid_item: bool,
) -> Option<i32>
where
    Id: Copy + Eq + Hash,
{
    let style = styles.get(id)?;
    let livery::values::ZIndex::Integer(level) = style.z_index else {
        return None;
    };
    (style.position != CssPosition::Static || flex_grid_item).then_some(level)
}

/// Stable CSS order-modified children shared with paint.
pub(crate) fn order_modified_children<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    parent: D::NodeId,
) -> Vec<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let mut children = dom.flat_children(parent).collect::<Vec<_>>();
    if styles.get(parent).is_some_and(|style| {
        matches!(
            style.display,
            CssDisplay::Flex | CssDisplay::Grid | CssDisplay::InlineGrid
        )
    }) {
        children.sort_by_key(|child| styles.get(*child).map_or(0, |style| style.order.value()));
    }
    children
}

#[cfg(test)]
pub(in crate::layout) fn stacking_paint_children<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    parent: D::NodeId,
) -> Vec<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let mut children = order_modified_children(dom, styles, parent);
    children.sort_by_key(|child| {
        stacking_order(
            dom,
            styles,
            *child,
            crate::paint::is_blockified_item(fragments, *child),
        )
        .map_or(0, StackingOrder::level)
    });
    children
}

/// Hit-test a retained fragment plane with per-element content scroll offsets.
/// The caller adds document scroll to viewport pointer coordinates. CSS
/// transforms are inverted exactly; a rotated AABB never admits a hit by itself.
pub fn hit_test_with_scroll<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    x: f32,
    y: f32,
) -> Option<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let mut winner = None;
    visit_hits(dom, styles, fragments, scroll_offsets, x, y, &mut |id| {
        winner = Some(id)
    });
    winner
}

/// All pointer-enabled elements at a document-space point in front-to-back
/// paint order. Adjacent boxes for one element contribute one entry. A
/// different element can be painted between an element and its pseudo box.
pub fn hit_test_all_with_scroll<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    x: f32,
    y: f32,
) -> Vec<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let mut hits = Vec::new();
    visit_hits(dom, styles, fragments, scroll_offsets, x, y, &mut |id| {
        if hits.last() != Some(&id) {
            hits.push(id);
        }
    });
    hits.reverse();
    hits
}

fn visit_hits<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    x: f32,
    y: f32,
    record: &mut dyn FnMut(D::NodeId),
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if x.is_finite() && y.is_finite() {
        HitTestState {
            dom,
            styles,
            fragments,
            scroll_offsets,
            x,
            y,
            record,
        }
        .visit(dom.document(), &PlacementState::default(), None);
    }
}

struct StackingEntry<Id> {
    id: Id,
    order: StackingOrder,
    placement: PlacementState,
    pseudo: bool,
}

struct HitTestState<'a, D: LayoutDom>
where
    D::NodeId: Copy + Eq + Hash,
{
    dom: &'a D,
    styles: &'a StylePlane<D::NodeId>,
    fragments: &'a LiveryLayout<D::NodeId>,
    scroll_offsets: &'a HashMap<D::NodeId, (f32, f32)>,
    x: f32,
    y: f32,
    record: &'a mut dyn FnMut(D::NodeId),
}

impl<D: LayoutDom> HitTestState<'_, D>
where
    D::NodeId: Copy + Eq + Hash,
{
    fn enter(&mut self, id: D::NodeId, placement: &PlacementState) -> Option<PlacementState> {
        let entered = placement.enter(
            self.dom,
            self.styles,
            self.fragments,
            self.scroll_offsets,
            id,
        )?;
        if self
            .styles
            .get(id)
            .is_some_and(|style| style.pointer_events == livery::values::PointerEvents::Auto)
            && entered
                .geometry
                .is_some_and(|geometry| geometry.hits_border(self.x, self.y))
        {
            (self.record)(id);
        }
        Some(entered.children)
    }
    fn visit(
        &mut self,
        id: D::NodeId,
        placement: &PlacementState,
        roots: Option<&HashSet<D::NodeId>>,
    ) {
        let Some(children) = self.enter(id, placement) else {
            return;
        };
        if let Some(roots) = roots {
            self.visit_in_flow_children(id, &children, roots);
            return;
        }

        // Paint flattens stacking roots out of non-context ancestors. Keep
        // their inherited placement, but visit them in the owning context's
        // negative / normal / nonnegative phases, not at their DOM depth.
        let mut items = Vec::new();
        self.collect_stacking(id, &children, &mut items);
        items.sort_by_key(|item| item.order.level());
        sort_preserve_3d_runs(self.dom, self.styles, self.fragments, &mut items, |item| {
            (item.order.level(), item.id)
        });
        let roots = items
            .iter()
            .filter(|item| !item.pseudo)
            .map(|item| item.id)
            .collect::<HashSet<_>>();
        for item in items.iter().filter(|item| item.order.level() < 0) {
            self.visit_entry(item, None);
        }
        self.visit_in_flow_children(id, &children, &roots);
        for item in items.iter().filter(|item| item.order.level() >= 0) {
            let excluded = (item.order == StackingOrder::Positioned).then_some(&roots);
            self.visit_entry(item, excluded);
        }
    }

    fn visit_entry(
        &mut self,
        entry: &StackingEntry<D::NodeId>,
        roots: Option<&HashSet<D::NodeId>>,
    ) {
        if entry.pseudo {
            (self.record)(entry.id);
        } else {
            self.visit(entry.id, &entry.placement, roots);
        }
    }

    fn visit_in_flow_children(
        &mut self,
        parent: D::NodeId,
        placement: &PlacementState,
        roots: &HashSet<D::NodeId>,
    ) {
        let children =
            crate::paint::in_flow_children(self.dom, self.styles, self.fragments, parent);
        // The table paint plane emits all row backgrounds before cells.
        // Visiting each row's descendants immediately lets the next row's
        // background steal a pointer hit from a cell spanning both rows.
        if self.styles.get(parent).is_some_and(|s| {
            matches!(
                s.display,
                CssDisplay::TableRowGroup
                    | CssDisplay::TableHeaderGroup
                    | CssDisplay::TableFooterGroup
            )
        }) {
            let mut rows = Vec::new();
            for child in children {
                if roots.contains(&child) {
                    continue;
                }
                if let Some(state) = self.enter(child, placement) {
                    rows.push((child, state));
                }
            }
            for (row, placement) in rows {
                self.visit_in_flow_children(row, &placement, roots);
            }
            return;
        }
        for child in children {
            if !roots.contains(&child) {
                self.visit(child, placement, Some(roots));
            }
        }
    }

    fn collect_stacking(
        &self,
        parent: D::NodeId,
        placement: &PlacementState,
        items: &mut Vec<StackingEntry<D::NodeId>>,
    ) {
        self.collect_pseudo(parent, buckram::PseudoElement::Before, placement, items);
        for child in order_modified_children(self.dom, self.styles, parent) {
            if let Some(order) = stacking_order(
                self.dom,
                self.styles,
                child,
                crate::paint::is_blockified_item(self.fragments, child),
            ) {
                items.push(StackingEntry {
                    id: child,
                    pseudo: false,
                    order,
                    placement: placement.clone(),
                });
                if order != StackingOrder::Positioned {
                    continue;
                }
            }
            if let Some(entered) = placement.enter(
                self.dom,
                self.styles,
                self.fragments,
                self.scroll_offsets,
                child,
            ) {
                self.collect_stacking(child, &entered.children, items);
            }
        }
        self.collect_pseudo(parent, buckram::PseudoElement::After, placement, items);
    }

    fn collect_pseudo(
        &self,
        owner: D::NodeId,
        pseudo: buckram::PseudoElement,
        placement: &PlacementState,
        items: &mut Vec<StackingEntry<D::NodeId>>,
    ) {
        let Some((style, fragment)) = self.fragments.positioned_pseudo(self.styles, owner, pseudo)
        else {
            return;
        };
        if style.pointer_events == livery::values::PointerEvents::Auto
            && placement.hits_pseudo(style, fragment, self.x, self.y)
        {
            items.push(StackingEntry {
                id: owner,
                order: crate::paint::positioned_pseudo_order(style),
                placement: placement.clone(),
                pseudo: true,
            });
        }
    }
}

#[cfg(test)]
#[test]
fn forced_breaks_do_not_intercept_hits_on_neighboring_inputs() {
    use crate::{Device, InteractionStates, StyleSet, resolve_styles};
    use genet_static_dom::StaticDocument;

    let dom = StaticDocument::parse(
        "<div><input id=a><br id=first><input id=b><br id=second><button>Done</button></div>",
    );
    let styles = resolve_styles(
        &dom,
        &StyleSet::cambium(&[]),
        &Device::screen(640.0, 480.0),
        &InteractionStates::default(),
    );
    let (_, layout) = layout_with_text_system(
        &dom,
        &styles,
        640.0,
        480.0,
        ViewportSizes::uniform(640.0, 480.0),
        &mut TextSystem::new(),
        &HashMap::new(),
    )
    .expect("inline form controls");
    let container = dom
        .dom_children(dom.document())
        .flat_map(|node| dom.dom_children(node))
        .flat_map(|node| dom.dom_children(node))
        .find(|&node| dom.element_name(node).is_some_and(|name| name.local.as_str() == "div"))
        .expect("fixture container");
    let find = |id: &str| {
        dom.dom_children(container)
            .find(|&node| {
                dom.attribute(node, &Namespace::from(""), &LocalName::from("id")) == Some(id)
            })
            .expect("fixture node")
    };
    for (input, br) in [("a", "first"), ("b", "second")] {
        let node = find(input);
        let rect = layout.get(node).unwrap();
        let x = rect.x + rect.width * 0.5;
        let y = rect.y + rect.height * 0.5;
        let newline = layout.get(find(br)).unwrap();
        assert_eq!(newline.width, 0.0);
        assert!(newline.height > 0.0 && newline.y <= y && y < newline.y + newline.height);
        assert_eq!(hit_test(&dom, &styles, &layout, x, y), Some(node));
    }
}
