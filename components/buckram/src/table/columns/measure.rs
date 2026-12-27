use crate::{BlockBoxSizing, IntrinsicSizes};

use super::{Column, TableGrid, TableStyles, share::share_among_columns};
use crate::table::{
    TableAxisStyle,
    styles::{cap_percentages, percentage},
};

struct Specified {
    size: Option<f32>,
    minimum: f32,
    maximum: f32,
    percentage: f32,
    edges: f32,
}

impl Specified {
    fn of(style: &TableAxisStyle) -> Self {
        let edges = style.edges(0.0);
        let length = |value| style.border_box(value, None, edges);
        Self {
            size: length(style.preferred),
            minimum: length(style.minimum).unwrap_or(0.0),
            maximum: length(style.maximum).unwrap_or(f32::INFINITY),
            percentage: percentage(style.preferred).map_or(0.0, |size| {
                percentage(style.maximum).map_or(size, |maximum| size.min(maximum))
            }),
            edges,
        }
    }

    fn limited(&self, size: f32) -> f32 {
        size.min(self.maximum).max(self.minimum)
    }

    fn column(&self, content: IntrinsicSizes) -> Column {
        let min = self.limited(content.min_content + self.edges);
        let max = self.size.unwrap_or(content.max_content + self.edges);
        Column {
            min,
            max: self.limited(max).max(min),
            percentage: self.percentage,
            percentage_edges: 0.0,
            constrained: self.size.is_some(),
            dropped: false,
        }
    }
}

pub(super) fn measure_columns(
    grid: &TableGrid,
    styles: &TableStyles,
    contents: &[IntrinsicSizes],
    fixed: bool,
) -> Vec<Column> {
    let mut columns = grid
        .columns
        .iter()
        .zip(&styles.columns)
        .map(|(track, own)| {
            let own = Specified::of(own);
            let mut column = own.column(IntrinsicSizes::ZERO);
            let group = track.group.filter(|_| !fixed && !column.constrained);
            if let Some(size) =
                group.and_then(|group| Specified::of(&styles.column_groups[group]).size)
            {
                column.max = own.limited(size);
                column.constrained = true;
            }
            column
        })
        .collect::<Vec<_>>();
    if fixed {
        add_first_row(&mut columns, grid, styles, contents);
    } else {
        add_cells(&mut columns, grid, styles, contents);
        cap_percentages(columns.iter_mut().map(|column| &mut column.percentage));
    }
    columns
}

fn add_cells(
    columns: &mut [Column],
    grid: &TableGrid,
    styles: &TableStyles,
    contents: &[IntrinsicSizes],
) {
    let mut has_cells = vec![false; columns.len()];
    let mut single = Vec::with_capacity(grid.cells.len());
    let mut spanning = Vec::new();
    for ((cell, style), content) in grid.cells.iter().zip(&styles.cells).zip(contents) {
        let specified = Specified::of(&style.sizes.inline);
        let mut measured = specified.column(*content);
        if cell.keeps_width
            && let Some(size) = specified.size
        {
            measured.min = measured.min.max(size);
            measured.max = measured.max.max(size);
        }
        has_cells[cell.column] = true;
        if cell.column_span == 1 {
            columns[cell.column].constrained |= measured.constrained;
            single.push((cell.column, measured));
        } else {
            spanning.push((cell.column_span, cell.column, measured));
        }
    }
    for (index, cell) in single {
        let column = &mut columns[index];
        let max = if column.constrained && !cell.constrained {
            cell.min
        } else {
            cell.max
        };
        column.min = column.min.max(cell.min);
        column.max = column.max.max(max).max(column.min);
        column.percentage = column.percentage.max(cell.percentage);
    }
    for (column, has_cells) in columns.iter_mut().zip(has_cells) {
        column.dropped = !has_cells && column.max == 0.0 && column.percentage == 0.0;
    }
    spanning.sort_by_key(|(span, start, _)| (*span, *start));
    let mut sizes = Vec::new();
    for (span, start, cell) in spanning {
        spread_cell(
            &mut columns[start..start + span],
            cell,
            styles.spacing.inline,
            &mut sizes,
        );
    }
}

fn spread_cell(columns: &mut [Column], cell: Column, spacing: f32, sizes: &mut Vec<f32>) {
    let kept = columns.iter().filter(|column| !column.dropped).count();
    let between = spacing * kept.saturating_sub(1) as f32;
    spread_percentage(columns, cell.percentage);
    share_among_columns(columns, (cell.min - between).max(0.0), true, sizes);
    for (column, size) in columns.iter_mut().zip(sizes.iter()) {
        column.min = column.min.max(*size);
        column.max = column.max.max(column.min);
    }
    share_among_columns(
        columns,
        (cell.max - between).max(0.0),
        cell.constrained,
        sizes,
    );
    for (column, size) in columns.iter_mut().zip(sizes.iter()) {
        column.max = column.max.max(*size);
    }
}

fn spread_percentage(columns: &mut [Column], percentage: f32) {
    let rest = percentage - columns.iter().map(|column| column.percentage).sum::<f32>();
    if rest <= 0.0 {
        return;
    }
    let takes_part = |column: &Column| !column.dropped && column.percentage == 0.0;
    let (count, total) = columns
        .iter()
        .filter(|column| takes_part(column))
        .fold((0, 0.0), |(count, total), column| {
            (count + 1, total + column.max)
        });
    for column in columns.iter_mut().filter(|column| takes_part(column)) {
        column.percentage = if total > 0.0 {
            rest * column.max / total
        } else {
            rest / count as f32
        };
    }
}

fn add_first_row(
    columns: &mut [Column],
    grid: &TableGrid,
    styles: &TableStyles,
    contents: &[IntrinsicSizes],
) {
    for ((cell, style), content) in grid.cells.iter().zip(&styles.cells).zip(contents) {
        if cell.row != 0 {
            continue;
        }
        let specified = Specified::of(&style.sizes.inline);
        let is_single = cell.column_span == 1;
        let span = cell.column_span as f32;
        let between = styles.spacing.inline * (span - 1.0);
        let size = specified
            .size
            .map(|size| (size.min(specified.maximum) - between).max(0.0) / span);
        let widest = specified.column(*content).max;
        let widest = (widest - between).max(0.0) / span;
        for column in &mut columns[cell.column..cell.column + cell.column_span] {
            if column.constrained {
                continue;
            }
            if let Some(size) = size {
                column.max = size.max(column.min);
                column.constrained = true;
            } else {
                column.max = column.max.max(widest);
            }
            if is_single || column.percentage == 0.0 {
                column.percentage = column.percentage.max(specified.percentage / span);
            }
            if is_single
                && specified.percentage > 0.0
                && style.sizes.inline.box_sizing == BlockBoxSizing::ContentBox
            {
                column.percentage_edges = specified.edges;
            }
        }
    }
}
