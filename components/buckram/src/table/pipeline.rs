use crate::{Baselines, PerAxis};

use super::{
    TableCellOutput, TableCellPlacement, TableCellRequest, TableColumns, TableFragments, TableGrid,
    TableStyles, TableTracks, cells::place_cells, fragments::table_fragments,
    rows::size_table_rows,
};

#[derive(Clone, Debug, PartialEq)]
pub struct TableBlockLayout {
    pub used_block_size: f32,
    pub rows: TableTracks,
    pub cells: Vec<TableCellPlacement>,
    pub baselines: Baselines,
    pub fragments: TableFragments,
}

pub fn layout_table_block(
    grid: &TableGrid,
    styles: &TableStyles,
    columns: &TableColumns,
    containing: PerAxis<Option<f32>>,
    mut format: impl FnMut(TableCellRequest) -> TableCellOutput,
) -> TableBlockLayout {
    let mut request = |cell: usize, content_block_size| {
        format(TableCellRequest {
            cell,
            content_inline_size: columns.cell_content_size(&grid.cells[cell], &styles.cells[cell]),
            content_block_size,
        })
    };
    let mut outputs = (0..grid.cells.len())
        .map(|cell| request(cell, None))
        .collect::<Vec<_>>();
    let rows = size_table_rows(grid, styles, columns, &outputs, containing);
    let basis = columns.padding_basis();
    for (index, (cell, style)) in grid.cells.iter().zip(&styles.cells).enumerate() {
        if style.contents_follow_height {
            let size = rows.tracks.span(cell.row, cell.row_span).size;
            let content = (size - style.sizes.block.edges(basis)).max(0.0);
            outputs[index] = request(index, Some(content));
        }
    }
    let cells = place_cells(grid, styles, columns, &rows, &outputs);
    let baseline = |row: usize| rows.tracks.track(row).start + rows.baselines[row];
    let last = rows.tracks.len().checked_sub(1);
    TableBlockLayout {
        used_block_size: rows.used_block_size,
        baselines: Baselines {
            first: last.map(|_| baseline(0)),
            last: last.map(baseline),
        },
        fragments: table_fragments(grid, columns, &rows, &cells),
        rows: rows.tracks,
        cells,
    }
}
