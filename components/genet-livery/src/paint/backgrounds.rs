use livery::values::{
    BackgroundAttachment, BackgroundClip, BackgroundRepeat, BackgroundSize,
    BackgroundSizeComponent, Image, LogicalSide, PhysicalSide, RepeatStyle,
};
use paint_list_api::RepeatingImageItem;

use super::*;

mod gradients;
mod shapes;

pub(crate) use shapes::affine;
pub(super) use shapes::{letters, shape_of};

const MOST_SINGLE_TILES: usize = 64;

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
    for index in (0..source_style.background_image.items().len()).rev() {
        emit_layer(list, source_style, index, positioning, canvas_rect);
    }
    Some(source)
}

fn generates_visible_box(style: &ComputedValues) -> bool {
    !matches!(style.display, Display::None | Display::Contents)
        && style.visibility == Visibility::Visible
}

pub(super) fn has_background(style: &ComputedValues) -> bool {
    resolve_color(&style.background_color).a > 0.0
        || !style.background_image.items().iter().all(Image::is_none)
}

pub(super) fn emit_background(
    list: &mut PaintBuilder<'_>,
    style: &ComputedValues,
    fragment: &Fragment,
    letters: Option<&PathData>,
) {
    if !has_background(style) {
        return;
    }
    let color = resolve_color(&style.background_color);
    let layers = style.background_image.items().len();
    let clip_of = |index: usize| *style.background_clip.cycled(index);
    let mut above = layers;
    while above > 0 {
        let clip = clip_of(above - 1);
        let first = (0..above)
            .rev()
            .take_while(|index| clip_of(*index) == clip)
            .last()
            .unwrap_or(0);
        let shows_color = above == layers && color.a > 0.0;
        let shows_image = !style.background_image.items()[first..above]
            .iter()
            .all(Image::is_none);
        if shows_color || shows_image {
            clipped(list, style, fragment, clip, letters, |list, area| {
                if shows_color {
                    list.commands.edit().push(PaintCmd::DrawRect(RectItem {
                        placement: CommonPlacement::new(area),
                        color,
                    }));
                }
                for index in (first..above).rev() {
                    emit_layer(list, style, index, bounds(fragment), area);
                }
            });
        }
        above = first;
    }
}

fn clipped(
    list: &mut PaintBuilder<'_>,
    style: &ComputedValues,
    fragment: &Fragment,
    clip: BackgroundClip,
    letters: Option<&PathData>,
    paint: impl FnOnce(&mut PaintBuilder<'_>, LayoutRect),
) {
    let edge = match clip {
        BackgroundClip::Box(edge) => edge,
        _ => BackgroundBox::BorderBox,
    };
    let border_box = bounds(fragment);
    let area = background_box_rect(style, border_box, edge);
    if area.is_empty() {
        return;
    }
    let radius = radius_inside(border_radius(style, fragment), border_box, area);
    let mut clips = Vec::new();
    if !radius.is_zero() {
        clips.push(ClipKind::RoundedRect {
            rect: area,
            radius,
            clip_out: false,
        });
    } else if edge != BackgroundBox::BorderBox {
        clips.push(ClipKind::Rect(area));
    }
    if !matches!(clip, BackgroundClip::Box(_)) {
        let mut shape = PathData::default();
        if clip.shows_border_area() {
            shape = shapes::border_area(style, fragment);
        }
        if clip.shows_text()
            && let Some(letters) = letters
        {
            shape.commands.extend_from_slice(&letters.commands);
        }
        if shape.commands.is_empty() {
            return;
        }
        clips.push(ClipKind::Path(shape));
    }
    let count = clips.len();
    let opened = clips.into_iter();
    list.commands
        .edit()
        .extend(opened.map(|kind| PaintCmd::PushClip(ClipSpec { kind })));
    paint(list, area);
    list.commands
        .edit()
        .extend(std::iter::repeat_n(PaintCmd::PopClip, count));
}

enum Source<'a> {
    Picture(ImageKey),
    Vector(std::sync::Arc<dyn crate::VectorImage>),
    Gradient(&'a livery::values::Gradient),
}

struct Tiles {
    x: AxisTiles,
    y: AxisTiles,
    size: LayoutSize,
}

#[derive(Clone, Copy)]
struct AxisTiles {
    first: f32,
    period: f32,
    count: usize,
}

impl Tiles {
    fn count(&self) -> usize {
        self.x.count.saturating_mul(self.y.count)
    }

    fn touch(&self) -> bool {
        let close = |axis: AxisTiles, tile: f32| axis.count == 1 || axis.period == tile;
        close(self.x, self.size.width) && close(self.y, self.size.height)
    }

    fn places(&self) -> impl Iterator<Item = LayoutRect> + '_ {
        let along = |axis: AxisTiles| {
            (0..axis.count).map(move |index| axis.first + index as f32 * axis.period)
        };
        along(self.x).flat_map(move |x| {
            along(self.y)
                .map(move |y| LayoutRect::from_origin_and_size(LayoutPoint::new(x, y), self.size))
        })
    }

    fn surface(&self) -> LayoutRect {
        LayoutRect::from_origin_and_size(
            LayoutPoint::new(self.x.first, self.y.first),
            LayoutSize::new(
                self.size.width * self.x.count as f32,
                self.size.height * self.y.count as f32,
            ),
        )
    }

    fn joined_across(mut self) -> Self {
        if self.x.period == self.size.width {
            self.size.width *= self.x.count as f32;
            self.x.count = 1;
        }
        self
    }

    fn joined_down(mut self) -> Self {
        if self.y.period == self.size.height {
            self.size.height *= self.y.count as f32;
            self.y.count = 1;
        }
        self
    }
}

fn emit_layer(
    list: &mut PaintBuilder<'_>,
    style: &ComputedValues,
    index: usize,
    border_box: LayoutRect,
    painting: LayoutRect,
) {
    let (image, density) = style.background_image.items()[index].chosen(list.dots_per_pixel);
    let positioning = if *style.background_attachment.cycled(index) == BackgroundAttachment::Fixed {
        LayoutRect::from_size(LayoutSize::new(
            list.viewport.width as f32,
            list.viewport.height as f32,
        ))
    } else {
        background_box_rect(style, border_box, *style.background_origin.cycled(index))
    };
    let em = used_font_size(style);
    let size = *style.background_size.cycled(index);
    let (source, natural) = match image {
        Image::None | Image::Set(_) => return,
        Image::Gradient(gradient) => (Source::Gradient(gradient), None),
        Image::Url(url) => match list.replaced_for(url) {
            None => return,
            Some(ReplacedSource::Vector(vector)) => {
                let natural = vector.intrinsic_size();
                (Source::Vector(vector), Some(natural))
            },
            Some(ReplacedSource::Raster(key)) => {
                let natural = list.image_size(key);
                (Source::Picture(key), natural)
            },
        },
    };
    let (width, height) = match natural {
        Some((width, height)) => used_background_size(
            size,
            positioning.size(),
            width / density,
            height / density,
            em,
        ),
        None => used_gradient_size(size, positioning.size(), em),
    };
    if !(width > 0.0 && height > 0.0 && width.is_finite() && height.is_finite()) {
        return;
    }
    let repeat = *style.background_repeat.cycled(index);
    let tile = rounded_tile(
        size,
        repeat,
        positioning.size(),
        LayoutSize::new(width, height),
        natural.is_some(),
    );
    let starts_at = |side: PhysicalSide| {
        [LogicalSide::InlineStart, LogicalSide::BlockStart]
            .iter()
            .any(|start| start.to_physical(style.writing_mode, style.direction) == side)
    };
    let offset_x = style.background_position_x.cycled(index).to_px(
        em,
        positioning.width() - tile.width,
        starts_at(PhysicalSide::Right),
    );
    let offset_y = style.background_position_y.cycled(index).to_px(
        em,
        positioning.height() - tile.height,
        starts_at(PhysicalSide::Bottom),
    );
    let tiles = Tiles {
        x: axis_tiles(
            (positioning.min.x, positioning.max.x),
            (painting.min.x, painting.max.x),
            tile.width,
            offset_x,
            repeat.x,
        ),
        y: axis_tiles(
            (positioning.min.y, positioning.max.y),
            (painting.min.y, painting.max.y),
            tile.height,
            offset_y,
            repeat.y,
        ),
        size: tile,
    };
    if tiles.count() == 0 {
        return;
    }
    list.commands.edit().push(PaintCmd::PushClip(ClipSpec {
        kind: ClipKind::Rect(painting),
    }));
    match source {
        Source::Gradient(gradient) => gradients::emit(list, gradient, em, tiles),
        Source::Vector(vector) => {
            for place in tiles.places() {
                list.commands.edit().extend(vector.paint(place));
            }
        },
        Source::Picture(key) if tiles.count() > MOST_SINGLE_TILES && tiles.touch() => {
            repeat_picture(list, key, &tiles);
        },
        Source::Picture(key) => {
            let pictures = tiles.places().map(|place| {
                PaintCmd::DrawImage(ImageItem {
                    placement: CommonPlacement::new(place),
                    image_key: key,
                    image_rendering: ImageRendering::Auto,
                    alpha_type: AlphaType::Alpha,
                    color: ColorF::WHITE,
                })
            });
            list.commands.edit().extend(pictures);
        },
    }
    list.commands.edit().push(PaintCmd::PopClip);
}

fn repeat_picture(list: &mut PaintBuilder<'_>, key: ImageKey, tiles: &Tiles) {
    list.commands
        .edit()
        .push(PaintCmd::DrawRepeatingImage(RepeatingImageItem {
            placement: CommonPlacement::new(tiles.surface()),
            image_key: key,
            stretch_size: tiles.size,
            tile_spacing: LayoutSize::zero(),
            image_rendering: ImageRendering::Auto,
            alpha_type: AlphaType::Alpha,
            color: ColorF::WHITE,
        }));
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

pub(super) fn radius_inside(
    radius: BorderRadius,
    border_box: LayoutRect,
    area: LayoutRect,
) -> BorderRadius {
    let left = area.min.x - border_box.min.x;
    let right = border_box.max.x - area.max.x;
    let top = area.min.y - border_box.min.y;
    let bottom = border_box.max.y - area.max.y;
    let inner = |radius: LayoutSize, x: f32, y: f32| {
        LayoutSize::new((radius.width - x).max(0.0), (radius.height - y).max(0.0))
    };
    BorderRadius {
        top_left: inner(radius.top_left, left, top),
        top_right: inner(radius.top_right, right, top),
        bottom_right: inner(radius.bottom_right, right, bottom),
        bottom_left: inner(radius.bottom_left, left, bottom),
    }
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
            let width = width.used(em, area.width);
            let height = height.used(em, area.height);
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
            width.used(em, area.width).unwrap_or(area.width),
            height.used(em, area.height).unwrap_or(area.height),
        ),
    }
}

fn rounded_tile_size(area: f32, tile: f32) -> f32 {
    let count = (area / tile).round().max(1.0);
    area / count
}

fn rounded_tile(
    size: BackgroundSize,
    repeat: BackgroundRepeat,
    area: LayoutSize,
    tile: LayoutSize,
    keeps_ratio: bool,
) -> LayoutSize {
    let [rounds_x, rounds_y] = [repeat.x, repeat.y].map(|repeat| repeat == RepeatStyle::Round);
    let [auto_width, auto_height] = match size {
        BackgroundSize::Explicit { width, height } => {
            [width, height].map(|size| keeps_ratio && size == BackgroundSizeComponent::Auto)
        },
        BackgroundSize::Cover | BackgroundSize::Contain => [false; 2],
    };
    let width = if rounds_x {
        rounded_tile_size(area.width, tile.width)
    } else {
        tile.width
    };
    let height = if rounds_y {
        rounded_tile_size(area.height, tile.height)
    } else {
        tile.height
    };
    LayoutSize::new(
        if rounds_y && !rounds_x && auto_width {
            tile.width * height / tile.height
        } else {
            width
        },
        if rounds_x && !rounds_y && auto_height {
            tile.height * width / tile.width
        } else {
            height
        },
    )
}

fn axis_tiles(
    (area_start, area_end): (f32, f32),
    (painting_start, painting_end): (f32, f32),
    tile: f32,
    offset: f32,
    repeat: RepeatStyle,
) -> AxisTiles {
    let area = area_end - area_start;
    let once = AxisTiles {
        first: area_start + offset,
        period: tile,
        count: 1,
    };
    let (start, period) = match repeat {
        RepeatStyle::NoRepeat => return once,
        RepeatStyle::Repeat | RepeatStyle::Round => (once.first, tile),
        RepeatStyle::Space => {
            let fitting = (area / tile + 1e-3).floor();
            if fitting < 2.0 {
                return once;
            }
            let room = (area - fitting * tile).max(0.0);
            (area_start, tile + room / (fitting - 1.0))
        },
    };
    let first = start - ((start - painting_start) / period).ceil() * period;
    AxisTiles {
        first,
        period,
        count: ((painting_end - first) / period).ceil().max(0.0) as usize,
    }
}
