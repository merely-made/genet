use std::{cell::RefCell, collections::BTreeMap, sync::PoisonError};

use kurbo::{Affine, PathEl, Point, Shape};
use paint_list_api::{
    AlphaType, IdNamespace, ImageItem, ImageKey, ImageRendering, ImageResource, LayoutTransform,
    TransformKind,
};

use super::*;
use crate::paint::{drawn_path, shape_of, used_font_size};

/// Pictures of shadows have their own keys beside the pictures of the page.
const PICTURES: IdNamespace = IdNamespace(1);
/// How many dots of a picture cover one standard deviation of its blur. More can't be seen.
const FINENESS: f32 = 3.0;
/// How many standard deviations away a blur ends.
pub(crate) const REACH: f32 = 3.0;
/// A blur of less than half a dot is as sharp as none.
const SHARP: f32 = 0.5;
const LARGEST_SIDE: f32 = 4096.0;
const LARGEST_AREA: f32 = 4_194_304.0;
const KEPT_BYTES: usize = 64 << 20;
const STEP: f64 = 0.05;

/// The blurred pictures of what has been painted, for the next time it is.
#[derive(Debug, Default)]
pub(super) struct Shades {
    known: HashMap<Vec<u32>, Kept>,
    bytes: usize,
    round: u64,
    named: u32,
}

#[derive(Debug)]
struct Kept {
    shade: Option<Shade>,
    round: u64,
}

/// A blurred picture, and where it lies from the start of its text or its box.
#[derive(Clone, Debug)]
pub(crate) struct Shade {
    picture: ImageResource,
    bounds: kurbo::Rect,
}

/// The pictures a paint list needs for the shadows in it.
pub(super) type Pictures = RefCell<BTreeMap<u32, ImageResource>>;

/// How a shadow is blurred: its deviation, its colour and the dots of the screen.
#[derive(Clone, Copy)]
pub(crate) struct Blur {
    pub(crate) deviation: f32,
    pub(crate) color: ColorF,
    pub(crate) dots: f32,
}

impl Shades {
    fn keep(&mut self, key: Vec<u32>, shade: Option<Shade>) {
        self.bytes += shade.as_ref().map_or(0, Shade::bytes);
        if self.bytes > KEPT_BYTES {
            let oldest = self.round.saturating_sub(1);
            self.known.retain(|_, kept| kept.round >= oldest);
            let kept = self.known.values().filter_map(|kept| kept.shade.as_ref());
            self.bytes = kept.chain(&shade).map(Shade::bytes).sum();
        }
        let round = self.round;
        self.known.insert(key, Kept { shade, round });
    }
}

impl Shade {
    fn bytes(&self) -> usize {
        self.picture.data.len()
    }

    pub(crate) fn drawn_at(&self, start: LayoutPoint) -> ImageItem {
        let corner = |x: f64, y: f64| LayoutPoint::new((x as f32) + start.x, (y as f32) + start.y);
        let kurbo::Rect { x0, y0, x1, y1 } = self.bounds;
        ImageItem {
            placement: CommonPlacement::new(LayoutRect::new(corner(x0, y0), corner(x1, y1))),
            image_key: self.picture.key,
            image_rendering: ImageRendering::Auto,
            alpha_type: AlphaType::Alpha,
            color: ColorF::WHITE,
        }
    }

    pub(crate) fn into_picture(self) -> ImageResource {
        self.picture
    }
}

impl<Id: Copy + Eq + Hash> Decorators<'_, Id> {
    /// Puts the shadows of the text that was drawn since `from` below it. Text that can't be seen
    /// goes away, or a coloured letter would still show.
    pub(crate) fn cast(&self, style: &ComputedValues, commands: &mut Vec<PaintCmd>, from: usize) {
        if self.only_shape || commands.len() <= from {
            return;
        }
        let is_seen =
            |command: &PaintCmd| !matches!(command, PaintCmd::DrawText(run) if run.color.a <= 0.0);
        let shadows = style.text_shadow.items();
        if shadows.is_empty() {
            if !commands[from..].iter().all(is_seen) {
                let drawn = commands.split_off(from);
                commands.extend(drawn.into_iter().filter(is_seen));
            }
            return;
        }
        let drawn = commands.split_off(from);
        let size = used_font_size(style);
        let dots = self.styles.dots_per_pixel();
        for shadow in shadows.iter().rev() {
            let color = self.color(style, shadow.color());
            if color.a <= 0.0 {
                continue;
            }
            let [across, down, radius] = [shadow.offset_x, shadow.offset_y, shadow.blur()]
                .map(|length| length.to_px(size, 16.0, 0.0));
            if radius * dots < SHARP {
                commands.push(PaintCmd::PushTransform(TransformSpec {
                    origin: LayoutPoint::zero(),
                    transform: LayoutTransform::translation(across, down, 0.0),
                    kind: TransformKind::Standard,
                }));
                commands.extend(drawn.iter().map(|command| recolored(command, color)));
                commands.push(PaintCmd::PopTransform);
                continue;
            }
            let blur = Blur {
                deviation: radius * 0.5,
                color,
                dots,
            };
            let start = start_of(&drawn);
            let shape = || drawn_path(&shape_of(&drawn, &self.letters));
            let key = key_of(&drawn, start);
            let Some(shade) = self.letters.shade(key, shape, start, blur) else {
                continue;
            };
            let start = LayoutPoint::new(start.x + across, start.y + down);
            commands.push(PaintCmd::DrawImage(shade.drawn_at(start)));
            let picture = shade.into_picture();
            self.pictures.borrow_mut().insert(picture.key.1, picture);
        }
        commands.extend(drawn.into_iter().filter(is_seen));
    }

    pub(crate) fn into_pictures(self) -> impl Iterator<Item = ImageResource> {
        self.pictures.into_inner().into_values()
    }
}

impl Letters {
    pub(super) fn next_round(&self) {
        let mut shades = self.shades.lock().unwrap_or_else(PoisonError::into_inner);
        shades.round += 1;
    }

    /// The shadow of a box whose shape the numbers of `key` describe.
    pub(crate) fn shade_of_box(
        &self,
        key: &[f32],
        shape: impl FnOnce() -> kurbo::BezPath,
        start: LayoutPoint,
        blur: Blur,
    ) -> Option<Shade> {
        let key = std::iter::once(3).chain(key.iter().map(|along| in_steps(*along)));
        self.shade(key.collect(), shape, start, blur)
    }

    fn shade(
        &self,
        mut key: Vec<u32>,
        shape: impl FnOnce() -> kurbo::BezPath,
        start: LayoutPoint,
        blur: Blur,
    ) -> Option<Shade> {
        let ColorF { r, g, b, a } = blur.color;
        key.extend([blur.deviation, blur.dots, r, g, b, a].map(f32::to_bits));
        let shades = || self.shades.lock().unwrap_or_else(PoisonError::into_inner);
        {
            let mut shades = shades();
            let round = shades.round;
            if let Some(kept) = shades.known.get_mut(&key) {
                kept.round = round;
                return kept.shade.clone();
            }
        }
        let blurred = blurred(&shape(), start, blur);
        let mut shades = shades();
        let shade = blurred.map(|([width, height], data, bounds)| {
            shades.named += 1;
            Shade {
                picture: ImageResource {
                    key: ImageKey::new(PICTURES, shades.named),
                    width,
                    height,
                    data: Arc::new(data),
                },
                bounds,
            }
        });
        shades.keep(key, shade.clone());
        shade
    }
}

fn recolored(command: &PaintCmd, color: ColorF) -> PaintCmd {
    let mut command = command.clone();
    match &mut command {
        PaintCmd::DrawText(run) => run.color = color,
        PaintCmd::DrawRect(rect) => rect.color = color,
        PaintCmd::DrawStroke(line) => line.color = color,
        _ => {},
    }
    command
}

/// Where a text starts, so that it has the same picture wherever it stands on the page.
fn start_of(drawn: &[PaintCmd]) -> LayoutPoint {
    let mut start = LayoutPoint::zero();
    for command in drawn {
        match command {
            PaintCmd::DrawText(run) if start == LayoutPoint::zero() => {
                start = run.glyphs.first().map_or(start, |glyph| glyph.point);
            },
            PaintCmd::DrawText(_) | PaintCmd::DrawRect(_) => {},
            _ => return LayoutPoint::zero(),
        }
    }
    start
}

/// A length in steps too small to be seen.
fn in_steps(along: f32) -> u32 {
    (along * 64.0).round() as i32 as u32
}

/// Everything that a picture of text shows.
fn key_of(drawn: &[PaintCmd], start: LayoutPoint) -> Vec<u32> {
    let place = |point: LayoutPoint| [point.x - start.x, point.y - start.y].map(in_steps);
    let mut key = Vec::new();
    for command in drawn {
        match command {
            PaintCmd::DrawText(run) => {
                let FontInstanceKey(space, font) = run.font_instance;
                key.extend([0, space.0, font, run.font_size.to_bits()]);
                key.push(run.glyphs.len() as u32);
                for glyph in &run.glyphs {
                    key.push(glyph.index);
                    key.extend(place(glyph.point));
                }
            },
            PaintCmd::DrawRect(rect) => {
                key.push(1);
                key.extend(place(rect.placement.bounds.min));
                key.extend(place(rect.placement.bounds.max));
            },
            other => {
                let written = format!("{other:?}");
                key.extend([2, written.len() as u32]);
                key.extend(written.bytes().map(u32::from));
            },
        }
    }
    key
}

type Blurred = ([u32; 2], Vec<u8>, kurbo::Rect);

/// A picture of a shape with soft edges, only as fine as its blur lets one see.
fn blurred(shape: &kurbo::BezPath, start: LayoutPoint, blur: Blur) -> Option<Blurred> {
    let around = shape.bounding_box();
    let sides = [around.width() as f32, around.height() as f32];
    if shape.is_empty() || !sides.into_iter().all(f32::is_finite) {
        return None;
    }
    let reach = blur.deviation * REACH;
    let [wide, high] = sides.map(|side| side + 2.0 * reach);
    let fine = (FINENESS / blur.deviation)
        .min(blur.dots)
        .min((LARGEST_SIDE - 2.0) / wide.max(high))
        .min((LARGEST_AREA / (wide * high)).sqrt());
    let [width, height] = [wide, high].map(|side| (side * fine).ceil() as usize + 2);
    let margin = f64::from(reach + 1.0 / fine);
    let corner = Point::new(around.x0 - margin, around.y0 - margin);
    let place = Affine::scale(f64::from(fine)) * Affine::translate(-corner.to_vec2());

    let weights = bell(blur.deviation * fine);
    let sharp = covered(place * shape, width, height);
    let soft = spread(&spread(&sharp, &weights, 1), &weights, width);
    let ColorF { r, g, b, a } = blur.color;
    let byte = |part: f32| (part.clamp(0.0, 1.0) * 255.0).round() as u8;
    let [r, g, b] = [r, g, b].map(byte);
    let data = soft
        .iter()
        .flat_map(|part| [r, g, b, byte(part * a)])
        .collect();

    let size = [width, height].map(|side| side as f64 / f64::from(fine));
    let from = corner - Point::new(f64::from(start.x), f64::from(start.y)).to_vec2();
    let bounds = kurbo::Rect::from_origin_size(from, (size[0], size[1]));
    Some(([width as u32, height as u32], data, bounds))
}

/// How much of each dot lies inside a shape.
fn covered(shape: kurbo::BezPath, width: usize, height: usize) -> Vec<f32> {
    let mut dots = vec![0.0; width * height];
    let mut edge = |from: Point, to: Point| {
        let (upper, lower, turn) = if from.y <= to.y {
            (from, to, 1.0)
        } else {
            (to, from, -1.0)
        };
        let lean = (lower.x - upper.x) / (lower.y - upper.y);
        let rows = upper.y.max(0.0) as usize..(lower.y.ceil().max(0.0) as usize).min(height);
        for row in rows {
            let top = upper.y.max(row as f64);
            let bottom = lower.y.min(row as f64 + 1.0);
            if bottom <= top {
                continue;
            }
            let [one, other] = [top, bottom].map(|y| upper.x + (y - upper.y) * lean);
            let (left, right) = (one.min(other), one.max(other));
            let tall = turn * (bottom - top);
            let row = &mut dots[row * width..][..width];
            let columns = left.max(0.0) as usize..=right.max(0.0) as usize + 1;
            let mut before = 0.0;
            for column in columns {
                let Some(dot) = row.get_mut(column) else {
                    break;
                };
                let inside = right_of(column as f64 + 1.0, left, right)
                    - right_of(column as f64, left, right);
                *dot += (tall * (inside - before)) as f32;
                before = inside;
            }
        }
    };
    let (mut first, mut last) = (Point::ZERO, Point::ZERO);
    kurbo::flatten(shape, STEP, |step| match step {
        PathEl::MoveTo(to) => {
            edge(last, first);
            (first, last) = (to, to);
        },
        PathEl::LineTo(to) => {
            edge(last, to);
            last = to;
        },
        PathEl::ClosePath => {
            edge(last, first);
            last = first;
        },
        PathEl::QuadTo(..) | PathEl::CurveTo(..) => {},
    });
    edge(last, first);
    for row in dots.chunks_exact_mut(width) {
        let mut sum = 0.0_f32;
        for dot in row {
            sum += *dot;
            *dot = sum.abs().min(1.0);
        }
    }
    dots
}

/// The area up to `x` that lies right of an edge leaning from `left` to `right` in one row.
fn right_of(x: f64, left: f64, right: f64) -> f64 {
    if x <= left {
        0.0
    } else if x >= right {
        x - (left + right) * 0.5
    } else {
        (x - left) * (x - left) / (2.0 * (right - left))
    }
}

/// The weights of a Gaussian blur, from the middle outwards.
fn bell(deviation: f32) -> Vec<f32> {
    let reach = (deviation * REACH).ceil() as i32;
    let weight = |away: i32| (-0.5 * (away as f32 / deviation).powi(2)).exp();
    let sum: f32 = (-reach..=reach).map(weight).sum();
    (0..=reach).map(|away| weight(away) / sum).collect()
}

/// Spreads every dot over its neighbours `step` apart. The margin of a picture is wide enough
/// that nothing gets from one row into the next.
fn spread(dots: &[f32], weights: &[f32], step: usize) -> Vec<f32> {
    let mut soft: Vec<f32> = dots.iter().map(|dot| dot * weights[0]).collect();
    for (away, weight) in weights.iter().enumerate().skip(1) {
        let Some(count) = dots.len().checked_sub(away * step) else {
            break;
        };
        for (to, from) in soft[..count].iter_mut().zip(&dots[away * step..]) {
            *to += from * weight;
        }
        for (to, from) in soft[away * step..].iter_mut().zip(&dots[..count]) {
            *to += from * weight;
        }
    }
    soft
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(one: f32, other: f32) -> bool {
        (one - other).abs() < 1e-3
    }

    #[test]
    fn a_dot_counts_by_how_much_of_it_a_shape_covers() {
        let square = kurbo::Rect::new(1.25, 1.0, 3.5, 2.5).to_path(0.1);
        let dots = covered(square, 5, 4);
        let expected = [
            [0.0; 5],
            [0.0, 0.75, 1.0, 0.5, 0.0],
            [0.0, 0.375, 0.5, 0.25, 0.0],
            [0.0; 5],
        ];
        for (dot, part) in dots.iter().zip(expected.iter().flatten()) {
            assert!(close(*dot, *part), "{dots:?}");
        }
        let circle = kurbo::Circle::new((8.0, 8.0), 6.0).to_path(0.01);
        let area: f32 = covered(circle, 16, 16).iter().sum();
        assert!((area - 36.0 * std::f32::consts::PI).abs() < 1.5, "{area}");
    }

    #[test]
    fn a_blur_keeps_the_ink_and_spreads_it_evenly() {
        let mut dots = vec![0.0; 21 * 21];
        dots[10 * 21 + 10] = 1.0;
        let weights = bell(2.0);
        let soft = spread(&spread(&dots, &weights, 1), &weights, 21);
        assert!(close(soft.iter().sum(), 1.0));
        assert!(close(soft[10 * 21 + 7], soft[7 * 21 + 10]));
        assert!(close(
            soft[10 * 21 + 12] / soft[10 * 21 + 10],
            (-0.5_f32).exp()
        ));
    }
}
