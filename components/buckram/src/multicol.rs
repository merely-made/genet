// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Used column geometry and contiguous breaks for a measured inline flow.

use std::ops::Range;

#[derive(Clone, Copy, Debug)]
pub struct BlockColumnInput {
    pub count: Option<usize>,
    pub width: Option<f32>,
    pub gap: crate::FlowLength,
    pub balance: bool,
    pub direct_inline: bool,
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
