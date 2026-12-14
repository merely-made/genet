// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Row boundaries are measured in the original K4d grid. Only repeated
//! header/footer groups consume extra space in the enclosing block flow.

use crate::LogicalRect;
use crate::{TableFragment, TableFragmentRole, TableTrackGroupKind};

#[derive(Clone, Copy, Debug)]
pub struct TableSlice {
    header: f32,
    footer: f32,
    start: f32,
    end: f32,
}

impl TableSlice {
    /// Reconstruct a piece using the retained grid chain, keeping paint and
    /// structural fragments on the same row coordinates. The source table
    /// itself never acquires duplicate tracks.
    pub fn from_grid(
        parts: &[TableFragment],
        previous_height: f32,
        previous_count: usize,
        height: f32,
    ) -> Self {
        let mut header = 0.0;
        let total = parts
            .iter()
            .find(|p| p.role == TableFragmentRole::Grid)
            .map_or(0.0, |p| p.rect.block_size);
        let mut footer = total;
        for part in parts {
            match part.role {
                TableFragmentRole::RowGroup(TableTrackGroupKind::Header) if header == 0.0 => {
                    header = part.rect.block_start + part.rect.block_size
                },
                TableFragmentRole::RowGroup(TableTrackGroupKind::Footer) if footer == total => {
                    footer = part.rect.block_start
                },
                _ => {},
            }
        }
        let repeated = header + total - footer;
        let start = header + previous_height - previous_count as f32 * repeated;
        Self {
            header,
            footer,
            start,
            end: start + height - repeated,
        }
    }

    /// A repeated group stays complete. A rowspan or column track crossing
    /// a boundary contributes only the intersection in this fragmentainer.
    pub fn project(self, mut rect: LogicalRect) -> Option<LogicalRect> {
        let start = rect.block_start;
        let end = start + rect.block_size;
        if end <= self.header && start < self.header {
            return Some(rect);
        }
        if start >= self.footer {
            rect.block_start += self.header + self.end - self.start - self.footer;
            return Some(rect);
        }
        let from = if start < self.header {
            start
        } else {
            start.max(self.start) - self.start + self.header
        };
        let to = if end > self.footer {
            end - self.footer + self.end - self.start + self.header
        } else {
            end.min(self.end) - self.start + self.header
        };
        if to < from || (to == from && rect.block_size > 0.0) {
            return None;
        }
        rect.block_start = from;
        rect.block_size = to - from;
        Some(rect)
    }

    /// Collapsed border strokes straddle their winning track edge, so use
    /// the centerline to choose a band rather than clipping the stroke.
    pub fn border(self, mut rect: LogicalRect, horizontal: bool) -> Option<LogicalRect> {
        if !horizontal {
            return self.project(rect);
        }
        let mid = rect.block_start + 0.5 * rect.block_size;
        if mid <= self.header {
            return Some(rect);
        }
        if mid >= self.footer {
            rect.block_start += self.header + self.end - self.start - self.footer;
        } else if mid >= self.start && mid <= self.end {
            rect.block_start += self.header - self.start;
        } else {
            return None;
        }
        Some(rect)
    }
}

pub(crate) struct TableRows {
    size: f32,
    header: f32,
    footer: f32,
    rows: Vec<f32>,
    pub(crate) ends: Vec<f32>,
}
impl TableRows {
    pub(crate) fn new(layout: &crate::TableBlockLayout) -> Option<Self> {
        let starts = &layout.sizing.row_offsets;
        if starts.len() < 2
            || starts
                .windows(2)
                .zip(&layout.sizing.row_sizes)
                .any(|(pair, height)| pair[1] > pair[0] + height + f32::EPSILON)
        {
            return None;
        }
        let size = layout.sizing.used_table_block_size;
        let base = TableSlice::from_grid(layout.fragments.fragments(), 0.0, 0, size);
        let mut rows: Vec<_> = layout
            .sizing
            .row_offsets
            .iter()
            .copied()
            .filter(|at| *at > base.header && *at < base.footer)
            .collect();
        rows.push(base.footer);
        Some(Self {
            size,
            header: base.header,
            footer: size - base.footer,
            rows,
            ends: Vec::new(),
        })
    }

    /// Keep whole rows wherever a legal row break fits. If a header and a
    /// footer consume the whole track there is no resumable body.
    pub(crate) fn layout(&mut self, limit: Option<f32>, start: f32) -> f32 {
        self.ends.clear();
        let Some(limit) = limit.filter(|v| *v > self.header + self.footer) else {
            return self.size;
        };
        let initial = limit - start.rem_euclid(limit);
        if self.size <= initial {
            return self.size;
        }
        let mut offset = self.header;
        let mut used = 0.0;
        let mut first = 0;
        while first < self.rows.len() {
            let available =
                if first == 0 && self.rows[first] - offset + self.header + self.footer <= initial {
                    initial
                } else {
                    limit
                };
            let capacity = available - self.header - self.footer;
            let count = self.rows[first..]
                .partition_point(|at| *at - offset <= capacity)
                .max(1);
            first += count;
            let end = self.rows[first - 1];
            used += self.header + end - offset + self.footer;
            self.ends.push(used);
            offset = end;
        }
        used
    }
}
