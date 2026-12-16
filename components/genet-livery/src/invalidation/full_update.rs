// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

impl<Id: Copy + Eq + Hash> IncrementalStyle<Id> {
    pub(super) fn full_update<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        style_set: &StyleSet,
        device: &Device,
        states: &InteractionStates<Id>,
        stylesheet_invalidated: bool,
        device_invalidated: bool,
    ) -> RestyleStats {
        self.restyled = None;
        self.plane = resolve_styles(dom, style_set, device, states);
        self.initialized = true;
        self.force_full = false;
        self.stylesheet_generation = style_set.generation();
        self.interaction_generation = states.generation();
        self.device = Some(*device);
        let total = self.plane.len();
        self.last_stats = RestyleStats {
            snapshots: self.snapshots.len(),
            hints: usize::from(total > 0),
            restyled_elements: total,
            selector_elements: total,
            total_elements: total,
            full_document: total > 0,
            stylesheet_invalidated,
            device_invalidated,
        };
        self.last_stats
    }
}
