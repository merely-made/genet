//! The shadows of boxes.
use kurbo::BezPath;
use livery::values::LengthPercentage;
use paint_list_api::{LayoutVector2D, ShadowItem};

use super::backgrounds::rounded;
use super::corners::{fitting, is_circular, rounded_clip};
use super::*;
use crate::text::{Blur, REACH};

pub(super) fn emit_shadow(
    list: &mut PaintBuilder<'_>,
    style: &ComputedValues,
    fragment: &Fragment,
    clip_mode: BoxShadowClipMode,
) {
    let inset = clip_mode == BoxShadowClipMode::Inset;
    let shadows = || style.box_shadow.items().iter();
    if !shadows().any(|shadow| shadow.inset == inset) {
        return;
    }

    let em = used_font_size(style);
    let length = |value: LengthPercentage| value.to_px(em, 16.0, 0.0);
    let mut box_bounds = bounds(fragment);
    let mut radii = border_radius(style, fragment);
    if inset {
        let padding = background_box_rect(style, box_bounds, BackgroundBox::PaddingBox);
        radii = radius_inside(radii, box_bounds, padding);
        box_bounds = padding;
    }
    for shadow in shadows().rev().filter(|shadow| shadow.inset == inset) {
        let item = ShadowItem {
            placement: CommonPlacement::new(box_bounds),
            box_bounds,
            offset: LayoutVector2D::new(length(shadow.offset_x), length(shadow.offset_y)),
            color: resolve_color(shadow.color()),
            blur_radius: length(shadow.blur()).max(0.0),
            spread_radius: length(shadow.spread()),
            border_radius: radii,
            clip_mode,
        };
        let cast = Cast::of(&item);
        if item.blur_radius <= 0.0 || is_even(&radii) || cast.rect.is_empty() {
            list.commands.edit().push(PaintCmd::DrawShadow(item));
        } else if let Some(pieces) = cast.pieces(&item, list.dots_per_pixel) {
            draw_pieces(list, &item, &pieces);
        } else {
            draw_picture(list, &item, &cast);
        }
    }
}

/// The renderer blurs only shadows whose corners are all equally round.
fn is_even(radius: &BorderRadius) -> bool {
    let first = radius.top_left.width;
    let rest = [radius.top_right, radius.bottom_right, radius.bottom_left];
    is_circular(radius) && rest.iter().all(|corner| is_close(corner.width, first))
}

fn is_close(one: f32, other: f32) -> bool {
    (one - other).abs() < 0.01
}

/// What casts a shadow, or the hole that is left inside one: the box, moved and grown.
struct Cast {
    rect: LayoutRect,
    grown: f32,
    reach: f32,
}

/// An area, and how round the corners in it are.
type Piece = (LayoutRect, f32);

impl Cast {
    fn of(item: &ShadowItem) -> Self {
        let inset = item.clip_mode == BoxShadowClipMode::Inset;
        let grown = item.spread_radius * if inset { -1.0 } else { 1.0 };
        Self {
            rect: item.box_bounds.translate(item.offset).inflate(grown, grown),
            grown,
            reach: item.blur_radius * 0.5 * REACH,
        }
    }

    /// Everything the shadow can reach.
    fn halo(&self, item: &ShadowItem) -> LayoutRect {
        let reach = self.reach + 1.0;
        self.rect.union(&item.box_bounds).inflate(reach, reach)
    }

    /// Parts of the shadow with one kind of corner in each. Where they meet, the blur of no
    /// corner may be seen any more.
    fn pieces(&self, item: &ShadowItem, dots: f32) -> Option<Vec<Piece>> {
        let radius = &item.border_radius;
        let [top_left, top_right, bottom_right, bottom_left] = [
            radius.top_left.width,
            radius.top_right.width,
            radius.bottom_right.width,
            radius.bottom_left.width,
        ];
        let around = item.box_bounds;
        let largest = top_left.max(top_right).max(bottom_right).max(bottom_left);
        if !is_circular(radius) || largest * 2.0 > around.width().min(around.height()) {
            return None;
        }
        let taken = |corner: f32| {
            let grown = if corner > 0.0 {
                corner + self.grown
            } else {
                0.0
            };
            grown.max(0.0) + self.reach
        };
        let between = |sides: [f32; 2], cast: [f32; 2], before: f32, after: f32| {
            let from = (sides[0] + before).max(cast[0] + taken(before));
            let to = (sides[1] - after).min(cast[1] - taken(after));
            let middle = ((from + to) * 0.5 * dots).round() / dots;
            (from <= middle && middle <= to).then_some(middle)
        };
        let halo = self.halo(item);
        let x = || {
            between(
                [around.min.x, around.max.x],
                [self.rect.min.x, self.rect.max.x],
                top_left.max(bottom_left),
                top_right.max(bottom_right),
            )
        };
        let y = || {
            between(
                [around.min.y, around.max.y],
                [self.rect.min.y, self.rect.max.y],
                top_left.max(top_right),
                bottom_left.max(bottom_right),
            )
        };
        let LayoutRect { min, max } = halo;
        let area = |left, top, right, bottom| {
            LayoutRect::new(LayoutPoint::new(left, top), LayoutPoint::new(right, bottom))
        };
        if is_close(top_left, top_right) && is_close(bottom_left, bottom_right) {
            let y = y()?;
            return Some(vec![
                (area(min.x, min.y, max.x, y), top_left),
                (area(min.x, y, max.x, max.y), bottom_left),
            ]);
        }
        let x = x()?;
        if is_close(top_left, bottom_left) && is_close(top_right, bottom_right) {
            return Some(vec![
                (area(min.x, min.y, x, max.y), top_left),
                (area(x, min.y, max.x, max.y), top_right),
            ]);
        }
        let y = y()?;
        Some(vec![
            (area(min.x, min.y, x, y), top_left),
            (area(x, min.y, max.x, y), top_right),
            (area(x, y, max.x, max.y), bottom_right),
            (area(min.x, y, x, max.y), bottom_left),
        ])
    }

    fn corners(&self, item: &ShadowItem) -> BorderRadius {
        let grown = |radius: f32| {
            if radius < self.grown {
                radius + self.grown * (1.0 + (radius / self.grown - 1.0).powi(3))
            } else {
                (radius + self.grown).max(0.0)
            }
        };
        let radius = &item.border_radius;
        let corners = [
            radius.top_left,
            radius.top_right,
            radius.bottom_right,
            radius.bottom_left,
        ];
        fitting(
            corners.map(|corner| LayoutSize::new(grown(corner.width), grown(corner.height))),
            self.rect.size(),
        )
    }
}

fn draw_pieces(list: &mut PaintBuilder<'_>, item: &ShadowItem, pieces: &[Piece]) {
    for (area, radius) in pieces {
        let corner = LayoutSize::splat(*radius);
        let border_radius = BorderRadius {
            top_left: corner,
            top_right: corner,
            bottom_right: corner,
            bottom_left: corner,
        };
        list.commands.edit().extend([
            PaintCmd::PushClip(ClipSpec {
                kind: ClipKind::Rect(*area),
            }),
            PaintCmd::DrawShadow(ShadowItem {
                border_radius,
                ..item.clone()
            }),
            PaintCmd::PopClip,
        ]);
    }
}

fn draw_picture(list: &mut PaintBuilder<'_>, item: &ShadowItem, cast: &Cast) {
    let inset = item.clip_mode == BoxShadowClipMode::Inset;
    let (around, radius) = (item.box_bounds, item.border_radius);
    let corners = cast.corners(item);
    let halo = cast.halo(item);
    let start = cast.rect.min;
    let blur = Blur {
        deviation: item.blur_radius * 0.5,
        color: item.color,
        dots: list.dots_per_pixel,
    };
    let from_start = |point: LayoutPoint| [point.x - start.x, point.y - start.y];
    let mut key: Vec<_> = from_start(cast.rect.max).into();
    if inset {
        key.extend(from_start(halo.min).into_iter().chain(from_start(halo.max)));
    }
    let sizes = [
        corners.top_left,
        corners.top_right,
        corners.bottom_right,
        corners.bottom_left,
    ];
    key.extend(sizes.iter().flat_map(|size| [size.width, size.height]));
    let shape = || {
        let cast = rounded(cast.rect, corners);
        if inset { hole_in(halo, &cast) } else { cast }
    };
    let Some(shade) = list.letters.shade_of_box(&key, shape, start, blur) else {
        return;
    };
    let picture = shade.drawn_at(start);
    let clip = if inset {
        rounded_clip(around, radius)
    } else {
        let outside = halo.union(&picture.placement.bounds);
        ClipSpec {
            kind: ClipKind::Path(backgrounds::path_data(&hole_in(
                outside,
                &rounded(around, radius),
            ))),
        }
    };
    list.commands.edit().extend([
        PaintCmd::PushClip(clip),
        PaintCmd::DrawImage(picture),
        PaintCmd::PopClip,
    ]);
    let resource = shade.into_picture();
    list.shades.insert(resource.key.1, resource);
}

fn hole_in(area: LayoutRect, hole: &BezPath) -> BezPath {
    let mut shape = rounded(area, BorderRadius::zero());
    shape.extend(hole.reverse_subpaths());
    shape
}
