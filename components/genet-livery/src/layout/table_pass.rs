use buckram::{LogicalSides, PerAxis, layout_table_block, size_table_columns};

use super::*;
use crate::table_borders::collapsed_table_borders;

pub(in crate::layout) fn table_flow<Id>(_: &PendingTable<Id>) -> FlowAxes {
    FlowAxes::HORIZONTAL_LTR
}

pub(in crate::layout) fn laid_out_flow<Id>(
    boxes: &buckram::CssBoxTree<Id>,
    box_id: BoxId,
) -> FlowAxes {
    let css_box = &boxes[box_id];
    match css_box.display.internal_table {
        None | Some(InternalTableRole::Cell | InternalTableRole::Caption) => css_box.flow,
        Some(_) if css_box.flow.is_horizontal() => css_box.flow,
        Some(_) => FlowAxes::HORIZONTAL_LTR,
    }
}

pub(in crate::layout) fn laid_out_containing_flow<Id: Copy + Eq + Hash>(
    boxes: &buckram::CssBoxTree<Id>,
    box_id: BoxId,
) -> FlowAxes {
    let parent = boxes[box_id].parent();
    parent.map_or(boxes.initial_flow(), |parent| laid_out_flow(boxes, parent))
}

pub(in crate::layout) fn tables_around<Context, Source>(
    tree: &AlgorithmTree<Context, Source>,
    nodes: &[AlgorithmNodeId],
) -> HashSet<AlgorithmNodeId> {
    let ancestors = |node: &AlgorithmNodeId| {
        std::iter::successors(tree.parent(*node), |parent| tree.parent(*parent))
    };
    nodes
        .iter()
        .flat_map(ancestors)
        .filter(|node| tree.kind(*node) == AlgorithmKind::Table)
        .collect()
}

pub(in crate::layout) fn prepare_table<Id, Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    pending: &mut PendingTable<Id>,
    ledger: &mut TableShadowLedger,
) where
    Id: Copy + Eq + Hash,
{
    resolve_table_borders(tree, boxes, styles, pending, ledger);
    pending.styles = table_styles(tree, boxes, styles, pending, table_flow(pending));
    resolve_cell_paddings(tree, pending, 0.0);
}

fn resolve_table_borders<Id, Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    pending: &mut PendingTable<Id>,
    ledger: &mut TableShadowLedger,
) where
    Id: Copy + Eq + Hash,
{
    pending.collapsed_borders = None;
    pending.collapsed_border_metrics = None;
    if pending.table_style.border_collapse != BorderCollapse::Collapse {
        return;
    }
    let borders = collapsed_table_borders(
        boxes,
        styles,
        &pending.grid,
        pending.table,
        &pending.table_style,
        pending.font_size,
    );
    match borders {
        Ok(borders) => {
            halve_cell_borders(tree, pending, &borders.metrics);
            pending.collapsed_border_metrics = Some(borders.metrics);
            pending.collapsed_borders = Some(borders.winners);
            ledger.collapsed_metrics += 1;
        },
        Err(error) => ledger.skip(pending.table, error),
    }
}

fn halve_cell_borders<Id, Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    pending: &PendingTable<Id>,
    metrics: &buckram::CollapsedBorderMetrics,
) {
    let flow = table_flow(pending);
    for (shared, node) in metrics.cell_offsets.iter().zip(&pending.cell_nodes) {
        let Some(node) = node else {
            continue;
        };
        let sides = &shared.sides;
        tree.set_border(
            *node,
            flow.physical_sides(LogicalSides {
                inline_start: sides.inline_start.projected_half_width,
                inline_end: sides.inline_end.projected_half_width,
                block_start: sides.block_start.projected_half_width,
                block_end: sides.block_end.projected_half_width,
            }),
        );
    }
}

fn resolve_cell_paddings<Id, Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    pending: &PendingTable<Id>,
    basis: f32,
) {
    let flow = table_flow(pending);
    for (node, style) in pending.cell_nodes.iter().zip(&pending.styles.cells) {
        let (inline, block) = (style.sizes.inline.padding, style.sizes.block.padding);
        let padding = [inline.start, inline.end, block.start, block.end];
        if let Some(node) = node
            && padding.iter().any(|side| side.has_percentage())
        {
            let [inline_start, inline_end, block_start, block_end] =
                padding.map(|side| side.resolve(basis).max(0.0));
            tree.set_padding(
                *node,
                flow.physical_sides(LogicalSides {
                    inline_start,
                    inline_end,
                    block_start,
                    block_end,
                }),
            );
        }
    }
}

pub(in crate::layout) fn size_columns<Id, Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    pending: &mut PendingTable<Id>,
    contents: &[IntrinsicSizes],
    caption_min: f32,
    ledger: &mut TableShadowLedger,
) {
    let columns = size_table_columns(
        &pending.grid,
        &pending.styles,
        contents,
        pending.containing_width,
        caption_min,
    );
    ledger.assigned += 1;
    if let Some(wrapper) = pending.wrapper {
        tree.set_table_wrapper_inline_size(wrapper, columns.used_inline_size);
        tree.set_table_wrapper_intrinsic_sizes(wrapper, columns.contribution);
    }
    pending.columns = Some(columns);
}

pub(in crate::layout) fn lay_out_rows<Id, Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    pending: &mut PendingTable<Id>,
    ledger: &mut TableShadowLedger,
    mut format: impl FnMut(
        &mut AlgorithmTree<Context, Source>,
        AlgorithmNodeId,
        TableCellRequest,
        LinePair<f32>,
    ) -> TableCellOutput,
) where
    Id: Copy + Eq + Hash,
{
    let Some(columns) = &pending.columns else {
        return;
    };
    let basis = columns.padding_basis();
    resolve_cell_paddings(tree, pending, basis);
    let mut block = layout_table_block(
        &pending.grid,
        &pending.styles,
        columns,
        PerAxis::new(pending.containing_width, pending.containing_height),
        |request| {
            let Some(node) = pending.cell_nodes[request.cell] else {
                return TableCellOutput::default();
            };
            ledger.block.relaid_out += usize::from(request.content_block_size.is_some());
            let edge = pending.styles.cells[request.cell].sizes.block.edge(basis);
            format(tree, node, request, edge)
        },
    );
    ledger.block.laid_out += 1;
    apply_relative_table_part_offsets(
        &mut block,
        &pending.grid,
        pending.table,
        boxes,
        styles,
        pending.font_size,
        columns.used_inline_size,
    );
    commit_table_block(
        tree,
        pending.table_node,
        &block,
        columns,
        &pending.cell_nodes,
    );
    pending.block = Some(block);
}
