// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// Ported from Taffy's grid module (MIT, Copyright (c) 2018 Visly Inc.,
// Copyright (c) 2026 Taffy Authors); see LICENSE-TAFFY.
// SPDX-License-Identifier: MPL-2.0 AND MIT

//! Which grid cells auto-placement has filled (CSS Grid 2 §8.5).
//!
//! Each track keeps its occupied cells as sorted, disjoint intervals of
//! origin-zero lines in the other axis, so memory follows the item count
//! rather than the cell count. Both orientations are kept.

use std::ops::Range;

use crate::LogicalAxis;

use super::lines::{LinePair, OriginZeroLine, PerAxis, TrackCounts, other_axis};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum CellState {
    #[default]
    Unoccupied,
    DefinitelyPlaced,
    AutoPlaced,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Interval {
    lines: Range<i16>,
    state: CellState,
}

impl Interval {
    fn overlaps(&self, lines: &Range<i16>) -> bool {
        self.lines.start < lines.end && self.lines.end > lines.start
    }
}

#[derive(Clone, Debug, Default)]
struct TrackCells {
    intervals: Vec<Interval>,
    /// The furthest end line of an auto-placed item starting in this track.
    cursor: Option<OriginZeroLine>,
}

impl TrackCells {
    fn is_empty(&self) -> bool {
        self.intervals.is_empty()
    }

    /// Set `lines` to `state`, overwriting what was there.
    fn paint(&mut self, lines: Range<i16>, state: CellState) {
        if lines.start >= lines.end {
            return;
        }
        match self.intervals.last_mut() {
            None => {
                self.intervals.push(Interval { lines, state });
                return;
            },
            Some(last) if last.lines.end <= lines.start => {
                if last.state == state && last.lines.end == lines.start {
                    last.lines.end = lines.end;
                } else {
                    self.intervals.push(Interval { lines, state });
                }
                return;
            },
            Some(_) => {},
        }
        let mut result: Vec<Interval> = Vec::with_capacity(self.intervals.len() + 2);
        for interval in &self.intervals {
            if interval.lines.end <= lines.start {
                result.push(interval.clone());
            } else if interval.lines.start < lines.start {
                result.push(Interval {
                    lines: interval.lines.start..lines.start,
                    state: interval.state,
                });
            }
        }
        push_merged(
            &mut result,
            Interval {
                lines: lines.clone(),
                state,
            },
        );
        for interval in &self.intervals {
            let trimmed = if interval.lines.start >= lines.end {
                interval.clone()
            } else if interval.lines.end > lines.end {
                Interval {
                    lines: lines.end..interval.lines.end,
                    state: interval.state,
                }
            } else {
                continue;
            };
            push_merged(&mut result, trimmed);
        }
        self.intervals = result;
    }

    /// The last occupied cell a search along `lines` collides with, or
    /// `None` when `lines` is free. Every search start before it collides
    /// too, so the search can jump past it.
    fn collision_extent(&self, lines: &Range<i16>) -> Option<i16> {
        let interval = self
            .intervals
            .iter()
            .rev()
            .take_while(|interval| interval.lines.end > lines.start)
            .find(|interval| interval.overlaps(lines))?;
        Some(interval.lines.end - 1)
    }

    #[cfg(test)]
    fn state_at(&self, line: i16) -> CellState {
        self.intervals
            .iter()
            .find(|interval| interval.lines.contains(&line))
            .map_or(CellState::Unoccupied, |interval| interval.state)
    }
}

fn push_merged(result: &mut Vec<Interval>, interval: Interval) {
    match result.last_mut() {
        Some(last) if last.state == interval.state && last.lines.end == interval.lines.start => {
            last.lines.end = interval.lines.end;
        },
        _ => result.push(interval),
    }
}

/// Occupied cells, growing in every direction as items are placed.
pub(crate) struct Occupancy {
    counts: PerAxis<TrackCounts>,
    /// Per column: occupied row lines. Per row: occupied column lines.
    cells: PerAxis<Vec<TrackCells>>,
}

impl Occupancy {
    /// Start from estimated counts; placement grows them as needed.
    pub(crate) fn with_counts(counts: PerAxis<TrackCounts>) -> Self {
        Self {
            counts,
            cells: PerAxis::new(
                vec![TrackCells::default(); counts.inline.len()],
                vec![TrackCells::default(); counts.block.len()],
            ),
        }
    }

    pub(crate) fn counts(&self, axis: LogicalAxis) -> TrackCounts {
        self.counts.copied(axis)
    }

    fn grow(&mut self, axis: LogicalAxis, lines: LinePair<OriginZeroLine>) {
        let counts = self.counts.get_mut(axis);
        let before = (-(counts.negative_implicit as i16) - lines.start.0).max(0) as u16;
        let after = (lines.end.0 - counts.implicit_end_line().0).max(0) as u16;
        counts.negative_implicit += before;
        counts.positive_implicit += after;
        let cells = self.cells.get_mut(axis);
        if before > 0 {
            cells.splice(0..0, (0..before).map(|_| TrackCells::default()));
        }
        cells.resize(cells.len() + after as usize, TrackCells::default());
    }

    /// Mark the area `primary` by `secondary` lines, growing the grid to
    /// hold it.
    pub(crate) fn mark(
        &mut self,
        primary_axis: LogicalAxis,
        primary: LinePair<OriginZeroLine>,
        secondary: LinePair<OriginZeroLine>,
        state: CellState,
    ) {
        let secondary_axis = other_axis(primary_axis);
        self.grow(primary_axis, primary);
        self.grow(secondary_axis, secondary);
        if state == CellState::AutoPlaced && primary.span() > 0 && secondary.span() > 0 {
            let track = self.counts(secondary_axis).next_track(secondary.start) as usize;
            let cursor = &mut self.cells.get_mut(secondary_axis)[track].cursor;
            *cursor = (*cursor).max(Some(primary.end));
        }
        for axis in [primary_axis, secondary_axis] {
            let (own, other) = if axis == primary_axis {
                (primary, secondary)
            } else {
                (secondary, primary)
            };
            let range = self.counts(axis).track_range(own);
            let cells = self.cells.get_mut(axis);
            for track in range {
                cells[track as usize].paint(other.start.0..other.end.0, state);
            }
        }
    }

    /// `None` when the area is free; otherwise the next primary-axis line a
    /// search can start from without meeting the same cells.
    pub(crate) fn collision_jump(
        &self,
        primary_axis: LogicalAxis,
        primary: LinePair<OriginZeroLine>,
        secondary: LinePair<OriginZeroLine>,
    ) -> Option<OriginZeroLine> {
        let secondary_axis = other_axis(primary_axis);
        let cells = self.cells.get(secondary_axis);
        let range = self.counts(secondary_axis).track_range(secondary);
        let lines = primary.start.0..primary.end.0;
        (range.start.max(0)..range.end.min(cells.len() as i16))
            .filter_map(|track| cells[track as usize].collision_extent(&lines))
            .max()
            .map(|cell| OriginZeroLine(cell + 1))
    }

    /// `None` when every track of `lines` in `axis` is empty; otherwise the
    /// line after the last occupied one. Places items that span every
    /// track of the other axis.
    pub(crate) fn occupied_track_jump(
        &self,
        axis: LogicalAxis,
        lines: LinePair<OriginZeroLine>,
    ) -> Option<OriginZeroLine> {
        let counts = self.counts(axis);
        let cells = self.cells.get(axis);
        let range = counts.track_range(lines);
        (range.start.max(0)..range.end.min(cells.len() as i16))
            .rev()
            .find(|&track| !cells[track as usize].is_empty())
            .map(|track| counts.line_before(track as u16) + 1)
    }

    /// Whether occupancy track `index` in `axis` holds any item.
    pub(crate) fn track_is_occupied(&self, axis: LogicalAxis, index: usize) -> bool {
        self.cells
            .get(axis)
            .get(index)
            .is_some_and(|track| !track.is_empty())
    }

    /// The sparse auto-placement cursor of the secondary track starting at
    /// `line`, for a search along `primary_axis`.
    pub(crate) fn cursor(
        &self,
        primary_axis: LogicalAxis,
        line: OriginZeroLine,
    ) -> Option<OriginZeroLine> {
        let secondary_axis = other_axis(primary_axis);
        let track = self.counts(secondary_axis).next_track(line);
        let cells = self.cells.get(secondary_axis);
        if track < 0 || track as usize >= cells.len() {
            return None;
        }
        cells[track as usize].cursor
    }

    #[cfg(test)]
    pub(crate) fn state(&self, column: OriginZeroLine, row: OriginZeroLine) -> CellState {
        let track = self.counts(LogicalAxis::Block).next_track(row);
        self.cells.block[track as usize].state_at(column.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(start: i16, end: i16) -> LinePair<OriginZeroLine> {
        LinePair::new(OriginZeroLine(start), OriginZeroLine(end))
    }

    #[test]
    fn marking_grows_the_grid_both_ways() {
        let mut occupancy = Occupancy::with_counts(PerAxis::new(
            TrackCounts::new(0, 2, 0),
            TrackCounts::new(0, 2, 0),
        ));
        occupancy.mark(
            LogicalAxis::Inline,
            lines(-1, 1),
            lines(1, 4),
            CellState::DefinitelyPlaced,
        );
        assert_eq!(
            occupancy.counts(LogicalAxis::Inline),
            TrackCounts::new(1, 2, 0)
        );
        assert_eq!(
            occupancy.counts(LogicalAxis::Block),
            TrackCounts::new(0, 2, 2)
        );
        assert_eq!(
            occupancy.state(OriginZeroLine(-1), OriginZeroLine(3)),
            CellState::DefinitelyPlaced
        );
        assert_eq!(
            occupancy.state(OriginZeroLine(1), OriginZeroLine(3)),
            CellState::Unoccupied
        );
    }

    #[test]
    fn collisions_jump_past_the_whole_interval() {
        let mut occupancy = Occupancy::with_counts(PerAxis::new(
            TrackCounts::new(0, 6, 0),
            TrackCounts::new(0, 1, 0),
        ));
        occupancy.mark(
            LogicalAxis::Inline,
            lines(1, 4),
            lines(0, 1),
            CellState::AutoPlaced,
        );
        assert_eq!(
            occupancy.collision_jump(LogicalAxis::Inline, lines(0, 2), lines(0, 1)),
            Some(OriginZeroLine(4))
        );
        assert_eq!(
            occupancy.collision_jump(LogicalAxis::Inline, lines(4, 6), lines(0, 1)),
            None
        );
        assert_eq!(
            occupancy.cursor(LogicalAxis::Inline, OriginZeroLine(0)),
            Some(OriginZeroLine(4))
        );
    }

    #[test]
    fn repainting_splits_and_merges_intervals() {
        let mut track = TrackCells::default();
        track.paint(0..6, CellState::AutoPlaced);
        track.paint(2..4, CellState::DefinitelyPlaced);
        assert_eq!(track.intervals.len(), 3);
        track.paint(2..4, CellState::AutoPlaced);
        assert_eq!(
            track.intervals,
            vec![Interval {
                lines: 0..6,
                state: CellState::AutoPlaced
            }]
        );
    }
}
