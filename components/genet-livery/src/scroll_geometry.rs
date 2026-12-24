use std::{collections::HashMap, hash::Hash};

use layout_dom_api::LayoutDom;
use livery::values::{Display, Overflow};

use crate::{LiveryLayout, StylePlane, layout::fragment_edges};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollMetrics {
    pub border: [f32; 4],
    pub client: (f32, f32),
    pub scroll: (f32, f32),
}

impl ScrollMetrics {
    pub fn max_offset(&self) -> (f32, f32) {
        (
            (self.scroll.0 - self.client.0).max(0.0),
            (self.scroll.1 - self.client.1).max(0.0),
        )
    }
}

pub fn is_scroll_container(style: &livery::ComputedValues) -> bool {
    let scrolls = |overflow| !matches!(overflow, Overflow::Visible | Overflow::Clip);
    scrolls(style.overflow_x) || scrolls(style.overflow_y)
}

fn clips_content(style: &livery::ComputedValues) -> bool {
    style.overflow_x != Overflow::Visible || style.overflow_y != Overflow::Visible
}

pub fn ancestor_scroll<D>(
    dom: &D,
    offsets: &HashMap<D::NodeId, (f32, f32)>,
    id: D::NodeId,
) -> (f32, f32)
where
    D: LayoutDom,
{
    let mut sum = (0.0, 0.0);
    let mut parent = dom.parent(id);
    while let Some(ancestor) = parent {
        if let Some(offset) = offsets.get(&ancestor) {
            sum.0 += offset.0;
            sum.1 += offset.1;
        }
        parent = dom.parent(ancestor);
    }
    sum
}

/// How far everything around a node has to scroll to show it.
#[derive(Clone, Debug, PartialEq)]
pub struct Reveal<Id> {
    /// The new offset of each scroll container that has to move, from the inside out.
    pub nested: Vec<(Id, (f32, f32))>,
    /// How far the page moves then. It may not have that much left to scroll.
    pub page: (f32, f32),
}

/// Shows `node` in every scroll container around it and in the page, `viewport` large and scrolled
/// by `scroll`, with as little movement as that takes.
pub fn reveal<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    offsets: &HashMap<D::NodeId, (f32, f32)>,
    node: D::NodeId,
    scroll: (f32, f32),
    viewport: (f32, f32),
) -> Option<Reveal<D::NodeId>>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let target = fragments.get(node)?;
    let (mut x, mut y) = (target.x, target.y);
    let mut nested = Vec::new();
    let mut parent = dom.parent(node);
    while let Some(id) = parent {
        parent = dom.parent(id);
        // The root's own overflow is the page's.
        let scrolls =
            parent != Some(dom.document()) && styles.get(id).is_some_and(is_scroll_container);
        let (true, Some(area), Some(metrics)) = (
            scrolls,
            fragments.get(id),
            scroll_metrics(dom, styles, fragments, id),
        ) else {
            continue;
        };
        let now = offsets.get(&id).copied().unwrap_or_default();
        let (left, top) = (area.x + metrics.border[3], area.y + metrics.border[0]);
        let max = metrics.max_offset();
        let by_x = nearest(x - now.0 - left, target.width, metrics.client.0);
        let by_y = nearest(y - now.1 - top, target.height, metrics.client.1);
        let next = (
            (now.0 + by_x).clamp(0.0, max.0),
            (now.1 + by_y).clamp(0.0, max.1),
        );
        if next != now {
            nested.push((id, next));
        }
        x -= next.0;
        y -= next.1;
    }
    let page = (
        nearest(x - scroll.0, target.width, viewport.0),
        nearest(y - scroll.1, target.height, viewport.1),
    );
    Some(Reveal { nested, page })
}

/// How far to scroll so that a box from `start`, `extent` long, shows in an area `room` long, as
/// CSSOM View's `nearest` has it: what covers the whole area stays, and what is longer than the
/// area shows as much of itself as fits.
fn nearest(start: f32, extent: f32, room: f32) -> f32 {
    let end = start + extent - room;
    match (start < 0.0, end > 0.0) {
        (true, false) => start.max(end),
        (false, true) => end.min(start),
        _ => 0.0,
    }
}

pub fn inline_boxes<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    node: D::NodeId,
) -> Option<Vec<[f32; 4]>>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let style = styles.get(node)?;
    if style.display != Display::Inline || crate::box_tree::is_replaced_element(dom, node) {
        return None;
    }
    let boxes: Vec<[f32; 4]> = fragments
        .inline_box_fragments(node)?
        .iter()
        .map(|part| [part.x, part.y, part.width, part.height])
        .collect();
    (!boxes.is_empty()).then_some(boxes)
}

pub fn scroll_metrics<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    node: D::NodeId,
) -> Option<ScrollMetrics>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let style = styles.get(node)?;
    let fragment = fragments.get(node)?;
    if style.display == Display::None {
        return None;
    }
    if style.display == Display::Inline && !crate::box_tree::is_replaced_element(dom, node) {
        return Some(ScrollMetrics::default());
    }
    let mut edges = fragment_edges(style, fragment);
    if style.display == Display::Table {
        edges.border = [0.0; 4];
    }
    let client = (
        (fragment.width - edges.border[1] - edges.border[3]).max(0.0),
        (fragment.height - edges.border[0] - edges.border[2]).max(0.0),
    );
    let origin = (fragment.x + edges.border[3], fragment.y + edges.border[0]);
    let mut extent = (0.0_f32, 0.0_f32);
    let mut grow = |x: f32, y: f32, width: f32, height: f32| {
        extent.0 = extent.0.max(x + width - origin.0);
        extent.1 = extent.1.max(y + height - origin.1);
    };
    if let Some(lines) = fragments.inline_scroll_bounds(node) {
        grow(lines.x, lines.y, lines.width, lines.height);
    }
    let mut stack: Vec<D::NodeId> = dom.dom_children(node).collect();
    while let Some(id) = stack.pop() {
        let child_style = styles.get(id);
        if child_style.is_some_and(|style| style.display == Display::None) {
            continue;
        }
        for part in fragments.fragments_for_node(id) {
            grow(part.x, part.y, part.width, part.height);
        }
        if child_style.is_some_and(clips_content) {
            continue;
        }
        if let Some(lines) = fragments.inline_scroll_bounds(id) {
            grow(lines.x, lines.y, lines.width, lines.height);
        }
        stack.extend(dom.dom_children(id));
    }
    if extent.0 > 0.0 {
        extent.0 += edges.padding[1];
    }
    if extent.1 > 0.0 {
        extent.1 += edges.padding[2];
    }
    Some(ScrollMetrics {
        border: edges.border,
        client,
        scroll: (extent.0.max(client.0), extent.1.max(client.1)),
    })
}
