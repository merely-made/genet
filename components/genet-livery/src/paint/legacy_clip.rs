use std::hash::Hash;

use livery::{
    ComputedValues,
    values::{Display, Position},
};
use paint_list_api::{ClipKind, ClipSpec, LayoutPoint, LayoutRect};

use super::polygon_clip;
use crate::{LiveryLayout, StylePlane, layout::Fragment};

pub(crate) fn own_clip(style: &ComputedValues, fragment: &Fragment) -> Option<ClipSpec> {
    polygon_clip(style, fragment).or_else(|| legacy_clip(style, fragment))
}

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
