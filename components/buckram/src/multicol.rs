// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Used column geometry and contiguous breaks for a measured inline flow.

use std::ops::Range;

#[derive(Clone, Copy, Debug)]
pub struct BlockColumnInput {
    pub count: Option<usize>,
    pub width: Option<f32>,
    pub gap: crate::FlowLength,
    pub fill: crate::MulticolFill,
    pub direct_inline: Option<(usize, usize)>,
}

#[derive(Clone, Debug, Default)]
pub struct ColumnLineMeasure {
    pub lines: Vec<(f32, f32)>,
    pub tracks: Option<ColumnTracks>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ColumnBreakAvoidance {
    pub before: bool,
    pub after: bool,
    pub inside: bool,
}

#[derive(Clone, Debug)]
pub struct BlockColumnLayout {
    pub plan: LineColumns,
    pub content_offset: crate::PhysicalOffset,
    pub source_size: crate::PhysicalSize,
    pub available_inline: f32,
    pub block_edges: crate::LogicalSides<f32>,
    content: ColumnContent,
    fill: crate::MulticolFill,
}

#[derive(Clone, Debug)]
enum ColumnContent {
    Blocks(Vec<ColumnRun>),
    Lines {
        lines: Vec<(f32, f32)>,
        orphans: usize,
        widows: usize,
        outer_breaks: Vec<f32>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColumnRunKind {
    Atomic,
    Divisible,
    Nested,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ColumnRun {
    pub start: f32,
    pub end: f32,
    pub kind: ColumnRunKind,
}

impl ColumnRun {
    fn divisible(self, limit: Option<f32>) -> bool {
        match self.kind {
            ColumnRunKind::Atomic => false,
            ColumnRunKind::Divisible => true,
            ColumnRunKind::Nested => limit.is_some_and(|limit| self.end - self.start > limit),
        }
    }
}

impl BlockColumnLayout {
    #[expect(
        clippy::too_many_arguments,
        reason = "store the formatter's resolved geometry and runs"
    )]
    pub(crate) fn new(
        tracks: ColumnTracks,
        runs: Vec<ColumnRun>,
        block_limit: Option<f32>,
        fill: crate::MulticolFill,
        source_size: crate::PhysicalSize,
        content_offset: crate::PhysicalOffset,
        available_inline: f32,
        block_edges: crate::LogicalSides<f32>,
    ) -> Self {
        let balance = fill != crate::MulticolFill::Auto;
        let plan = if runs.iter().any(|run| run.divisible(block_limit)) {
            format_block_runs(tracks, &runs, 0.0, block_limit, balance, false).0
        } else {
            let boundaries: Vec<_> = runs.iter().map(|run| (run.start, run.end)).collect();
            LineColumns::format(tracks, &boundaries, block_limit, balance, 1, 1)
        };
        Self {
            plan,
            content_offset,
            source_size,
            available_inline,
            block_edges,
            content: ColumnContent::Blocks(runs),
            fill,
        }
    }

    pub(crate) fn from_direct_lines(
        measured: &ColumnLineMeasure,
        input: BlockColumnInput,
        block_limit: Option<f32>,
        flow: crate::FlowAxes,
        available_inline: f32,
        block_edges: crate::LogicalSides<f32>,
        outer_block_limit: Option<f32>,
    ) -> Option<Self> {
        let tracks = measured.tracks?;
        let (orphans, widows) = input.direct_inline?;
        let &(_, end) = measured.lines.last()?;
        // A single line is monolithic even if the outer column is shorter.
        if measured.lines.len() < 2 {
            return None;
        }
        let edges = flow.physical_sides(block_edges);
        let mut plan = LineColumns::format(
            tracks,
            &measured.lines,
            block_limit,
            input.fill != crate::MulticolFill::Auto,
            orphans,
            widows,
        );
        let mut outer_breaks = Vec::new();
        if block_limit.is_none()
            && let Some(limit) = outer_block_limit
                .map(|limit| limit - block_edges.block_start - block_edges.block_end)
                .filter(|&limit| limit > 0.0 && limit < plan.block_size)
        {
            let sequential =
                LineColumns::format(tracks, &measured.lines, Some(limit), false, orphans, widows);
            let mut groups = sequential.columns.chunks(tracks.count).peekable();
            let mut used = 0.0;
            while let Some(group) = groups.next() {
                if groups.peek().is_some() {
                    used += limit;
                    outer_breaks.push(used);
                    continue;
                }
                let start = group[0].lines.start;
                let remaining = &measured.lines[start..];
                let final_size = if input.fill == crate::MulticolFill::Auto {
                    group
                        .iter()
                        .map(|column| {
                            measured.lines[column.lines.end - 1].1 - column.source_block_start
                        })
                        .fold(0.0_f32, f32::max)
                } else {
                    LineColumns::format(tracks, remaining, None, true, orphans, widows).block_size
                };
                outer_breaks.push(used + final_size);
                if used == 0.0 {
                    plan = LineColumns::format(
                        tracks,
                        remaining,
                        Some(final_size),
                        input.fill != crate::MulticolFill::Auto,
                        orphans,
                        widows,
                    );
                } else {
                    plan.block_size = used + final_size;
                }
            }
        }
        Some(Self {
            plan,
            content_offset: crate::PhysicalOffset {
                x: edges.left,
                y: edges.top,
            },
            source_size: flow.physical_size(crate::LogicalSize {
                inline: tracks.inline_size,
                block: end,
            }),
            available_inline,
            block_edges,
            content: ColumnContent::Lines {
                lines: measured.lines.clone(),
                orphans,
                widows,
                outer_breaks,
            },
            fill: input.fill,
        })
    }

    pub fn is_direct_inline(&self) -> bool {
        matches!(self.content, ColumnContent::Lines { .. })
    }

    pub fn direct_outer_breaks(&self) -> &[f32] {
        match &self.content {
            ColumnContent::Lines { outer_breaks, .. } => outer_breaks,
            ColumnContent::Blocks(_) => &[],
        }
    }

    /// Resume the same measured content in a new set of inner tracks. Only
    /// the last outer fragment may add overflow tracks in the inline direction.
    pub fn resume_in_outer_column(
        &self,
        source: f32,
        available_block: f32,
        continues: bool,
    ) -> (LineColumns, f32) {
        let balance = self.fill == crate::MulticolFill::BalanceAll
            || (!continues && self.fill == crate::MulticolFill::Balance);
        let tracks = self.plan.tracks;
        match &self.content {
            ColumnContent::Blocks(runs) => format_block_runs(
                tracks,
                runs,
                source,
                Some(available_block),
                balance,
                continues,
            ),
            ColumnContent::Lines {
                lines,
                orphans,
                widows,
                ..
            } => {
                let first = lines.partition_point(|&(_, end)| end <= source);
                let remaining = &lines[first..];
                let max_columns = if continues { tracks.count } else { usize::MAX };
                let mut plan = LineColumns::format_with_limit(
                    tracks,
                    remaining,
                    Some(available_block),
                    balance,
                    *orphans,
                    *widows,
                    max_columns,
                );
                // An explicit box height may leave more outer pieces once
                // the text has finished. Balance the final occupied set.
                if !balance
                    && self.fill == crate::MulticolFill::Balance
                    && plan
                        .columns
                        .last()
                        .is_some_and(|column| column.lines.end == remaining.len())
                {
                    plan = LineColumns::format_with_limit(
                        tracks,
                        remaining,
                        Some(available_block),
                        true,
                        *orphans,
                        *widows,
                        max_columns,
                    );
                }
                let next = plan.columns.last().map_or(source, |column| {
                    remaining
                        .get(column.lines.end)
                        .map_or(remaining[column.lines.end - 1].1, |&(start, _)| start)
                });
                (plan, next)
            },
        }
    }
}

fn format_block_runs(
    tracks: ColumnTracks,
    runs: &[ColumnRun],
    source: f32,
    block_limit: Option<f32>,
    balance: bool,
    limit_tracks: bool,
) -> (LineColumns, f32) {
    let end = runs.last().map_or(source, |last| last.end.max(source));
    let first = runs.partition_point(|run| run.end <= source);
    let total = end - runs.get(first).map_or(source, |run| run.start.max(source));
    let mut height = block_limit.unwrap_or(total);
    if balance && tracks.count > 1 && total > 0.0 {
        let tallest = runs[first..]
            .iter()
            .filter(|run| !run.divisible(block_limit))
            .map(|run| run.end - run.start.max(source))
            .fold(0.0_f32, f32::max);
        let (mut low, mut high) = (tallest.max(total / tracks.count as f32), total);
        let fits = |height| {
            block_columns(runs, first, source, height, block_limit)
                .take(tracks.count.saturating_add(1))
                .count()
                <= tracks.count
        };
        if fits(low) {
            high = low;
        }
        for _ in 0..32 {
            let mid = low.midpoint(high);
            if mid == low || mid == high {
                break;
            }
            if fits(mid) {
                high = mid;
            } else {
                low = mid;
            }
        }
        height = height.min(high);
    }
    let mut next = source;
    let columns = block_columns(runs, first, source, height, block_limit)
        .take(if limit_tracks {
            tracks.count
        } else {
            usize::MAX
        })
        .map(|(column, end)| {
            next = end;
            column
        })
        .collect();
    (
        LineColumns {
            tracks,
            block_size: block_limit.unwrap_or(height),
            columns,
        },
        next,
    )
}

fn block_columns(
    runs: &[ColumnRun],
    mut index: usize,
    mut offset: f32,
    height: f32,
    block_limit: Option<f32>,
) -> impl Iterator<Item = (LineColumn, f32)> + '_ {
    // A single very tall box otherwise creates a column per pixel. Keep its
    // remaining content in the last column as block overflow.
    const MAX_SPLITS_PER_RUN: usize = 4096;
    let mut splits = 0;
    std::iter::from_fn(move || {
        let first = index;
        let start = offset.max(runs.get(first)?.start);
        let ceiling = start + height;
        let mut end = start;
        while let Some(run) = runs.get(index) {
            let run_start = offset.max(run.start);
            if run.end > ceiling {
                if run.divisible(block_limit)
                    && (first == index || run.end - run_start > height)
                    && run_start < ceiling
                    && splits < MAX_SPLITS_PER_RUN
                {
                    splits += 1;
                    offset = ceiling;
                    return Some((
                        LineColumn {
                            lines: first..index + 1,
                            source_block_start: start,
                        },
                        offset,
                    ));
                }
                if first != index {
                    break;
                }
            }
            end = run.end;
            offset = end;
            index += 1;
            splits = 0;
        }
        Some((
            LineColumn {
                lines: first..index,
                source_block_start: start,
            },
            end,
        ))
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColumnTracks {
    pub inline_size: f32,
    pub gap: f32,
    pub count: usize,
}

impl ColumnTracks {
    pub fn resolve(
        available: f32,
        gap: f32,
        count: Option<usize>,
        width: Option<f32>,
    ) -> Option<Self> {
        if !available.is_finite() || available < 0.0 || !gap.is_finite() || gap < 0.0 {
            return None;
        }
        let fit = width.map(|width| (((available + gap) / (width.max(1.0) + gap)) as usize).max(1));
        let count = match (count, fit) {
            (Some(count), Some(fit)) => count.min(fit),
            (Some(count), None) | (None, Some(count)) => count,
            (None, None) => return None,
        }
        .max(1);
        let inline_size = ((available + gap) / count as f32 - gap).max(0.0);
        inline_size.is_finite().then_some(Self {
            inline_size,
            gap,
            count,
        })
    }

    pub fn inline_start(self, column: usize) -> f32 {
        column as f32 * (self.inline_size + self.gap)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineColumn {
    pub lines: Range<usize>,
    pub source_block_start: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineColumns {
    pub tracks: ColumnTracks,
    pub block_size: f32,
    pub columns: Vec<LineColumn>,
}

impl LineColumns {
    /// Progress is measured in complete lines, so the largest indivisible
    /// line sets a lower bound even if a specified height is smaller.
    pub fn format(
        tracks: ColumnTracks,
        lines: &[(f32, f32)],
        block_limit: Option<f32>,
        balance: bool,
        orphans: usize,
        widows: usize,
    ) -> Self {
        Self::format_with_limit(
            tracks,
            lines,
            block_limit,
            balance,
            orphans,
            widows,
            usize::MAX,
        )
    }

    fn format_with_limit(
        tracks: ColumnTracks,
        lines: &[(f32, f32)],
        block_limit: Option<f32>,
        balance: bool,
        orphans: usize,
        widows: usize,
        max_columns: usize,
    ) -> Self {
        if lines.is_empty() {
            return Self {
                tracks,
                block_size: block_limit.unwrap_or_default(),
                columns: Vec::new(),
            };
        }
        let end = lines.last().expect("nonempty lines").1;
        let total = end - lines[0].0;
        let mut height = block_limit.unwrap_or(total);
        if balance && tracks.count > 1 {
            let tallest = lines
                .iter()
                .map(|&(start, end)| end - start)
                .fold(0.0_f32, f32::max);
            let (mut low, mut high) = (tallest.max(total / tracks.count as f32), total);
            let fits = |height| {
                breaks(lines, height, orphans, widows)
                    .take(tracks.count.saturating_add(1))
                    .count()
                    <= tracks.count
            };
            if fits(low) {
                high = low;
            }
            // Measure with the same break choice as placement. Keep a feasible
            // upper bound and stop at float convergence rather than retrying
            // with a viewport-sized number of probes.
            for _ in 0..32 {
                let mid = low.midpoint(high);
                if mid == low || mid == high {
                    break;
                }
                if fits(mid) {
                    high = mid;
                } else {
                    low = mid;
                }
            }
            height = height.min(high);
        }
        let columns = breaks(lines, height, orphans, widows)
            .take(max_columns)
            .map(|range| LineColumn {
                source_block_start: lines[range.start].0,
                lines: range,
            })
            .collect();
        Self {
            tracks,
            block_size: block_limit.unwrap_or(height),
            columns,
        }
    }

    pub fn column_at_block_offset(&self, source_block: f32) -> usize {
        self.columns
            .partition_point(|column| column.source_block_start <= source_block)
            .saturating_sub(1)
    }
}

fn breaks(
    lines: &[(f32, f32)],
    height: f32,
    orphans: usize,
    widows: usize,
) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut start = 0usize;
    std::iter::from_fn(move || {
        let remaining = lines.get(start..)?.first()?;
        let ceiling = remaining.0 + height;
        let fits = lines[start..].partition_point(|&(_, end)| end <= ceiling);
        let mut count = fits.max(1);
        let left = lines.len() - start;
        if count < left && count >= orphans && left - count < widows {
            // Move the boundary back when both sides can still retain their
            // minimum lines. If impossible, relax to preserve progress.
            count = left
                .checked_sub(widows)
                .filter(|&before| before >= orphans)
                .unwrap_or(count);
        }
        let range = start..start + count;
        start = range.end;
        Some(range)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn used_tracks_and_balancing_keep_complete_lines() {
        let tracks = ColumnTracks::resolve(410.0, 10.0, Some(2), None).unwrap();
        assert_eq!(tracks.inline_size, 200.0);
        assert_eq!(tracks.inline_start(1), 210.0);
        let lines = [(0.0, 50.0), (50.0, 100.0), (100.0, 170.0)];
        let balanced = LineColumns::format(tracks, &lines, None, true, 1, 1);
        assert_eq!(balanced.block_size, 100.0);
        assert_eq!(balanced.columns[0].lines, 0..2);
        assert_eq!(balanced.columns[1].lines, 2..3);
        let sequential = LineColumns::format(tracks, &lines, Some(50.0), false, 1, 1);
        assert_eq!(sequential.block_size, 50.0);
        assert_eq!(
            sequential.columns.len(),
            3,
            "overflow columns retain content"
        );
    }
}
