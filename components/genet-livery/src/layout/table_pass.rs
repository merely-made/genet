use std::sync::Arc;

use buckram::{CollapsedBorderMetrics, LogicalSides, ResolvedTableBorderGrid, TableStyles};
use livery::values::ComputedColor;

use super::*;
use crate::table_borders::collapsed_table_borders;

pub(in crate::layout) struct PendingTable {
    pub table: BoxId,
    pub flow: FlowAxes,
    pub table_style: ComputedValues,
    pub table_node: AlgorithmNodeId,
    pub wrapper: Option<AlgorithmNodeId>,
    pub captions: Vec<AlgorithmNodeId>,
    pub grid: Arc<TableGrid>,
    pub collapsed_borders: Option<ResolvedTableBorderGrid<ComputedColor>>,
    pub collapsed_border_metrics: Option<CollapsedBorderMetrics>,
    pub cell_nodes: Vec<Option<AlgorithmNodeId>>,
    pub font_size: f32,
    pub styles: Arc<TableStyles>,
}

pub(in crate::layout) fn prepare_table<Id, Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    pending: &mut PendingTable,
) where
    Id: Copy + Eq + Hash,
{
    resolve_table_borders(tree, boxes, styles, pending);
    pending.styles = Arc::new(table_styles(tree, boxes, styles, pending, pending.flow));
    resolve_cell_paddings(tree, pending, 0.0);
    if let Some(wrapper) = pending.wrapper {
        let grid = &pending.grid;
        let parts = grid
            .rows
            .iter()
            .chain(&grid.columns)
            .filter_map(|track| track.source)
            .chain(
                grid.row_groups
                    .iter()
                    .chain(&grid.column_groups)
                    .map(|group| group.source),
            )
            .chain(grid.cells.iter().map(|cell| cell.source));
        let relative_offsets = parts
            .filter_map(|part| {
                Some((
                    part,
                    table_part_relative_style(
                        part,
                        pending.table,
                        boxes,
                        styles,
                        pending.font_size,
                    )?,
                ))
            })
            .collect();
        tree.set_table_layout(
            wrapper,
            pending.table_node,
            buckram::TableLayoutInput {
                grid: Arc::clone(grid),
                styles: Arc::clone(&pending.styles),
                cells: pending.cell_nodes.clone(),
                captions: pending.captions.clone(),
                relative_offsets,
            },
        );
    }
}
fn resolve_table_borders<Id, Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    pending: &mut PendingTable,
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
    if let Ok(borders) = borders {
        halve_cell_borders(tree, pending, &borders.metrics);
        pending.collapsed_border_metrics = Some(borders.metrics);
        pending.collapsed_borders = Some(borders.winners);
    }
}

fn halve_cell_borders<Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    pending: &PendingTable,
    metrics: &buckram::CollapsedBorderMetrics,
) {
    let flow = pending.flow;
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

fn resolve_cell_paddings<Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    pending: &PendingTable,
    basis: f32,
) {
    let flow = pending.flow;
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
