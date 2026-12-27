use livery::ComputedValues;
use livery::values::Radius;
use paint_list_api::{
    BorderRadius, ClipKind, ClipSpec, LayoutPoint, LayoutRect, LayoutSize, PaintCmd,
};

use super::backgrounds::{path_data, rounded};
use super::{Fragment, PaintBuilder, bounds, used_font_size};
use crate::layout::length_percentage_px;

/// The used radii of a box.
pub(crate) fn border_radius(style: &ComputedValues, fragment: &Fragment) -> BorderRadius {
    let corners = [
        style.border_top_left_radius,
        style.border_top_right_radius,
        style.border_bottom_right_radius,
        style.border_bottom_left_radius,
    ];
    if corners == [Radius::ZERO; 4] {
        return BorderRadius::zero();
    }
    let em = used_font_size(style);
    let [width, height] = [fragment.width, fragment.height];
    let corners = corners.map(|corner| {
        rounded_or_sharp(
            length_percentage_px(corner.horizontal, em, width),
            length_percentage_px(corner.vertical, em, height),
        )
    });
    fitting(corners, LayoutSize::new(width, height))
}

/// All corners shrink together until those of each side fit it.
pub(super) fn fitting(corners: [LayoutSize; 4], size: LayoutSize) -> BorderRadius {
    let [top_left, top_right, bottom_right, bottom_left] = corners;
    let LayoutSize { width, height, .. } = size;
    let share = [
        width / (top_left.width + top_right.width),
        width / (bottom_left.width + bottom_right.width),
        height / (top_left.height + bottom_left.height),
        height / (top_right.height + bottom_right.height),
    ]
    .into_iter()
    .filter(|share| share.is_finite())
    .fold(1.0, f32::min);
    let fitting = |corner: LayoutSize| corner * share;
    BorderRadius {
        top_left: fitting(top_left),
        top_right: fitting(top_right),
        bottom_right: fitting(bottom_right),
        bottom_left: fitting(bottom_left),
    }
}

fn rounded_or_sharp(width: f32, height: f32) -> LayoutSize {
    if width > 0.0 && height > 0.0 {
        LayoutSize::new(width, height)
    } else {
        LayoutSize::zero()
    }
}

/// The corners of an area inside a box whose edge runs along with the rounded edge of the box.
pub(super) fn radius_inside(
    radius: BorderRadius,
    border_box: LayoutRect,
    area: LayoutRect,
) -> BorderRadius {
    let left = area.min.x - border_box.min.x;
    let right = border_box.max.x - area.max.x;
    let top = area.min.y - border_box.min.y;
    let bottom = border_box.max.y - area.max.y;
    let inner =
        |radius: LayoutSize, x: f32, y: f32| rounded_or_sharp(radius.width - x, radius.height - y);
    BorderRadius {
        top_left: inner(radius.top_left, left, top),
        top_right: inner(radius.top_right, right, top),
        bottom_right: inner(radius.bottom_right, right, bottom),
        bottom_left: inner(radius.bottom_left, left, bottom),
    }
}

/// The clip of an area as the renderers take it.
pub(super) fn rounded_clip(rect: LayoutRect, radius: BorderRadius) -> ClipSpec {
    drawn_clip(ClipSpec {
        kind: along_corners(rect, radius),
    })
}

/// The renderers know only circular corners, so any others are sent as a path.
pub(super) fn drawn_clip(clip: ClipSpec) -> ClipSpec {
    match clip.kind {
        ClipKind::RoundedRect { rect, radius, .. } if !is_circular(&radius) => ClipSpec {
            kind: ClipKind::Path(path_data(&rounded(rect, radius))),
        },
        _ => clip,
    }
}

pub(super) fn is_circular(radius: &BorderRadius) -> bool {
    [
        radius.top_left,
        radius.top_right,
        radius.bottom_right,
        radius.bottom_left,
    ]
    .iter()
    .all(|corner| (corner.width - corner.height).abs() < 0.01)
}

/// Clips to the padding edge of a box, along its rounded corners.
pub(super) fn clip_to_padding(
    style: &ComputedValues,
    fragment: &Fragment,
    area: LayoutRect,
) -> ClipSpec {
    let border_box = bounds(fragment);
    let radius = radius_inside(border_radius(style, fragment), border_box, area);
    ClipSpec {
        kind: along_corners(area, radius),
    }
}

fn along_corners(rect: LayoutRect, radius: BorderRadius) -> ClipKind {
    if radius.is_zero() {
        return ClipKind::Rect(rect);
    }
    ClipKind::RoundedRect {
        rect,
        radius,
        clip_out: false,
    }
}

/// Whether a point that lies in a box also lies within its rounded corners.
pub(crate) fn holds(area: LayoutRect, radius: &BorderRadius, point: LayoutPoint) -> bool {
    let [left, top] = [point.x - area.min.x, point.y - area.min.y];
    let [right, bottom] = [area.max.x - point.x, area.max.y - point.y];
    let within = |corner: LayoutSize, x: f32, y: f32| {
        x >= corner.width
            || y >= corner.height
            || (1.0 - x / corner.width).powi(2) + (1.0 - y / corner.height).powi(2) <= 1.0
    };
    within(radius.top_left, left, top)
        && within(radius.top_right, right, top)
        && within(radius.bottom_right, right, bottom)
        && within(radius.bottom_left, left, bottom)
}

impl PaintBuilder<'_> {
    /// Draws the content of a picture, a canvas or a frame inside the rounded corners of its box.
    pub(super) fn inside_corners(
        &mut self,
        style: &ComputedValues,
        fragment: &Fragment,
        content: LayoutRect,
        draw: impl FnOnce(&mut Self),
    ) {
        let fragment = &self.pixels().snapped(fragment);
        let content = self.pixels().rect(content);
        let radius = radius_inside(border_radius(style, fragment), bounds(fragment), content);
        if radius.is_zero() {
            return draw(self);
        }
        let clip = rounded_clip(content, radius);
        self.commands.edit().push(PaintCmd::PushClip(clip));
        draw(self);
        self.commands.edit().push(PaintCmd::PopClip);
    }
}
