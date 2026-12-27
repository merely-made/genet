use css_flow::LogicalAxis;

use crate::PerAxis;

use super::{
    TableCellAlignment, TableCellOutput, TableColumns, TableGrid, TableStyles, TableTrackGroupKind,
    TableTrackSpan, TableTracks,
    styles::{cap_percentages, percentage},
};

mod share;
#[cfg(test)]
mod tests;

use share::{grow_groups, grow_rows};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Row {
    size: f32,
    percentage: f32,
    constrained: bool,
    starts_span: bool,
    above_baseline: Option<f32>,
    below_baseline: Option<f32>,
    end_edge: Option<f32>,
}

impl Row {
    fn baseline(&self) -> f32 {
        self.above_baseline.unwrap_or_else(|| {
            self.end_edge
                .map_or(0.0, |edge| (self.size - edge).max(0.0))
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SpanningCell {
    span: usize,
    start: usize,
    size: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Group {
    size: f32,
    percentage: f32,
    constrained: bool,
    is_body: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct TableRows {
    pub(super) tracks: TableTracks,
    pub(super) groups: Vec<TableTrackSpan>,
    pub(super) baselines: Vec<f32>,
    pub(super) used_block_size: f32,
}

pub(super) fn size_table_rows(
    grid: &TableGrid,
    styles: &TableStyles,
    columns: &TableColumns,
    outputs: &[TableCellOutput],
    containing: PerAxis<Option<f32>>,
) -> TableRows {
    let spacing = styles.spacing.block;
    let (mut rows, spanning) = measure_rows(grid, styles, outputs, columns.padding_basis());
    let mut groups = measure_groups(grid, styles, &mut rows, &spanning, spacing);

    let table = &styles.table.block;
    let edge = table.edge(containing.inline.unwrap_or(0.0));
    let edges = edge.start + edge.end;
    let limit = |value| styles.border_box(LogicalAxis::Block, value, containing, edges);
    let wanted = limit(table.preferred)
        .map_or(0.0, |size| {
            size.min(limit(table.maximum).unwrap_or(f32::INFINITY))
        })
        .max(limit(table.minimum).unwrap_or(0.0));
    let around_groups = edges + spacing * (groups.len() + 1) as f32;
    grow_groups(&mut groups, (wanted - around_groups).max(0.0));
    for (track, group) in grid.row_groups.iter().zip(&groups) {
        let between = spacing * track.span.saturating_sub(1) as f32;
        grow_rows(
            &mut rows[track.start..track.start + track.span],
            group.size - between,
            Some(group.size),
        );
    }

    let mut tracks = TableTracks::new(edge.start, if columns.keeps_any { spacing } else { 0.0 });
    let mut spans = Vec::with_capacity(groups.len());
    for (track, group) in grid.row_groups.iter().zip(&groups) {
        if track.span == 0 {
            spans.push(tracks.reserve(group.size));
            continue;
        }
        let range = track.start..track.start + track.span;
        for (row, hidden) in rows[range.clone()]
            .iter()
            .zip(&styles.collapsed.rows[range])
        {
            if *hidden {
                tracks.push_hidden();
            } else {
                tracks.push(row.size);
            }
        }
        spans.push(tracks.span(track.start, track.span));
    }
    let placed = if groups.is_empty() {
        edges
    } else {
        tracks.outer_end() + edge.end
    };
    TableRows {
        used_block_size: if styles.collapsed.rows.contains(&true) {
            placed
        } else {
            placed.max(wanted)
        },
        baselines: rows.iter().map(Row::baseline).collect(),
        tracks,
        groups: spans,
    }
}

fn measure_rows(
    grid: &TableGrid,
    styles: &TableStyles,
    outputs: &[TableCellOutput],
    basis: f32,
) -> (Vec<Row>, Vec<SpanningCell>) {
    let mut rows = styles
        .rows
        .iter()
        .map(|style| {
            let size = style.border_box(style.preferred, None, 0.0);
            Row {
                size: size.unwrap_or(0.0),
                percentage: percentage(style.preferred).unwrap_or(0.0),
                constrained: size.is_some(),
                ..Row::default()
            }
        })
        .collect::<Vec<_>>();
    let mut spanning = Vec::new();
    for ((cell, style), output) in grid.cells.iter().zip(&styles.cells).zip(outputs) {
        let row = &mut rows[cell.row];
        let sizes = &style.sizes.block;
        let edge = sizes.edge(basis);
        let content = output.content_block_size + edge.start + edge.end;
        let specified = sizes.border_box(sizes.preferred, None, edge.start + edge.end);
        let size = content.max(specified.unwrap_or(0.0));
        if style.alignment == TableCellAlignment::Baseline
            && let Some(baseline) = output.baseline()
        {
            let above = edge.start + baseline;
            row.above_baseline = Some(row.above_baseline.map_or(above, |row| row.max(above)));
            if cell.row_span == 1 {
                let below = content - above;
                row.below_baseline = Some(row.below_baseline.map_or(below, |row| row.max(below)));
            }
        }
        if cell.row_span > 1 {
            row.starts_span = true;
            spanning.push(SpanningCell {
                span: cell.row_span,
                start: cell.row,
                size,
            });
            continue;
        }
        row.size = row.size.max(size);
        row.constrained |= specified.is_some();
        row.percentage = row
            .percentage
            .max(percentage(sizes.preferred).unwrap_or(0.0));
        row.end_edge = Some(row.end_edge.map_or(edge.end, |row| row.min(edge.end)));
    }
    for row in &mut rows {
        if let Some(above) = row.above_baseline {
            row.size = row.size.max(above + row.below_baseline.unwrap_or(0.0));
        }
    }
    spanning.sort_by_key(|cell| (cell.span, cell.start));
    (rows, spanning)
}

fn measure_groups(
    grid: &TableGrid,
    styles: &TableStyles,
    rows: &mut [Row],
    spanning: &[SpanningCell],
    spacing: f32,
) -> Vec<Group> {
    let own_sizes = rows.iter().map(|row| row.size).collect::<Vec<_>>();
    for cell in spanning {
        let between = spacing * (cell.span - 1) as f32;
        grow_rows(
            &mut rows[cell.start..cell.start + cell.span],
            cell.size - between,
            None,
        );
    }
    grid.row_groups
        .iter()
        .zip(&styles.row_groups)
        .map(|(track, style)| {
            let tracks = track.start..track.start + track.span;
            let rows = &mut rows[tracks.clone()];
            cap_percentages(rows.iter_mut().map(|row| &mut row.percentage));
            let between = spacing * track.span.saturating_sub(1) as f32;
            let content = own_sizes[tracks].iter().sum::<f32>() + between;
            let specified = style.border_box(style.preferred, None, 0.0);
            let size = content.max(specified.unwrap_or(0.0));
            if size > content {
                grow_rows(rows, size - between, Some(size));
            }
            Group {
                size,
                percentage: percentage(style.preferred).unwrap_or(0.0),
                constrained: specified.is_some(),
                is_body: track.kind == TableTrackGroupKind::Body,
            }
        })
        .collect()
}
