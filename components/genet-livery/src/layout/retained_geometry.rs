// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Record flow-relative geometry without changing the physical rectangle.
pub(super) fn fragment_for_box<Id>(
    boxes: &GeneratedBoxTree<Id>,
    box_id: BoxId,
    physical: Fragment,
    relative: Fragment,
    containing: Fragment,
) -> TreeFragment
where
    Id: Copy + Eq + Hash,
{
    let flow = boxes[box_id].flow;
    if flow.is_horizontal() {
        TreeFragment::from_horizontal_physical(box_id, physical)
    } else {
        let logical = flow.logical_rect(
            relative,
            PhysicalSize {
                width: containing.width,
                height: containing.height,
            },
        );
        TreeFragment::from_physical_with_logical(box_id, physical, logical, flow)
    }
}
