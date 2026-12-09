// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Read a grid run's track geometry out of its layout.

use super::{AlgorithmNodeId, AlgorithmTree};
use crate::{GridAxis, GridAxisGeometry, GridGeometry};

impl<Context, Source> AlgorithmTree<Context, Source> {
    /// The used track geometry of a grid container node after layout, in
    /// its column and row axes. `None` for any other node.
    pub fn grid_geometry(&self, id: AlgorithmNodeId) -> Option<GridGeometry> {
        let layout = self.grid_layout(id)?;
        Some(GridGeometry {
            columns: axis(&layout.axes.inline),
            rows: axis(&layout.axes.block),
        })
    }
}

fn axis(axis: &GridAxis) -> GridAxisGeometry {
    GridAxisGeometry {
        sizes: axis
            .tracks
            .iter()
            .map(|track| (track.end - track.start).max(0.0))
            .collect(),
        line_names: axis
            .line_names
            .iter()
            .map(|names| {
                names
                    .iter()
                    .map(|name| Box::<str>::from(name.as_ref()))
                    .collect()
            })
            .collect(),
    }
}
