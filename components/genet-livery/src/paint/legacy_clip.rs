// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Legacy `clip` on absolutely positioned boxes (CSS Masking 1, section 6.1).

use std::hash::Hash;

use livery::{
    ComputedValues,
    values::{Display, Position},
};
use paint_list_api::{ClipKind, ClipSpec, LayoutPoint, LayoutRect};

use super::polygon_clip;
use crate::{LiveryLayout, StylePlane, layout::Fragment};

/// The clip a box applies to itself and its descendants: its `clip-path`, or
/// else its legacy `clip` rectangle. `clip` applies to absolutely positioned
/// boxes only, which in CSS 2.1 terms includes fixed ones.
pub(crate) fn own_clip(style: &ComputedValues, fragment: &Fragment) -> Option<ClipSpec> {
    polygon_clip(style, fragment).or_else(|| legacy_clip(style, fragment))
}

/// The legacy clip of a positioned box that paints at its own stacking step
/// without being a stacking context.
pub(crate) fn positioned_clip<Id: Copy + Eq + Hash>(
    styles: &StylePlane<Id>,
    fragments: &LiveryLayout<Id>,
    id: Id,
) -> Option<ClipSpec> {
    let style = styles
        .get(id)
        .filter(|style| style.display != Display::None)?;
    legacy_clip(style, fragments.get(id)?)
}

fn legacy_clip(style: &ComputedValues, fragment: &Fragment) -> Option<ClipSpec> {
    if !matches!(style.position, Position::Absolute | Position::Fixed) {
        return None;
    }
    let (left, top, right, bottom) = style.clip.rect_px(fragment.width, fragment.height)?;
    Some(ClipSpec {
        kind: ClipKind::Rect(LayoutRect::new(
            LayoutPoint::new(fragment.x + left, fragment.y + top),
            LayoutPoint::new(fragment.x + right, fragment.y + bottom),
        )),
    })
}
