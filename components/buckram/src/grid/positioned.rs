// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// Ported from Taffy's grid module (MIT, Copyright (c) 2018 Visly Inc.,
// Copyright (c) 2026 Taffy Authors); see LICENSE-TAFFY.
// SPDX-License-Identifier: MPL-2.0 AND MIT

//! The grid area of an absolutely positioned box whose containing block is
//! a laid-out grid (CSS Grid 2 §9.1).

use css_flow::LogicalAxis;

use super::input::GridPlacement;
use super::layout::GridLayout;
use super::lines::{LinePair, PerAxis};

/// A grid area in the container's axes, from its border-box start edges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionedArea {
    pub area: PerAxis<LinePair<f32>>,
    /// Edges that fell back to the padding edge.
    pub auto: PerAxis<LinePair<bool>>,
}

impl GridLayout {
    /// Resolve `placement` against the final grid. A line outside the grid,
    /// or `auto`, is the padding edge.
    pub fn positioned_area(&self, placement: &PerAxis<LinePair<GridPlacement>>) -> PositionedArea {
        let axis_area = |axis: LogicalAxis| {
            let geometry = self.axes.get(axis);
            let lines = self
                .names
                .resolve(axis, placement.get(axis))
                .positioned_lines()
                .map(|line| {
                    line.and_then(|line| line.track_vec_index(geometry.counts))
                        .map(|at| at / 2)
                });
            let tracks = &geometry.tracks;
            let padding = self.padding_box.copied(axis);
            // As a start edge a line is where the track after it starts; as
            // an end edge, where the track before it ends.
            let start = lines.start.and_then(|line| match tracks.get(line) {
                Some(track) => Some(track.start),
                None => Some(tracks.last().map_or(geometry.origin, |track| track.end)),
            });
            let end = lines.end.and_then(|line| match line.checked_sub(1) {
                Some(before) => tracks.get(before).map(|track| track.end),
                None => Some(tracks.first().map_or(geometry.origin, |track| track.start)),
            });
            (
                LinePair::new(start.unwrap_or(padding.start), end.unwrap_or(padding.end)),
                LinePair::new(start.is_none(), end.is_none()),
            )
        };
        let (inline, inline_auto) = axis_area(LogicalAxis::Inline);
        let (block, block_auto) = axis_area(LogicalAxis::Block);
        PositionedArea {
            area: PerAxis::new(inline, block),
            auto: PerAxis::new(inline_auto, block_auto),
        }
    }
}
