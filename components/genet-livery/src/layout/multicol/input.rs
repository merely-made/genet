// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Map the rendered content of a CSS column container into Buckram.

use super::*;

pub(in crate::layout) fn install<D: LayoutDom>(
    tree: &mut AlgorithmTree<InlineMeasure, Vec<BoxId>>,
    dom: &D,
    boxes: &GeneratedBoxTree<D::NodeId>,
    styles: &StylePlane<D::NodeId>,
    node: AlgorithmNodeId,
    owner: D::NodeId,
    columns: buckram::BlockColumnInput,
) where
    D::NodeId: Copy + Eq + Hash,
{
    // The rendered legend precedes the anonymous multicol content of a
    // fieldset. Keep the leading full-width section out of balancing.
    let named = |id, name: &str| {
        dom.element_name(id).is_some_and(|n| {
            n.ns.as_str() == "http://www.w3.org/1999/xhtml"
                && n.local.as_str().eq_ignore_ascii_case(name)
        })
    };
    if columns.direct_inline.is_none()
        && named(owner, "fieldset")
        && let Some(legend) = dom
            .flat_children(owner)
            .find(|id| dom.kind(*id) == NodeKind::Element)
        && named(legend, "legend")
        && styles.get(legend).is_some_and(|s| {
            s.display != CssDisplay::None
                && s.float == CssFloat::None
                && !matches!(s.position, CssPosition::Absolute | CssPosition::Fixed)
        })
        && let Some(&first) = tree.children(node).first()
    {
        tree.set_column_span_all(first);
    }
    tree.set_column_line_reader(super::measured_column_lines);
    tree.set_block_columns(node, columns);
    if columns.direct_inline.is_none() {
        tree.promote_column_spanners(node, |source| {
            let [id] = source.as_slice() else {
                return (true, false);
            };
            let clone_edges = boxes
                .origin_node(*id)
                .and_then(|node| styles.get(node))
                .is_some_and(|style| {
                    style.box_decoration_break == livery::values::BoxDecorationBreak::Clone
                });
            (boxes[*id].containing_block_establishment.fixed, clone_edges)
        });
    }
}
