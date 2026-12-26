use std::{collections::HashMap, hash::Hash};

use layout_dom_api::{LayoutDom, NodeKind, flat_parent};
use livery::values::Position;

use crate::{
    LiveryLayout, StylePlane, element_geometry, inline_boxes, layout::fragment_edges, paint,
};

/// Where a point of the page lies seen from an element, as mouse events tell it to scripts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointPlaces {
    /// From the inner edge of the element's border, in the element's own untransformed pixels. For
    /// an element in a drawing it is the border of the outermost `svg`.
    pub in_padding_box: [f32; 2],
    /// From the corner of the element's content, in the same pixels.
    pub in_content_box: [f32; 2],
    /// From the corner of the nearest box that is positioned, transformed or translucent, or from
    /// the corner of the page.
    pub in_layer: [f32; 2],
}

/// Places `point`, in pixels of the page, within the box of `node`. An element without a box has
/// no answer.
pub fn point_places<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    node: D::NodeId,
    [x, y]: [f32; 2],
) -> Option<PointPlaces>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let node = drawing_root(dom, node);
    let geometry = element_geometry(dom, styles, fragments, scroll_offsets, node)?;
    let edges = fragment_edges(styles.get(node)?, fragments.get(node)?);
    let (border, padding) = (edges.border, edges.padding);
    let (left, top, ..) = geometry.border_rect();
    let (local_x, local_y) = geometry.map_to_border_local(x, y)?;
    let start = inline_boxes(dom, styles, fragments, node)
        .map_or([left, top], |boxes| [boxes[0][0], boxes[0][1]]);
    let mut around = Some(node);
    while let Some(candidate) = around
        && !is_layer(dom, styles, fragments, candidate)
    {
        around = flat_parent(dom, candidate);
    }
    let corner = match around {
        Some(layer) => {
            element_geometry(dom, styles, fragments, scroll_offsets, layer)?.border_corner()?
        },
        None => [0.0, 0.0],
    };
    let in_padding_box = [
        local_x + left - start[0] - border[3],
        local_y + top - start[1] - border[0],
    ];
    Some(PointPlaces {
        in_padding_box,
        in_content_box: [
            in_padding_box[0] - padding[3],
            in_padding_box[1] - padding[0],
        ],
        in_layer: [x - corner[0], y - corner[1]],
    })
}

fn drawing_root<D: LayoutDom>(dom: &D, node: D::NodeId) -> D::NodeId
where
    D::NodeId: Copy,
{
    let is_drawn = |node| {
        dom.element_name(node)
            .is_some_and(|name| name.ns.as_str() == "http://www.w3.org/2000/svg")
    };
    let mut node = node;
    while is_drawn(node)
        && let Some(parent) = flat_parent(dom, node)
        && is_drawn(parent)
    {
        node = parent;
    }
    node
}

fn is_layer<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    node: D::NodeId,
) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if dom.kind(node) != NodeKind::Element {
        return false;
    }
    let is_set_apart = styles.get(node).is_some_and(|style| {
        style.position != Position::Static
            || style.opacity.value() < 1.0
            || !style.filter.is_none()
    });
    is_set_apart
        || paint::transform_context_for_node(dom, styles, fragments, node)
            .is_some_and(|context| context.establishes_stacking_context())
}
