use std::{collections::HashMap, hash::Hash};

use layout_dom_api::{LayoutDom, ScrollPlace};
use livery::values::{Direction, Display, Overflow, WritingMode};

use self::extent::{ScrollAxes, ScrollableContent, Scroller};
use crate::{LiveryLayout, StylePlane, layout::fragment_edges};

mod carriers;
mod extent;
mod projection;

pub use carriers::{Carrier, ancestor_scroll, carrier, carriers};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollMetrics {
    pub border: [f32; 4],
    pub client: (f32, f32),
    pub scroll: (f32, f32),
    pub axes: (bool, bool),
}

impl ScrollMetrics {
    pub fn max_offset(&self) -> (f32, f32) {
        let along = |scrolls: bool, content: f32, client: f32| {
            if scrolls {
                (content - client).max(0.0)
            } else {
                0.0
            }
        };
        (
            along(self.axes.0, self.scroll.0, self.client.0),
            along(self.axes.1, self.scroll.1, self.client.1),
        )
    }
}

pub fn is_scroll_container(style: &livery::ComputedValues) -> bool {
    style.overflow_x.scrolls() || style.overflow_y.scrolls()
}

pub fn clamp_element_scroll_offset<Id: Copy + Eq + Hash>(
    style: &livery::ComputedValues,
    layout: &LiveryLayout<Id>,
    node: Id,
    offset: (f32, f32),
    range: (f32, f32),
) -> (f32, f32) {
    let boxes = layout.boxes();
    let flow = boxes
        .principal_box(node)
        .map_or(buckram::FlowAxes::HORIZONTAL_LTR, |id| boxes[id].flow);
    ScrollAxes::of(style, flow).clamp(offset, range)
}

/// The first box with room for a user scroll. The caller handles the viewport.
pub fn scroll_step<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    offsets: &HashMap<D::NodeId, (f32, f32)>,
    hit: D::NodeId,
    delta: (f32, f32),
    holds_page: impl Fn(D::NodeId) -> bool,
) -> Option<(D::NodeId, (f32, f32))>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let allows = |overflow| matches!(overflow, Overflow::Auto | Overflow::Scroll);
    std::iter::once(hit)
        .chain(carriers(fragments, hit))
        .find_map(|node| {
            let style = styles.get(node)?;
            let x = allows(style.overflow_x);
            let y = allows(style.overflow_y);
            if (!x && !y) || holds_page(node) {
                return None;
            }
            let max = scroll_metrics(dom, styles, fragments, node)?.max_offset();
            let old = offsets.get(&node).copied().unwrap_or_default();
            let wanted = (
                old.0 + if x { delta.0 } else { 0.0 },
                old.1 + if y { delta.1 } else { 0.0 },
            );
            let next = clamp_element_scroll_offset(style, fragments, node, wanted, max);
            (next != old).then_some((node, next))
        })
}

pub fn page_extent<Id: Copy + Eq + Hash>(
    styles: &StylePlane<Id>,
    fragments: &LiveryLayout<Id>,
) -> (f32, f32) {
    let page = ScrollableContent {
        styles,
        fragments,
        scroller: None,
    };
    let axes = ScrollAxes::new(fragments.boxes().initial_flow());
    let origin = axes.origin((0.0, 0.0), fragments.viewport);
    axes.distance(origin, page.end(origin, axes))
}

/// How far everything around a node has to scroll to show it.
#[derive(Clone, Debug, PartialEq)]
pub struct Reveal<Id> {
    /// The new offset of each scroll container that has to move, from the inside out.
    pub nested: Vec<(Id, (f32, f32))>,
    /// How far the page moves then. It may not have that much left to scroll.
    pub page: (f32, f32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PageView {
    pub scroll: (f32, f32),
    pub viewport: (f32, f32),
    pub block: ScrollPlace,
    pub inline: ScrollPlace,
}

impl PageView {
    fn places(&self, style: Option<&livery::ComputedValues>) -> (ScrollPlace, ScrollPlace) {
        let Some(style) = style else {
            return (self.inline, self.block);
        };
        let inline = match style.direction {
            Direction::Ltr => self.inline,
            Direction::Rtl => self.inline.flipped(),
        };
        match style.writing_mode {
            WritingMode::HorizontalTb => (inline, self.block),
            WritingMode::VerticalRl | WritingMode::SidewaysRl => (self.block.flipped(), inline),
            WritingMode::VerticalLr => (self.block, inline),
            WritingMode::SidewaysLr => (self.block, inline.flipped()),
        }
    }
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
    let view = PageView {
        scroll,
        viewport,
        ..PageView::default()
    };
    bring_into_view(dom, styles, fragments, offsets, node, view)
}

pub fn bring_into_view<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    offsets: &HashMap<D::NodeId, (f32, f32)>,
    node: D::NodeId,
    view: PageView,
) -> Option<Reveal<D::NodeId>>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let (across, down) = view.places(styles.get(node));
    let target = fragments.get(node)?;
    let (mut x, mut y) = (target.x, target.y);
    let mut nested = Vec::new();
    let mut current = carrier(fragments, node);
    while let Carrier::Node(id) = current {
        current = carrier(fragments, id);
        // The root's own overflow is the page's.
        let Some(style) = styles.get(id) else {
            continue;
        };
        let (true, Some(area), Some(metrics)) = (
            dom.parent(id) != Some(dom.document()) && is_scroll_container(style),
            fragments.get(id),
            scroll_metrics(dom, styles, fragments, id),
        ) else {
            continue;
        };
        let now = offsets.get(&id).copied().unwrap_or_default();
        let (left, top) = (area.x + metrics.border[3], area.y + metrics.border[0]);
        let max = metrics.max_offset();
        let by_x = across.shift(x - now.0 - left, target.width, metrics.client.0);
        let by_y = down.shift(y - now.1 - top, target.height, metrics.client.1);
        let next =
            clamp_element_scroll_offset(style, fragments, id, (now.0 + by_x, now.1 + by_y), max);
        if next != now {
            nested.push((id, next));
        }
        x -= next.0;
        y -= next.1;
    }
    let page = if current == Carrier::Window {
        (0.0, 0.0)
    } else {
        (
            across.shift(x - view.scroll.0, target.width, view.viewport.0),
            down.shift(y - view.scroll.1, target.height, view.viewport.1),
        )
    };
    Some(Reveal { nested, page })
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
    if !style.display.is_inline_flow() || crate::box_tree::is_replaced_element(dom, node) {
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
    if style.display.is_inline_flow() && !crate::box_tree::is_replaced_element(dom, node) {
        return Some(ScrollMetrics::default());
    }
    let mut edges = fragment_edges(style, fragment);
    if style.display.is_table() {
        edges.border = [0.0; 4];
    }
    let client = (
        (fragment.width - edges.border[1] - edges.border[3]).max(0.0),
        (fragment.height - edges.border[0] - edges.border[2]).max(0.0),
    );
    let start = (fragment.x + edges.border[3], fragment.y + edges.border[0]);
    let box_id = fragments.boxes().principal_box(node)?;
    let directions = ScrollAxes::of(style, fragments.boxes()[box_id].flow);
    let origin = directions.origin(start, client);
    let axes = (style.overflow_x.scrolls(), style.overflow_y.scrolls());
    let content = ScrollableContent {
        styles,
        fragments,
        scroller: Some(Scroller {
            box_id,
            end_padding: directions.ends(edges.padding),
            scrolls: axes,
        }),
    };
    let distance = directions.distance(origin, content.end(origin, directions));
    let mut scroll = (distance.0.max(client.0), distance.1.max(client.1));
    let name = dom.element_name(node);
    if name.is_some_and(|name| name.local.as_str().eq_ignore_ascii_case("input")) {
        scroll.1 = client.1;
    }
    Some(ScrollMetrics {
        border: edges.border,
        client,
        scroll,
        axes,
    })
}
