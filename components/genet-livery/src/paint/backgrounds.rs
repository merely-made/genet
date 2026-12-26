use livery::values::{
    BackgroundAttachment, BackgroundImage, BackgroundSize, BackgroundSizeComponent,
    LengthPercentage, RepeatStyle,
};
use paint_list_api::{ExtendMode, GradientStop, LinearGradientItem, LinearGradientPayload};

use super::*;

pub(super) fn emit_canvas_background<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    list: &mut PaintBuilder<'_>,
) -> Option<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let root = crate::principal_flow::document_element(dom)?;

    let root_style = styles.get(root)?;
    list.root_canvas = styles
        .frame_schemes(root)
        .zip(styles.used_canvas_color(root))
        .map(|((scheme, _), color)| (scheme, resolve_color(&ComputedColor::Absolute(color))));
    if root_style.display == Display::None {
        return None;
    }
    let html_body = crate::principal_flow::html_body(dom, root);
    let (source, source_style) = if has_background(root_style) {
        (root, root_style)
    } else if let Some(body) = html_body {
        let body_style = styles.get(body)?;
        if root_style.contain.is_active()
            || body_style.contain.is_active()
            || !generates_visible_box(body_style)
            || !has_background(body_style)
        {
            return None;
        }
        (body, body_style)
    } else {
        return None;
    };

    let canvas = Fragment {
        x: 0.0,
        y: 0.0,
        width: list.viewport.width.max(0) as f32,
        height: list.viewport.height.max(0) as f32,
    };
    let positioning = fragments
        .get(root)
        .map(|fragment| fragment.physical_rect())
        .unwrap_or(canvas);
    let canvas_rect = bounds(&canvas);
    let positioning = bounds(&positioning);
    let positioning = if source_style.background_attachment == BackgroundAttachment::Fixed {
        canvas_rect
    } else {
        background_box_rect(source_style, positioning, source_style.background_origin)
    };
    let color = resolve_color(&source_style.background_color);
    if color.a > 0.0 {
        debug_assert!(
            list.commands.is_empty(),
            "canvas colour precedes document paint"
        );
        list.commands.edit().push(PaintCmd::DrawRect(RectItem {
            placement: CommonPlacement::new(bounds(&canvas)),
            color,
        }));
        list.has_canvas_color = true;
    }
    emit_background_image_in(list, source_style, positioning, canvas_rect);
    Some(source)
}

fn generates_visible_box(style: &ComputedValues) -> bool {
    !matches!(style.display, Display::None | Display::Contents)
        && style.visibility == Visibility::Visible
}

pub(super) fn has_background(style: &ComputedValues) -> bool {
    !matches!(style.background_image, BackgroundImage::None)
        || resolve_color(&style.background_color).a > 0.0
}

pub(super) fn emit_background(
    list: &mut PaintBuilder<'_>,
    style: &ComputedValues,
    fragment: &Fragment,
) {
    if style.background_clip == BackgroundBox::Text {
        return;
    }
    let color = resolve_color(&style.background_color);
    let radius = border_radius(style, fragment);
    let has_image = !matches!(&style.background_image, BackgroundImage::None);
    if color.a <= 0.0 && !has_image {
        return;
    }
    if !radius.is_zero() {
        list.commands.edit().push(PaintCmd::PushClip(ClipSpec {
            kind: ClipKind::RoundedRect {
                rect: bounds(fragment),
                radius,
                clip_out: false,
            },
        }));
    }
    let painting_rect = background_box_rect(style, bounds(fragment), style.background_clip);
    if style.background_clip != BackgroundBox::BorderBox {
        list.commands.edit().push(PaintCmd::PushClip(ClipSpec {
            kind: ClipKind::Rect(painting_rect),
        }));
    }
    if color.a > 0.0 && !painting_rect.is_empty() {
        list.commands.edit().push(PaintCmd::DrawRect(RectItem {
            placement: CommonPlacement::new(painting_rect),
            color,
        }));
    }
    emit_background_image_in(
        list,
        style,
        if style.background_attachment == BackgroundAttachment::Fixed {
            LayoutRect::new(
                LayoutPoint::zero(),
                LayoutPoint::new(list.viewport.width as f32, list.viewport.height as f32),
            )
        } else {
            background_box_rect(style, bounds(fragment), style.background_origin)
        },
        painting_rect,
    );
    if style.background_clip != BackgroundBox::BorderBox {
        list.commands.edit().push(PaintCmd::PopClip);
    }
    if !radius.is_zero() {
        list.commands.edit().push(PaintCmd::PopClip);
    }
}

fn emit_background_image_in(
    list: &mut PaintBuilder<'_>,
    style: &ComputedValues,
    positioning_rect: LayoutRect,
    painting_rect: LayoutRect,
) {
    match &style.background_image {
        BackgroundImage::None => {},
        BackgroundImage::LinearGradient { from, to } => {
            let em = used_font_size(style);
            let (mut tile_width, mut tile_height) =
                used_gradient_size(style.background_size, positioning_rect.size(), em);
            if tile_width <= 0.0 || tile_height <= 0.0 {
                return;
            }
            if style.background_repeat.x == RepeatStyle::Round {
                tile_width = rounded_tile_size(positioning_rect.width(), tile_width);
            }
            if style.background_repeat.y == RepeatStyle::Round {
                tile_height = rounded_tile_size(positioning_rect.height(), tile_height);
            }
            let offset_x = resolve_length_percentage(
                style.background_position.x,
                positioning_rect.width() - tile_width,
                em,
            );
            let offset_y = resolve_length_percentage(
                style.background_position.y,
                positioning_rect.height() - tile_height,
                em,
            );
            let xs = background_axis_tiles(
                positioning_rect.min.x,
                positioning_rect.width(),
                painting_rect.min.x,
                painting_rect.max.x,
                tile_width,
                offset_x,
                style.background_repeat.x,
            );
            let ys = background_axis_tiles(
                positioning_rect.min.y,
                positioning_rect.height(),
                painting_rect.min.y,
                painting_rect.max.y,
                tile_height,
                offset_y,
                style.background_repeat.y,
            );
            list.commands.edit().push(PaintCmd::PushClip(ClipSpec {
                kind: ClipKind::Rect(painting_rect),
            }));
            for x in xs {
                for &y in &ys {
                    let tile = LayoutRect::new(
                        LayoutPoint::new(x, y),
                        LayoutPoint::new(x + tile_width, y + tile_height),
                    );
                    list.commands
                        .edit()
                        .push(PaintCmd::DrawLinearGradient(LinearGradientItem {
                            placement: CommonPlacement::new(tile),
                            gradient: LinearGradientPayload {
                                start_point: LayoutPoint::new(x + tile_width * 0.5, y),
                                end_point: LayoutPoint::new(x + tile_width * 0.5, y + tile_height),
                                extend_mode: ExtendMode::Clamp,
                                stops: vec![
                                    GradientStop {
                                        offset: 0.0,
                                        color: resolve_color(from),
                                    },
                                    GradientStop {
                                        offset: 1.0,
                                        color: resolve_color(to),
                                    },
                                ],
                            },
                            tile_size: tile.size(),
                            tile_spacing: LayoutSize::zero(),
                        }));
                }
            }
            list.commands.edit().push(PaintCmd::PopClip);
        },
        BackgroundImage::Url(url) => {
            let Some(image_key) = list.image_key_for(url) else {
                return;
            };
            let Some((image_width, image_height)) = list.image_size(image_key) else {
                return;
            };
            let em = used_font_size(style);
            let (mut tile_width, mut tile_height) = used_background_size(
                style.background_size,
                positioning_rect.size(),
                image_width,
                image_height,
                em,
            );
            if tile_width <= 0.0 || tile_height <= 0.0 {
                return;
            }
            if style.background_repeat.x == RepeatStyle::Round {
                tile_width = rounded_tile_size(positioning_rect.width(), tile_width);
            }
            if style.background_repeat.y == RepeatStyle::Round {
                tile_height = rounded_tile_size(positioning_rect.height(), tile_height);
            }
            let offset_x = resolve_length_percentage(
                style.background_position.x,
                positioning_rect.size().width - tile_width,
                em,
            );
            let offset_y = resolve_length_percentage(
                style.background_position.y,
                positioning_rect.size().height - tile_height,
                em,
            );
            let xs = background_axis_tiles(
                positioning_rect.min.x,
                positioning_rect.width(),
                painting_rect.min.x,
                painting_rect.max.x,
                tile_width,
                offset_x,
                style.background_repeat.x,
            );
            let ys = background_axis_tiles(
                positioning_rect.min.y,
                positioning_rect.height(),
                painting_rect.min.y,
                painting_rect.max.y,
                tile_height,
                offset_y,
                style.background_repeat.y,
            );
            list.commands.edit().push(PaintCmd::PushClip(ClipSpec {
                kind: ClipKind::Rect(painting_rect),
            }));
            for x in xs {
                for &y in &ys {
                    let placement = LayoutRect::new(
                        LayoutPoint::new(x, y),
                        LayoutPoint::new(x + tile_width, y + tile_height),
                    );
                    list.commands.edit().push(PaintCmd::DrawImage(ImageItem {
                        placement: CommonPlacement::new(placement),
                        image_key,
                        image_rendering: ImageRendering::Auto,
                        alpha_type: AlphaType::Alpha,
                        color: ColorF::WHITE,
                    }));
                }
            }
            list.commands.edit().push(PaintCmd::PopClip);
        },
    }
}

pub(super) fn background_box_rect(
    style: &ComputedValues,
    border_rect: LayoutRect,
    background_box: BackgroundBox,
) -> LayoutRect {
    if background_box == BackgroundBox::BorderBox {
        return border_rect;
    }
    let em = used_font_size(style);
    let border_left = border_width_px(style.border_left_style, style.border_left_width, em);
    let border_right = border_width_px(style.border_right_style, style.border_right_width, em);
    let border_top = border_width_px(style.border_top_style, style.border_top_width, em);
    let border_bottom = border_width_px(style.border_bottom_style, style.border_bottom_width, em);
    let mut left = border_left;
    let mut right = border_right;
    let mut top = border_top;
    let mut bottom = border_bottom;
    if background_box == BackgroundBox::ContentBox {
        let basis = border_rect.width();
        left += length_percentage_px(style.padding_left.0, em, basis);
        right += length_percentage_px(style.padding_right.0, em, basis);
        top += length_percentage_px(style.padding_top.0, em, basis);
        bottom += length_percentage_px(style.padding_bottom.0, em, basis);
    }
    inset_rect(border_rect, left, top, right, bottom)
}

pub(super) fn inset_rect(
    rect: LayoutRect,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
) -> LayoutRect {
    let min = LayoutPoint::new(rect.min.x + left.max(0.0), rect.min.y + top.max(0.0));
    let max = LayoutPoint::new(
        (rect.max.x - right.max(0.0)).max(min.x),
        (rect.max.y - bottom.max(0.0)).max(min.y),
    );
    LayoutRect::new(min, max)
}

fn used_background_size(
    size: BackgroundSize,
    area: LayoutSize,
    intrinsic_width: f32,
    intrinsic_height: f32,
    em: f32,
) -> (f32, f32) {
    let intrinsic_width = intrinsic_width.max(f32::EPSILON);
    let intrinsic_height = intrinsic_height.max(f32::EPSILON);
    match size {
        BackgroundSize::Cover | BackgroundSize::Contain => {
            let x = area.width / intrinsic_width;
            let y = area.height / intrinsic_height;
            let scale = if size == BackgroundSize::Cover {
                x.max(y)
            } else {
                x.min(y)
            };
            (intrinsic_width * scale, intrinsic_height * scale)
        },
        BackgroundSize::Explicit { width, height } => {
            let width = used_background_size_component(width, area.width, em);
            let height = used_background_size_component(height, area.height, em);
            match (width, height) {
                (Some(width), Some(height)) => (width, height),
                (Some(width), None) => (width, intrinsic_height * width / intrinsic_width),
                (None, Some(height)) => (intrinsic_width * height / intrinsic_height, height),
                (None, None) => (intrinsic_width, intrinsic_height),
            }
        },
    }
}

fn used_gradient_size(size: BackgroundSize, area: LayoutSize, em: f32) -> (f32, f32) {
    match size {
        BackgroundSize::Cover | BackgroundSize::Contain => (area.width, area.height),
        BackgroundSize::Explicit { width, height } => (
            used_background_size_component(width, area.width, em).unwrap_or(area.width),
            used_background_size_component(height, area.height, em).unwrap_or(area.height),
        ),
    }
}

fn used_background_size_component(
    component: BackgroundSizeComponent,
    basis: f32,
    em: f32,
) -> Option<f32> {
    match component {
        BackgroundSizeComponent::Auto => None,
        BackgroundSizeComponent::Value(value) => {
            Some(resolve_length_percentage(value, basis, em).max(0.0))
        },
    }
}

fn rounded_tile_size(area: f32, tile: f32) -> f32 {
    let count = (area / tile).round().max(1.0);
    area / count
}

fn background_axis_tiles(
    positioning_min: f32,
    positioning_size: f32,
    painting_min: f32,
    painting_max: f32,
    tile: f32,
    offset: f32,
    repeat: RepeatStyle,
) -> Vec<f32> {
    let positioned = positioning_min + offset;
    match repeat {
        RepeatStyle::NoRepeat => vec![positioned],
        RepeatStyle::Repeat | RepeatStyle::Round => {
            let first = tile_origin(positioned, painting_min, tile, true);
            let count = tile_count(first, painting_max, tile, true);
            (0..count)
                .map(|index| first + index as f32 * tile)
                .collect()
        },
        RepeatStyle::Space => {
            let count = (positioning_size / tile).floor() as usize;
            if count < 2 {
                return vec![positioned];
            }
            let spacing = (positioning_size - count as f32 * tile) / (count - 1) as f32;
            (0..count)
                .map(|index| positioning_min + index as f32 * (tile + spacing))
                .collect()
        },
    }
}

fn resolve_length_percentage(value: LengthPercentage, basis: f32, em: f32) -> f32 {
    value.to_px(em, 16.0, basis)
}

fn tile_origin(origin: f32, painting_min: f32, tile: f32, repeated: bool) -> f32 {
    if repeated && tile > 0.0 {
        origin - ((origin - painting_min) / tile).ceil() * tile
    } else {
        origin
    }
}

fn tile_count(first: f32, max: f32, tile: f32, repeated: bool) -> usize {
    if !repeated || tile <= 0.0 {
        return 1;
    }
    ((max - first) / tile).ceil().max(0.0) as usize
}
