// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Read a grid run's track geometry out of Taffy's detailed result.

use taffy::{DetailedGridTracksInfo, DetailedLayoutInfo};

use super::{AlgorithmNodeId, AlgorithmTree};
use crate::{GridAxisGeometry, GridGeometry};

impl<Context, Source> AlgorithmTree<Context, Source> {
    /// The used track geometry of a grid container node after layout, in
    /// its column and row axes. `None` for any other node.
    pub fn grid_geometry(&self, id: AlgorithmNodeId) -> Option<GridGeometry> {
        let DetailedLayoutInfo::Grid(info) = &self.nodes[id.index()].detailed_info else {
            return None;
        };
        Some(GridGeometry {
            columns: axis(&info.columns),
            rows: axis(&info.rows),
        })
    }
}

fn axis(tracks: &DetailedGridTracksInfo) -> GridAxisGeometry {
    let sizes: Box<[f32]> = tracks
        .positions
        .iter()
        .map(|track| (track.end - track.start).max(0.0))
        .collect();
    let line_names = (0..=sizes.len())
        .map(|line| {
            tracks
                .names_for_line(line)
                .iter()
                .map(|name| Box::<str>::from(name.as_ref()))
                .collect()
        })
        .collect();
    GridAxisGeometry { sizes, line_names }
}
