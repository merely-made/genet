// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// Ported from Taffy's grid module (MIT, Copyright (c) 2018 Visly Inc.,
// Copyright (c) 2026 Taffy Authors); see LICENSE-TAFFY.
// SPDX-License-Identifier: MPL-2.0 AND MIT

//! The grid item placement algorithm (CSS Grid 2 §8.5).

use crate::LogicalAxis;

use super::input::GridAutoFlow;
use super::lines::{
    LinePair, MAX_GRID_TRACKS, MAX_LINE, MIN_LINE, OriginZeroLine, PerAxis, TrackCounts, other_axis,
};
use super::occupancy::{CellState, Occupancy};

/// A placement edge with names resolved, in origin-zero lines.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Placement {
    #[default]
    Auto,
    Line(OriginZeroLine),
    Span(u16),
}

impl Placement {
    pub(crate) fn span(count: u16) -> Self {
        Self::Span(count.clamp(1, MAX_GRID_TRACKS))
    }
}

impl LinePair<Placement> {
    /// Whether either edge names a line, so placement needs no search in
    /// this axis.
    pub(crate) const fn is_definite(self) -> bool {
        matches!(
            (self.start, self.end),
            (Placement::Line(_), _) | (_, Placement::Line(_))
        )
    }

    /// The tracks an edge pair without a line covers (§8.3.1).
    pub(crate) const fn indefinite_span(self) -> u16 {
        match (self.start, self.end) {
            (Placement::Span(span), _) | (_, Placement::Span(span)) => span,
            _ => 1,
        }
    }

    /// Both lines of a definite placement; swaps reversed lines and gives
    /// equal lines one track.
    pub(crate) fn definite_lines(self) -> LinePair<OriginZeroLine> {
        match (self.start, self.end) {
            (Placement::Line(start), Placement::Line(end)) if start == end => {
                LinePair::new(start, start + 1)
            },
            (Placement::Line(a), Placement::Line(b)) => LinePair::new(a.min(b), a.max(b)),
            (Placement::Line(line), Placement::Span(span)) => LinePair::new(line, line + span),
            (Placement::Line(line), Placement::Auto) => LinePair::new(line, line + 1),
            (Placement::Span(span), Placement::Line(line)) => LinePair::new(line - span, line),
            (Placement::Auto, Placement::Line(line)) => LinePair::new(line - 1, line),
            _ => panic!("definite_lines needs a line on one edge"),
        }
    }

    /// An absolutely positioned item's lines: `None` edges fall back to the
    /// padding edge (§9.1).
    pub(crate) fn positioned_lines(self) -> LinePair<Option<OriginZeroLine>> {
        match (self.start, self.end) {
            (Placement::Line(_), Placement::Line(_)) => self.definite_lines().map(Some),
            (Placement::Line(line), Placement::Span(span)) => {
                LinePair::new(Some(line), Some(line + span))
            },
            (Placement::Line(line), Placement::Auto) => LinePair::new(Some(line), None),
            (Placement::Span(span), Placement::Line(line)) => {
                LinePair::new(Some(line - span), Some(line))
            },
            (Placement::Auto, Placement::Line(line)) => LinePair::new(None, Some(line)),
            _ => LinePair::new(None, None),
        }
    }
}

/// Each in-flow item's placement in both axes.
pub(crate) type ItemPlacement = PerAxis<LinePair<Placement>>;

fn advance(line: OriginZeroLine) -> OriginZeroLine {
    OriginZeroLine(line.0.saturating_add(1))
}

fn span_from(start: OriginZeroLine, span: u16) -> LinePair<OriginZeroLine> {
    let clamp = |value: i32| OriginZeroLine(value.clamp(i16::MIN.into(), i16::MAX.into()) as i16);
    LinePair::new(
        clamp(start.0.into()),
        clamp(i32::from(start.0) + i32::from(span)),
    )
}

/// Keep a placement inside the limited grid with at least one track.
fn clamp_to_limited_grid(lines: LinePair<OriginZeroLine>) -> LinePair<OriginZeroLine> {
    let start = lines.start.0.clamp(MIN_LINE, MAX_LINE - 1);
    let end = lines.end.0.clamp(start + 1, MAX_LINE);
    LinePair::new(OriginZeroLine(start), OriginZeroLine(end))
}

/// Place every item, growing the implicit grid. `placements` is in
/// order-modified document order; the result is each item's lines in the
/// same order.
pub(crate) fn place_items(
    occupancy: &mut Occupancy,
    placements: &[ItemPlacement],
    auto_flow: GridAutoFlow,
) -> Vec<PerAxis<LinePair<OriginZeroLine>>> {
    let primary_axis = auto_flow.primary_axis();
    let secondary_axis = other_axis(primary_axis);
    let unplaced = LinePair::new(OriginZeroLine(0), OriginZeroLine(0));
    let mut areas = vec![PerAxis::new(unplaced, unplaced); placements.len()];
    let mut record = |occupancy: &mut Occupancy,
                      index: usize,
                      primary: LinePair<OriginZeroLine>,
                      secondary: LinePair<OriginZeroLine>,
                      state: CellState| {
        let primary = clamp_to_limited_grid(primary);
        let secondary = clamp_to_limited_grid(secondary);
        occupancy.mark(primary_axis, primary, secondary, state);
        *areas[index].get_mut(primary_axis) = primary;
        *areas[index].get_mut(secondary_axis) = secondary;
    };

    // 1. Items locked to a position in both axes.
    for (index, placement) in placements.iter().enumerate() {
        if placement.inline.is_definite() && placement.block.is_definite() {
            record(
                occupancy,
                index,
                placement.get(primary_axis).definite_lines(),
                placement.get(secondary_axis).definite_lines(),
                CellState::DefinitelyPlaced,
            );
        }
    }

    // 2. Items locked in the secondary axis only.
    for (index, placement) in placements.iter().enumerate() {
        if placement.get(secondary_axis).is_definite() && !placement.get(primary_axis).is_definite()
        {
            let (primary, secondary) = place_secondary_locked(occupancy, *placement, auto_flow);
            record(occupancy, index, primary, secondary, CellState::AutoPlaced);
        }
    }

    // 3 is the implicit grid estimate the occupancy started from.
    // 4. Everything else, from the auto-placement cursor.
    let start = (
        occupancy.counts(primary_axis).implicit_start_line(),
        occupancy.counts(secondary_axis).implicit_start_line(),
    );
    let mut cursor = start;
    for (index, placement) in placements.iter().enumerate() {
        if placement.get(secondary_axis).is_definite() {
            continue;
        }
        let (primary, secondary) = place_remaining(occupancy, *placement, auto_flow, cursor);
        record(occupancy, index, primary, secondary, CellState::AutoPlaced);
        cursor = if auto_flow.is_dense() {
            start
        } else {
            (primary.end, secondary.start)
        };
    }
    areas
}

/// Step 2: search the primary axis of a secondary-locked item's track.
fn place_secondary_locked(
    occupancy: &Occupancy,
    placement: ItemPlacement,
    auto_flow: GridAutoFlow,
) -> (LinePair<OriginZeroLine>, LinePair<OriginZeroLine>) {
    let primary_axis = auto_flow.primary_axis();
    let secondary = placement.get(other_axis(primary_axis)).definite_lines();
    let grid_start = occupancy.counts(primary_axis).implicit_start_line();
    let mut position = if auto_flow.is_dense() {
        grid_start
    } else {
        occupancy
            .cursor(primary_axis, secondary.start)
            .unwrap_or(grid_start)
    };
    let span = placement.get(primary_axis).indefinite_span();
    loop {
        let primary = span_from(position, span);
        match occupancy.collision_jump(primary_axis, primary, secondary) {
            None => return (primary, secondary),
            Some(next) => position = next,
        }
    }
}

/// Step 4: items with no secondary-axis position.
fn place_remaining(
    occupancy: &Occupancy,
    placement: ItemPlacement,
    auto_flow: GridAutoFlow,
    (mut primary_index, mut secondary_index): (OriginZeroLine, OriginZeroLine),
) -> (LinePair<OriginZeroLine>, LinePair<OriginZeroLine>) {
    let primary_axis = auto_flow.primary_axis();
    let secondary_axis = other_axis(primary_axis);
    let primary_placement = *placement.get(primary_axis);
    let secondary_span = placement.get(secondary_axis).indefinite_span();
    let primary_counts = occupancy.counts(primary_axis);

    if primary_placement.is_definite() {
        let primary = primary_placement.definite_lines();
        secondary_index = if auto_flow.is_dense() {
            occupancy.counts(secondary_axis).implicit_start_line()
        } else if primary.start < primary_index {
            advance(secondary_index)
        } else {
            secondary_index
        };
        loop {
            let secondary = span_from(secondary_index, secondary_span);
            match occupancy.collision_jump(secondary_axis, secondary, primary) {
                Some(next) => secondary_index = next,
                None => return (primary, secondary),
            }
        }
    }

    let primary_span = primary_placement.indefinite_span();
    let spans_every_primary_track = primary_span as usize >= primary_counts.len();
    loop {
        let primary = span_from(primary_index, primary_span);
        let secondary = span_from(secondary_index, secondary_span);
        if primary.end > primary_counts.implicit_end_line() {
            // Out of bounds at the search start can never fit: let the
            // limited-grid clamp take it.
            if primary_index == primary_counts.implicit_start_line() {
                return (primary, secondary);
            }
            secondary_index = advance(secondary_index);
            primary_index = primary_counts.implicit_start_line();
            continue;
        }
        if spans_every_primary_track {
            match occupancy.occupied_track_jump(secondary_axis, secondary) {
                Some(next) => {
                    secondary_index = next;
                    primary_index = primary_counts.implicit_start_line();
                    continue;
                },
                None => return (primary, secondary),
            }
        }
        match occupancy.collision_jump(primary_axis, primary, secondary) {
            Some(next) => primary_index = next,
            None => return (primary, secondary),
        }
    }
}

/// The track counts placement starts from (CSS Grid 2 §8.5 step 3): exact
/// before and in the explicit grid, a lower bound after it.
pub(crate) fn estimate_counts(
    explicit: PerAxis<u16>,
    placements: &[ItemPlacement],
) -> PerAxis<TrackCounts> {
    let axis_counts = |axis: LogicalAxis| {
        let (mut low, mut high, mut widest) = (OriginZeroLine(0), OriginZeroLine(0), 0_u16);
        for placement in placements {
            let (start, end, span) = known_extent(*placement.get(axis));
            low = low.min(start);
            high = high.max(end);
            widest = widest.max(span);
        }
        let explicit = explicit.copied(axis);
        let before = low.implied_negative_tracks();
        let mut after = high.implied_positive_tracks(explicit);
        if before + explicit + after < widest {
            after = widest - explicit - before;
        }
        TrackCounts::new(before, explicit, after)
    };
    PerAxis::new(
        axis_counts(LogicalAxis::Inline),
        axis_counts(LogicalAxis::Block),
    )
}

/// The lowest and highest line a placement can touch, and its span when it
/// has no line (§8.3.1 conflict handling applied).
fn known_extent(lines: LinePair<Placement>) -> (OriginZeroLine, OriginZeroLine, u16) {
    let zero = OriginZeroLine(0);
    let (low, high) = match (lines.start, lines.end) {
        (Placement::Line(_), Placement::Line(_)) => {
            let lines = lines.definite_lines();
            (lines.start, lines.end)
        },
        (Placement::Line(line), Placement::Auto) => (line, line + 1),
        (Placement::Line(line), Placement::Span(span)) => (line, line + span),
        (Placement::Auto, Placement::Line(line)) => (line - 1, line),
        (Placement::Span(span), Placement::Line(line)) => (line - span, line),
        _ => (zero, zero),
    };
    let span = if lines.is_definite() {
        1
    } else {
        lines.indefinite_span()
    };
    (
        OriginZeroLine(low.0.max(MIN_LINE)),
        OriginZeroLine(high.0.min(MAX_LINE)),
        span,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(index: i16) -> Placement {
        Placement::Line(OriginZeroLine(index))
    }

    fn auto() -> LinePair<Placement> {
        LinePair::default()
    }

    fn place(placements: &[ItemPlacement], flow: GridAutoFlow) -> Vec<((i16, i16), (i16, i16))> {
        let mut occupancy = Occupancy::with_counts(PerAxis::new(
            TrackCounts::new(0, 3, 0),
            TrackCounts::new(0, 2, 0),
        ));
        place_items(&mut occupancy, placements, flow)
            .into_iter()
            .map(|area| {
                (
                    (area.inline.start.0, area.inline.end.0),
                    (area.block.start.0, area.block.end.0),
                )
            })
            .collect()
    }

    #[test]
    fn auto_items_flow_around_a_locked_item() {
        let locked = PerAxis::new(
            LinePair::new(line(1), Placement::Auto),
            LinePair::new(line(0), Placement::Auto),
        );
        let areas = place(
            &[
                PerAxis::new(auto(), auto()),
                locked,
                PerAxis::new(auto(), auto()),
                PerAxis::new(auto(), auto()),
            ],
            GridAutoFlow::Row,
        );
        assert_eq!(
            areas,
            vec![
                ((0, 1), (0, 1)),
                ((1, 2), (0, 1)),
                ((2, 3), (0, 1)),
                ((0, 1), (1, 2))
            ]
        );
    }

    #[test]
    fn dense_packing_backfills_holes() {
        let wide = PerAxis::new(LinePair::new(Placement::span(2), Placement::Auto), auto());
        let items = [
            PerAxis::new(auto(), auto()),
            wide,
            PerAxis::new(auto(), auto()),
        ];
        assert_eq!(place(&items, GridAutoFlow::Row)[2], ((0, 1), (1, 2)));
        assert_eq!(place(&items, GridAutoFlow::RowDense)[2], ((0, 1), (1, 2)));
        let items = [wide, wide, PerAxis::new(auto(), auto())];
        assert_eq!(place(&items, GridAutoFlow::Row)[2], ((2, 3), (1, 2)));
        assert_eq!(place(&items, GridAutoFlow::RowDense)[2], ((2, 3), (0, 1)));
    }

    #[test]
    fn column_flow_fills_columns_first() {
        let areas = place(&[PerAxis::new(auto(), auto()); 3], GridAutoFlow::Column);
        assert_eq!(
            areas,
            vec![((0, 1), (0, 1)), ((0, 1), (1, 2)), ((1, 2), (0, 1))]
        );
    }
}
