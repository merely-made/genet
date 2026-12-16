// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Fragment {
    /// Attach formatting-context baseline outputs before the fragment enters
    /// the tree. The values remain logical offsets and are not derived from
    /// the physical rectangle.
    pub fn with_baselines(mut self, baselines: Baselines) -> Self {
        debug_assert!(Baselines::new(baselines.first, baselines.last).is_some());
        self.baselines = baselines;
        self
    }

    pub fn with_used_margins(mut self, margins: PhysicalSides<f32>) -> Self {
        self.used_margins = Some(margins);
        self
    }

    /// Present for fragments with a direct formatting placement. An inline
    /// line slice instead resolves its existing decoration edges.
    pub fn used_margins(&self) -> Option<PhysicalSides<f32>> {
        self.used_margins
    }
}
