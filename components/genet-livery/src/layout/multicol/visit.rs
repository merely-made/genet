// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Map parallel-flow children into an existing column visit.

use super::*;

pub(in crate::layout) fn cell_origin<Id: Copy + Eq + Hash>(
    tree: &AlgorithmTree<InlineMeasure, Vec<BoxId>>,
    boxes: &GeneratedBoxTree<Id>,
    node: AlgorithmNodeId,
    output: &FragmentOutput<'_>,
    rounded_rect: Fragment,
) -> Fragment {
    // K4d's structural table fragments retain Buckram's subpixel cell
    // positions. Taffy's final rounding is still the ordinary algorithm-tree
    // geometry, but using it as the origin for cell descendants accumulates a
    // pixel of text drift across sibling columns. Descendants of an emitted
    // cell therefore start from the authoritative structural rectangle that
    // already exists in the fragment tree.
    tree.source(node)
        .iter()
        .find(|box_id| boxes[**box_id].display.internal_table == Some(InternalTableRole::Cell))
        .and_then(|box_id| {
            output
                .fragments
                .fragment_ids_for_box(*box_id)
                .last()
                .and_then(|id| output.fragments.get(*id))
                .map(TreeFragment::physical_rect)
        })
        .unwrap_or(rounded_rect)
}

#[expect(
    clippy::too_many_arguments,
    reason = "the retained source and its parent are both needed for a static anchor"
)]
pub(in crate::layout) fn static_anchor<Id: Copy + Eq + Hash>(
    tree: &AlgorithmTree<InlineMeasure, Vec<BoxId>>,
    boxes: &GeneratedBoxTree<Id>,
    node: AlgorithmNodeId,
    box_id: BoxId,
    cursor: FragmentCursor,
    parent: Option<FragmentId>,
    computed: buckram::AlgorithmLayout,
    output: &mut FragmentOutput<'_>,
) -> LogicalRect {
    // A column container is a traversal cursor, not necessarily the
    // retained parent: an in-flow relative ancestor may intervene.
    let containing = if boxes[box_id].positioning.is_in_flow() {
        cursor.containing
    } else {
        parent
            .and_then(|id| output.fragments.get(id))
            .map_or(cursor.containing, TreeFragment::physical_rect)
    };
    let rect = boxes[box_id].flow.logical_rect(
        Fragment {
            x: computed.x + (cursor.origin.x - containing.x),
            y: computed.y + (cursor.origin.y - containing.y),
            width: computed.width,
            height: computed.height,
        },
        PhysicalSize {
            width: containing.width,
            height: containing.height,
        },
    );
    if output.fragments.static_position_for_box(box_id).is_none() {
        record_static_position(
            boxes,
            box_id,
            parent,
            rect,
            tree.grid_positioned_area(node),
            output,
        );
    }
    rect
}

#[expect(
    clippy::too_many_arguments,
    reason = "reuse the ordinary retained walk with a translated fragment cursor"
)]
pub(in crate::layout) fn visit_parallel<Id: Copy + Eq + Hash>(
    tree: &AlgorithmTree<InlineMeasure, Vec<BoxId>>,
    boxes: &GeneratedBoxTree<Id>,
    node: AlgorithmNodeId,
    cursor: FragmentCursor,
    rect: Fragment,
    column: ColumnVisit,
    source: LogicalRect,
    tables: &TableFragmentPlane,
    output: &mut FragmentOutput<'_>,
    text: &mut TextFrame<Id>,
    styles: &StylePlane<Id>,
) -> Option<Result<(), LayoutError>> {
    if tree
        .source(node)
        .iter()
        .any(|id| boxes[*id].display.internal_table == Some(InternalTableRole::Cell))
    {
        let Some(parent) = tree
            .source(node)
            .iter()
            .find_map(|id| last_fragment_in_column(output.fragments, *id, Some(column)))
        else {
            return Some(Ok(()));
        };
        let cell = output
            .fragments
            .get(parent)
            .expect("live row cell")
            .physical_rect();
        // Group clones restart their contents. Body rowspans instead
        // continue after the block extent consumed by earlier cell pieces.
        let box_id = output.fragments.get(parent).unwrap().box_id();
        let repeats = std::iter::successors(boxes[box_id].parent(), |id| boxes[*id].parent())
            .take_while(|id| boxes[*id].display.internal_table != Some(InternalTableRole::Grid))
            .any(|id| {
                matches!(
                    boxes[id].display.internal_table,
                    Some(InternalTableRole::HeaderGroup | InternalTableRole::FooterGroup)
                )
            });
        let extent = |r: Fragment| {
            column
                .flow
                .logical_size(PhysicalSize {
                    width: r.width,
                    height: r.height,
                })
                .block
        };
        let start = if repeats {
            0.0
        } else {
            output
                .fragments
                .fragments_for_box(box_id)
                .take_while(|piece| piece.id() != parent)
                .map(|piece| extent(piece.physical_rect()))
                .sum()
        };
        let mut projected = FragmentOutput {
            fragments: output.fragments,
            column: Some(ColumnVisit {
                start,
                end: start + extent(cell),
                source_size: PhysicalSize {
                    width: cell.width,
                    height: cell.height,
                },
                source_origin: Point {
                    x: cell.x,
                    y: cell.y,
                },
                target: cell,
                ..column
            }),
        };
        let cursor = FragmentCursor {
            parent: Some(parent),
            origin: Point {
                x: cell.x,
                y: cell.y,
            },
            containing: cell,
        };
        for &child in tree.children(node) {
            if let Err(err) = collect_inline_fragments(
                tree,
                boxes,
                child,
                cursor,
                tables,
                &mut projected,
                text,
                styles,
            ) {
                return Some(Err(err));
            }
        }
        return Some(Ok(()));
    }
    if tree
        .source(node)
        .iter()
        .any(|id| !boxes[*id].positioning.is_in_flow())
    {
        // Static positions, unlike normal flow children, do not consume
        // space. Only the track containing that anchor owns the subtree.
        if !column.contains_start(source.block_start) {
            return Some(Ok(()));
        }
        let projected = column.project(source, false);
        let containing = cursor
            .parent
            .and_then(|id| output.fragments.get(id))
            .map_or(column.target, TreeFragment::physical_rect);
        let cursor = FragmentCursor {
            origin: Point {
                x: cursor.origin.x + projected.x - rect.x,
                y: cursor.origin.y + projected.y - rect.y,
            },
            containing,
            ..cursor
        };
        let mut ordinary = FragmentOutput {
            fragments: output.fragments,
            column: None,
        };
        return Some(collect_inline_fragments(
            tree,
            boxes,
            node,
            cursor,
            tables,
            &mut ordinary,
            text,
            styles,
        ));
    }
    if column.overlaps(source) {
        return None;
    }
    // A definite-height ancestor can run out of its own border box before
    // its descendants finish. Keep advancing their source coordinates
    // without synthesizing a duplicate border-box fragment.
    if source.block_start + source.block_size <= column.start && tree.block_columns(node).is_none()
    {
        let cursor = FragmentCursor {
            origin: Point {
                x: rect.x,
                y: rect.y,
            },
            containing: rect,
            ..cursor
        };
        for &child in tree.children(node) {
            if let Err(err) =
                collect_inline_fragments(tree, boxes, child, cursor, tables, output, text, styles)
            {
                return Some(Err(err));
            }
        }
    }
    Some(Ok(()))
}
