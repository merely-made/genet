// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! The recorded command buffer. Script appends `[opcode, args...]` records
//! to a `Float64Array`; strings live in one UTF-16 table and records name
//! them by (start, length). Script validates and throws before recording,
//! so a record never throws: a malformed record stops decoding and is
//! reported, and invalid values are ignored as the setters would.

use crate::color::Rgba;
use crate::context::Context2d;
use crate::filter::Filter;
use crate::keywords::{
    CompositeOp, Direction, FillRule, FontKerning, FontStretch, FontVariantCaps, LineCap, LineJoin,
    SmoothingQuality, TextAlign, TextBaseline, TextRendering,
};
use crate::paint::{CanvasGradient, CanvasPattern, GradientKind, Repetition};
use crate::path::CanvasPath;
use crate::state::Style;
use kurbo::{Affine, Point};
use netrender::vello_backends::surface::SurfacePixmap;
use std::sync::Arc;

/// SET_FILTER payload shared by the CSS parser and CanvasFilter bindings.
pub fn encode_filter(filter: Filter) -> Vec<f64> {
    match filter {
        Filter::None => vec![0.0],
        Filter::Blur { x, y } => vec![1.0, x.into(), y.into()],
        Filter::DropShadow {
            dx,
            dy,
            deviation,
            color,
        } => vec![
            2.0,
            dx.into(),
            dy.into(),
            deviation[0].into(),
            deviation[1].into(),
            color.r.into(),
            color.g.into(),
            color.b.into(),
            color.a.into(),
        ],
    }
}

/// Opcodes. Path opcodes also encode `Path2D` contents inline.
pub mod op {
    pub const SAVE: u16 = 1;
    pub const RESTORE: u16 = 2;
    pub const RESET: u16 = 3;
    pub const SET_TRANSFORM: u16 = 4;
    pub const SET_ALPHA: u16 = 5;
    pub const SET_COMPOSITE: u16 = 6;
    pub const SET_LINE_WIDTH: u16 = 7;
    pub const SET_LINE_CAP: u16 = 8;
    pub const SET_LINE_JOIN: u16 = 9;
    pub const SET_MITER_LIMIT: u16 = 10;
    pub const SET_DASH: u16 = 11;
    pub const SET_DASH_OFFSET: u16 = 12;
    pub const SET_SHADOW: u16 = 13;
    pub const SET_STYLE_COLOR: u16 = 14;
    pub const SET_STYLE_GRADIENT: u16 = 15;
    pub const SET_STYLE_PATTERN: u16 = 16;
    pub const SET_SMOOTHING: u16 = 17;
    pub const SET_FONT: u16 = 18;
    pub const SET_TEXT_ENUM: u16 = 19;
    pub const SET_SPACING: u16 = 20;
    pub const SET_LANG: u16 = 21;
    pub const SET_FILTER: u16 = 22;
    pub const BEGIN_PATH: u16 = 30;
    pub const MOVE_TO: u16 = 31;
    pub const LINE_TO: u16 = 32;
    pub const QUAD_TO: u16 = 33;
    pub const BEZIER_TO: u16 = 34;
    pub const ARC: u16 = 35;
    pub const ARC_TO: u16 = 36;
    pub const ELLIPSE: u16 = 37;
    pub const RECT: u16 = 38;
    pub const ROUND_RECT: u16 = 39;
    pub const CLOSE: u16 = 40;
    pub const ADD_PATH: u16 = 41;
    pub const FILL: u16 = 50;
    pub const STROKE: u16 = 51;
    pub const CLIP: u16 = 52;
    pub const FILL_RECT: u16 = 53;
    pub const STROKE_RECT: u16 = 54;
    pub const CLEAR_RECT: u16 = 55;
    pub const FILL_TEXT: u16 = 56;
    pub const STROKE_TEXT: u16 = 57;
    pub const DRAW_IMAGE: u16 = 58;
}

/// Which `SET_TEXT_ENUM` attribute; the value is the keyword's index.
pub mod text_attr {
    pub const ALIGN: u16 = 0;
    pub const BASELINE: u16 = 1;
    pub const DIRECTION: u16 = 2;
    pub const KERNING: u16 = 3;
    pub const STRETCH: u16 = 4;
    pub const VARIANT_CAPS: u16 = 5;
    pub const RENDERING: u16 = 6;
}

/// A record could not be decoded; drawing stopped before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeError {
    pub offset: usize,
}

/// Resolves image ids recorded by `drawImage` and `createPattern`.
pub trait ImageSource {
    fn image(&self, id: u32) -> Option<Arc<SurfacePixmap>>;
}

impl ImageSource for () {
    fn image(&self, _id: u32) -> Option<Arc<SurfacePixmap>> {
        None
    }
}

struct Reader<'a> {
    values: &'a [f64],
    at: usize,
    strings: &'a [u16],
}

impl Reader<'_> {
    fn f(&mut self) -> Option<f64> {
        let v = *self.values.get(self.at)?;
        self.at += 1;
        Some(v)
    }

    fn n<const N: usize>(&mut self) -> Option<[f64; N]> {
        let slice = self.values.get(self.at..self.at + N)?;
        self.at += N;
        slice.try_into().ok()
    }

    /// A non-negative integer argument.
    fn u(&mut self) -> Option<usize> {
        let v = self.f()?;
        (v >= 0.0 && v.fract() == 0.0 && v <= u32::MAX as f64).then_some(v as usize)
    }

    fn string(&mut self) -> Option<String> {
        let (start, len) = (self.u()?, self.u()?);
        let units = self.strings.get(start..start.checked_add(len)?)?;
        Some(String::from_utf16_lossy(units))
    }

    fn filter(&mut self) -> Option<Filter> {
        let tag = self.u()?;
        let mut number = || {
            let value = self.f()? as f32;
            value.is_finite().then_some(value)
        };
        match tag {
            0 => Some(Filter::None),
            1 => {
                let (x, y) = (number()?, number()?);
                (x >= 0.0 && y >= 0.0).then_some(Filter::Blur { x, y })
            },
            2 => {
                let (dx, dy) = (number()?, number()?);
                let deviation = [number()?, number()?];
                let color = self.color()?;
                deviation
                    .iter()
                    .all(|v| *v >= 0.0)
                    .then_some(Filter::DropShadow {
                        dx,
                        dy,
                        deviation,
                        color,
                    })
            },
            _ => None,
        }
    }

    fn color(&mut self) -> Option<Rgba> {
        let [r, g, b, a] = self.n::<4>()?;
        let ok = [r, g, b, a].iter().all(|v| (0.0..=1.0).contains(v));
        ok.then(|| Rgba::new(r as f32, g as f32, b as f32, a as f32))
    }

    fn keyword<T>(&mut self, all: &[T]) -> Option<T>
    where
        T: Copy,
    {
        all.get(self.u()?).copied()
    }
}

pub(crate) const COMPOSITE_OPS: [CompositeOp; 27] = {
    use CompositeOp::*;
    [
        SourceOver,
        SourceIn,
        SourceOut,
        SourceAtop,
        DestinationOver,
        DestinationIn,
        DestinationOut,
        DestinationAtop,
        Lighter,
        Copy,
        Xor,
        Multiply,
        Screen,
        Overlay,
        Darken,
        Lighten,
        ColorDodge,
        ColorBurn,
        HardLight,
        SoftLight,
        Difference,
        Exclusion,
        Hue,
        Saturation,
        Color,
        Luminosity,
        Clear,
    ]
};

/// Apply `values` to `ctx`, in order.
///
/// # Errors
/// The offset of the first record that is malformed; earlier records applied.
pub fn run(
    ctx: &mut Context2d,
    values: &[f64],
    strings: &[u16],
    images: &dyn ImageSource,
) -> Result<(), DecodeError> {
    let mut r = Reader {
        values,
        at: 0,
        strings,
    };
    while r.at < values.len() {
        let start = r.at;
        if record(ctx, &mut r, images).is_none() {
            return Err(DecodeError { offset: start });
        }
    }
    Ok(())
}

fn record(ctx: &mut Context2d, r: &mut Reader<'_>, images: &dyn ImageSource) -> Option<()> {
    let code = r.u()? as u16;
    match code {
        ..=op::SET_FILTER => set_state(ctx, code, r, images)?,
        op::BEGIN_PATH => ctx.begin_path(),
        op::FILL | op::CLIP => {
            let rule = r.keyword(&[FillRule::NonZero, FillRule::EvenOdd])?;
            let path = path_argument(r)?;
            if code == op::FILL {
                ctx.fill(path.as_ref(), rule);
            } else {
                ctx.clip(path.as_ref(), rule);
            }
        },
        op::STROKE => {
            let path = path_argument(r)?;
            ctx.stroke(path.as_ref());
        },
        op::FILL_RECT | op::STROKE_RECT | op::CLEAR_RECT => {
            let [x, y, w, h] = r.n::<4>()?;
            match code {
                op::FILL_RECT => ctx.fill_rect(x, y, w, h),
                op::STROKE_RECT => ctx.stroke_rect(x, y, w, h),
                _ => ctx.clear_rect(x, y, w, h),
            }
        },
        op::FILL_TEXT | op::STROKE_TEXT => {
            let text = r.string()?;
            let [x, y, has_max, max] = r.n::<4>()?;
            let max = (has_max != 0.0).then_some(max);
            if code == op::FILL_TEXT {
                ctx.fill_text(&text, x, y, max);
            } else {
                ctx.stroke_text(&text, x, y, max);
            }
        },
        op::DRAW_IMAGE => {
            let id = r.u()? as u32;
            let [sx, sy, sw, sh, dx, dy, dw, dh] = r.n::<8>()?;
            if let Some(image) = images.image(id) {
                ctx.draw_image(&image, Some([sx, sy, sw, sh]), [dx, dy, dw, dh]);
            }
        },
        _ => {
            let t = ctx.ctm();
            path_op(&mut ctx.path, t, code, r)?;
        },
    }
    Some(())
}

fn set_state(
    ctx: &mut Context2d,
    code: u16,
    r: &mut Reader<'_>,
    images: &dyn ImageSource,
) -> Option<()> {
    match code {
        op::SAVE => ctx.states.save(),
        op::RESTORE => ctx.states.restore(),
        op::RESET => ctx.reset(),
        op::SET_TRANSFORM => ctx.set_transform(r.n::<6>()?),
        op::SET_ALPHA => ctx.set_global_alpha(r.f()?),
        op::SET_COMPOSITE => ctx.states.current.composite = r.keyword(&COMPOSITE_OPS)?,
        op::SET_LINE_WIDTH => ctx.set_line_width(r.f()?),
        op::SET_LINE_CAP => {
            ctx.states.current.line.cap =
                r.keyword(&[LineCap::Butt, LineCap::Round, LineCap::Square])?
        },
        op::SET_LINE_JOIN => {
            ctx.states.current.line.join =
                r.keyword(&[LineJoin::Round, LineJoin::Bevel, LineJoin::Miter])?;
        },
        op::SET_MITER_LIMIT => ctx.set_miter_limit(r.f()?),
        op::SET_DASH => {
            let count = r.u()?;
            let dash = r.values.get(r.at..r.at.checked_add(count)?)?.to_vec();
            r.at += count;
            ctx.states.current.line.set_dash(&dash);
        },
        op::SET_DASH_OFFSET => {
            let offset = r.f()?;
            if offset.is_finite() {
                ctx.states.current.line.dash_offset = offset;
            }
        },
        op::SET_SHADOW => {
            let [x, y, blur] = r.n::<3>()?;
            let color = r.color()?;
            ctx.set_shadow_offset(Some(x), Some(y));
            ctx.set_shadow_blur(blur);
            ctx.states.current.shadow.color = color;
        },
        op::SET_STYLE_COLOR => {
            let stroke = r.f()? != 0.0;
            let style = Style::Color(r.color()?);
            set_style(ctx, stroke, style);
        },
        op::SET_STYLE_GRADIENT => {
            let stroke = r.f()? != 0.0;
            let gradient = gradient(r)?;
            set_style(ctx, stroke, Style::Gradient(Arc::new(gradient)));
        },
        op::SET_STYLE_PATTERN => {
            let stroke = r.f()? != 0.0;
            let id = r.u()? as u32;
            let repetition = r.keyword(&[
                Repetition::Repeat,
                Repetition::RepeatX,
                Repetition::RepeatY,
                Repetition::NoRepeat,
            ])?;
            let m = r.n::<6>()?;
            if let Some(image) = images.image(id) {
                let mut pattern = CanvasPattern::new(image, repetition);
                if m.iter().all(|v| v.is_finite()) {
                    pattern.transform = Affine::new(m);
                }
                set_style(ctx, stroke, Style::Pattern(Arc::new(pattern)));
            }
        },
        op::SET_SMOOTHING => {
            ctx.states.current.image_smoothing = r.f()? != 0.0;
            ctx.states.current.smoothing_quality = r.keyword(&[
                SmoothingQuality::Low,
                SmoothingQuality::Medium,
                SmoothingQuality::High,
            ])?;
        },
        op::SET_FONT => {
            let font = r.string()?;
            ctx.set_font(&font);
        },
        op::SET_TEXT_ENUM => text_enum(ctx, r)?,
        op::SET_SPACING => {
            let word = r.f()? != 0.0;
            let px = r.f()?;
            let text = r.string()?;
            if px.is_finite() {
                let text_state = &mut ctx.states.current.text;
                let slot = if word {
                    &mut text_state.word_spacing
                } else {
                    &mut text_state.letter_spacing
                };
                *slot = (text, px);
            }
        },
        op::SET_LANG => ctx.states.current.text.lang = r.string()?,
        op::SET_FILTER => ctx.states.current.filter = r.filter()?,
        _ => return None,
    }
    Some(())
}

fn set_style(ctx: &mut Context2d, stroke: bool, style: Style) {
    if stroke {
        ctx.states.current.stroke = style;
    } else {
        ctx.states.current.fill = style;
    }
}

fn gradient(r: &mut Reader<'_>) -> Option<CanvasGradient> {
    let kind = r.u()?;
    let [a, b, c, d, e, f] = r.n::<6>()?;
    let kind = match kind {
        0 => GradientKind::Linear {
            from: Point::new(a, b),
            to: Point::new(c, d),
        },
        1 => GradientKind::Radial {
            from: Point::new(a, b),
            r0: c,
            to: Point::new(d, e),
            r1: f,
        },
        2 => GradientKind::Conic {
            center: Point::new(b, c),
            angle: a,
        },
        _ => return None,
    };
    let mut gradient = CanvasGradient::new(kind);
    for _ in 0..r.u()? {
        let offset = r.f()?;
        let color = r.color()?;
        gradient.push_stop(offset, color);
    }
    Some(gradient)
}

fn text_enum(ctx: &mut Context2d, r: &mut Reader<'_>) -> Option<()> {
    let which = r.u()? as u16;
    let text = &mut ctx.states.current.text;
    match which {
        text_attr::ALIGN => {
            use TextAlign::*;
            text.align = r.keyword(&[Start, End, Left, Right, Center])?;
        },
        text_attr::BASELINE => {
            use TextBaseline::*;
            text.baseline = r.keyword(&[Top, Hanging, Middle, Alphabetic, Ideographic, Bottom])?;
        },
        text_attr::DIRECTION => {
            text.direction = r.keyword(&[Direction::Ltr, Direction::Rtl, Direction::Inherit])?
        },
        text_attr::KERNING => {
            text.kerning =
                r.keyword(&[FontKerning::Auto, FontKerning::Normal, FontKerning::None])?;
        },
        text_attr::STRETCH => {
            use FontStretch::*;
            text.stretch = r.keyword(&[
                UltraCondensed,
                ExtraCondensed,
                Condensed,
                SemiCondensed,
                Normal,
                SemiExpanded,
                Expanded,
                ExtraExpanded,
                UltraExpanded,
            ])?;
        },
        text_attr::VARIANT_CAPS => {
            use FontVariantCaps::*;
            text.variant_caps = r.keyword(&[
                Normal,
                SmallCaps,
                AllSmallCaps,
                PetiteCaps,
                AllPetiteCaps,
                Unicase,
                TitlingCaps,
            ])?;
        },
        text_attr::RENDERING => {
            use TextRendering::*;
            text.rendering =
                r.keyword(&[Auto, OptimizeSpeed, OptimizeLegibility, GeometricPrecision])?;
        },
        _ => return None,
    }
    Some(())
}

/// A path argument: a count of path values (a `Path2D`, possibly empty),
/// or -1 for the default path.
fn path_argument(r: &mut Reader<'_>) -> Option<Option<CanvasPath>> {
    if r.values.get(r.at) == Some(&-1.0) {
        r.at += 1;
        return Some(None);
    }
    let count = r.u()?;
    let end = r.at.checked_add(count)?;
    if end > r.values.len() {
        return None;
    }
    let mut path = CanvasPath::new();
    while r.at < end {
        let code = r.u()? as u16;
        path_op(&mut path, Affine::IDENTITY, code, r)?;
    }
    (r.at == end).then_some(Some(path))
}

/// One path-building record under `t`. Errors were thrown in script, so a
/// rejected argument here is ignored.
fn path_op(path: &mut CanvasPath, t: Affine, code: u16, r: &mut Reader<'_>) -> Option<()> {
    match code {
        op::MOVE_TO => {
            let [x, y] = r.n::<2>()?;
            path.move_to(t, x, y);
        },
        op::LINE_TO => {
            let [x, y] = r.n::<2>()?;
            path.line_to(t, x, y);
        },
        op::QUAD_TO => {
            let [cx, cy, x, y] = r.n::<4>()?;
            path.quad_to(t, cx, cy, x, y);
        },
        op::BEZIER_TO => path.bezier_to(t, r.n::<6>()?),
        op::ARC => {
            let [x, y, radius, start, end, ccw] = r.n::<6>()?;
            let _ = path.arc(t, (x, y), radius, (start, end), ccw != 0.0);
        },
        op::ARC_TO => {
            let [x1, y1, x2, y2, radius] = r.n::<5>()?;
            let _ = path.arc_to(t, (x1, y1), (x2, y2), radius);
        },
        op::ELLIPSE => {
            let [x, y, rx, ry, rotation, start, end, ccw] = r.n::<8>()?;
            let _ = path.ellipse(t, (x, y), (rx, ry), rotation, (start, end), ccw != 0.0);
        },
        op::RECT => {
            let [x, y, w, h] = r.n::<4>()?;
            path.rect(t, x, y, w, h);
        },
        op::ROUND_RECT => {
            let rect = r.n::<4>()?;
            let count = r.u()?;
            let mut radii = Vec::with_capacity(count.min(4));
            for _ in 0..count {
                let [x, y] = r.n::<2>()?;
                radii.push((x, y));
            }
            let _ = path.round_rect(t, rect, &radii);
        },
        op::CLOSE => path.close(),
        op::ADD_PATH => {
            let m = r.n::<6>()?;
            let inner = path_argument(r)?.unwrap_or_default();
            if m.iter().all(|v| v.is_finite()) {
                path.add_path(&inner, t * Affine::new(m));
            }
        },
        _ => return None,
    }
    Some(())
}

/// A `Path2D`'s recorded contents (path records only), for queries that
/// take a path outside the command stream.
pub fn decode_path(values: &[f64]) -> Option<CanvasPath> {
    let mut r = Reader {
        values,
        at: 0,
        strings: &[],
    };
    let mut path = CanvasPath::new();
    while r.at < values.len() {
        let code = r.u()? as u16;
        path_op(&mut path, Affine::IDENTITY, code, &mut r)?;
    }
    Some(path)
}
