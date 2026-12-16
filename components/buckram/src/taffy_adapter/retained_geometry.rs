// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

impl<Context, Source> AlgorithmTree<Context, Source> {
    pub fn layout(&self, id: AlgorithmNodeId) -> AlgorithmLayout {
        let layout = self.nodes[id.index()].final_layout;
        AlgorithmLayout {
            x: layout.location.x,
            y: layout.location.y,
            width: layout.size.width,
            height: layout.size.height,
        }
    }

    /// Physical margins after the formatting algorithm resolved `auto`,
    /// percentage bases and overconstraint, before any paint transform.
    pub fn used_margins(&self, id: AlgorithmNodeId) -> PhysicalSides<f32> {
        let margin = self.nodes[id.index()].final_layout.margin;
        PhysicalSides {
            top: margin.top,
            right: margin.right,
            bottom: margin.bottom,
            left: margin.left,
        }
    }
}
