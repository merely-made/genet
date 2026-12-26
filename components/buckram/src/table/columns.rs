use crate::IntrinsicSizes;

use super::{TableCell, TableCellStyle, TableGrid, TableStyles, TableTrackSpan, TableTracks};

mod measure;
mod share;
#[cfg(test)]
mod tests;
mod width;

use measure::measure_columns;
use share::{share_among_columns, share_among_fixed_columns};
use width::TableWidth;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Column {
    min: f32,
    max: f32,
    percentage: f32,
    percentage_edges: f32,
    constrained: bool,
    dropped: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableColumns {
    pub contribution: IntrinsicSizes,
    pub used_inline_size: f32,
    pub tracks: TableTracks,
    pub(super) uncollapsed: TableTracks,
    pub(super) rows: TableTrackSpan,
    pub(super) keeps_any: bool,
}

impl TableColumns {
    pub fn padding_basis(&self) -> f32 {
        self.uncollapsed.whole().size
    }

    pub fn cell_content_size(&self, cell: &TableCell, style: &TableCellStyle) -> f32 {
        let size = self.uncollapsed.span(cell.column, cell.column_span).size;
        (size - style.sizes.inline.edges(self.padding_basis())).max(0.0)
    }
}

pub fn size_table_columns(
    grid: &TableGrid,
    styles: &TableStyles,
    contents: &[IntrinsicSizes],
    containing: Option<f32>,
    caption_min: f32,
) -> TableColumns {
    let fixed = styles.sizes_by_first_row();
    let columns = measure_columns(grid, styles, contents, fixed);
    let kept = columns.iter().filter(|column| !column.dropped).count();
    let spacing = if kept > 0 { styles.spacing.inline } else { 0.0 };
    let edge = styles.table.inline.edge(containing.unwrap_or(0.0));
    let edges = edge.start + edge.end;
    let around_columns = edges + spacing * (kept + 1) as f32;
    let width = TableWidth::of(styles, &columns, fixed, edges, around_columns, caption_min);
    let used = width.used(containing);

    let target = (used - around_columns).max(0.0);
    let mut sizes = Vec::with_capacity(columns.len());
    if fixed {
        share_among_fixed_columns(&columns, target, &mut sizes);
    } else {
        share_among_columns(&columns, target, true, &mut sizes);
    }
    let mut tracks = TableTracks::new(edge.start, spacing);
    let mut uncollapsed = tracks.clone();
    for ((column, size), collapsed) in columns.iter().zip(sizes).zip(&styles.collapsed.columns) {
        for (tracks, hidden) in [
            (&mut tracks, column.dropped || *collapsed),
            (&mut uncollapsed, column.dropped),
        ] {
            if hidden {
                tracks.push_hidden();
            } else {
                tracks.push(size);
            }
        }
    }
    TableColumns {
        contribution: width.contribution(),
        used_inline_size: if styles.collapsed.columns.contains(&true) {
            tracks.outer_end() + edge.end
        } else {
            used
        },
        rows: if kept > 0 {
            tracks.whole()
        } else {
            TableTrackSpan {
                start: edge.start,
                size: (used - edges).max(0.0),
            }
        },
        tracks,
        uncollapsed,
        keeps_any: kept > 0,
    }
}
