use crate::{Baselines, LogicalRect};

use super::{TableCellAlignment, TableColumns, TableGrid, TableStyles, rows::TableRows};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableCellRequest {
    pub cell: usize,
    pub content_inline_size: f32,
    pub content_block_size: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TableCellOutput {
    pub content_block_size: f32,
    pub baselines: Baselines,
}

impl TableCellOutput {
    pub(super) fn baseline(&self) -> Option<f32> {
        self.baselines
            .first
            .or((self.content_block_size > 0.0).then_some(self.content_block_size))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableCellPlacement {
    pub rect: LogicalRect,
    pub content_offset: f32,
}

pub(super) fn place_cells(
    grid: &TableGrid,
    styles: &TableStyles,
    columns: &TableColumns,
    rows: &TableRows,
    outputs: &[TableCellOutput],
) -> Vec<TableCellPlacement> {
    let basis = columns.padding_basis();
    grid.cells
        .iter()
        .zip(&styles.cells)
        .zip(outputs)
        .map(|((cell, style), output)| {
            let across = columns.tracks.span(cell.column, cell.column_span);
            let down = rows.tracks.span(cell.row, cell.row_span);
            let edge = style.sizes.block.edge(basis);
            let free = down.size - edge.start - edge.end - output.content_block_size;
            let content_offset = match style.alignment {
                TableCellAlignment::Top => 0.0,
                TableCellAlignment::Middle => free / 2.0,
                TableCellAlignment::Bottom => free,
                TableCellAlignment::Baseline => output.baseline().map_or(0.0, |baseline| {
                    (rows.baselines[cell.row] - edge.start - baseline).min(free)
                }),
            };
            TableCellPlacement {
                rect: LogicalRect {
                    inline_start: across.start,
                    block_start: down.start,
                    inline_size: across.size,
                    block_size: down.size,
                },
                content_offset: if style.is_unsafe {
                    content_offset
                } else {
                    content_offset.max(0.0)
                },
            }
        })
        .collect()
}
