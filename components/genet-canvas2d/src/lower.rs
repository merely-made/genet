// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Lowering a drawing operation to surface items, following the canvas
//! drawing model: the shadow composites first, then the shape, each with
//! the composite operator inside the clip and globalAlpha as the layer's
//! opacity. Shapes are isolated in a layer, so unbounded operators treat
//! everything outside the shape (inside the clip) as transparent source.

use crate::color::Rgba;
use crate::keywords::{CompositeOp, SmoothingQuality};
use crate::paint::Repetition;
use crate::state::{DrawingState, Style};
use kurbo::{Affine, BezPath, Rect, Shape};
use netrender::vello_backends::surface::{
    SurfaceClip, SurfaceDraw, SurfaceFilter, SurfaceImage, SurfaceItem, SurfaceLayer, SurfacePaint,
    SurfaceShape,
};
use peniko::{BlendMode, Extend, ImageQuality};

/// Far enough past any canvas to stand for an unbounded pattern axis.
const UNBOUNDED: f64 = 1.0e6;

/// What to draw, before paint and compositing.
#[derive(Debug, Clone)]
pub enum Geometry {
    /// A device-space fill.
    Fill(BezPath, peniko::Fill),
    /// A device-space path stroked in the state's user space.
    Stroke(BezPath),
    /// A user-space rectangle under the state's transform.
    Rect(Rect),
}

/// A paint resolved from a style or an image.
#[derive(Debug, Clone)]
pub struct Paint {
    pub paint: SurfacePaint,
    /// Paint space to user space.
    pub transform: Affine,
    /// A pattern tile rectangle in paint space bounding the paint, for
    /// axes that do not repeat.
    pub bounds: Option<Rect>,
}

impl Paint {
    pub fn solid(color: Rgba) -> Self {
        Self {
            paint: SurfacePaint::Solid(color.to_peniko()),
            transform: Affine::IDENTITY,
            bounds: None,
        }
    }
}

pub fn image_quality(state: &DrawingState) -> ImageQuality {
    match (state.image_smoothing, state.smoothing_quality) {
        (false, _) => ImageQuality::Low,
        (true, SmoothingQuality::High) => ImageQuality::High,
        (true, _) => ImageQuality::Medium,
    }
}

/// The paint for a fill or stroke style.
pub fn style_paint(style: &Style, state: &DrawingState) -> Paint {
    match style {
        Style::Color(color) => Paint::solid(*color),
        Style::Gradient(gradient) => match gradient.to_peniko() {
            Some(gradient) => Paint {
                paint: SurfacePaint::Gradient(gradient),
                transform: Affine::IDENTITY,
                bounds: None,
            },
            None => Paint::solid(Rgba::TRANSPARENT),
        },
        Style::Pattern(pattern) => {
            let (repeat_x, repeat_y) = pattern.repetition.repeats();
            let extend = |repeat| if repeat { Extend::Repeat } else { Extend::Pad };
            let (w, h) = (
                f64::from(pattern.image.width()),
                f64::from(pattern.image.height()),
            );
            let axis = |repeat, size| {
                if repeat {
                    (-UNBOUNDED, UNBOUNDED)
                } else {
                    (0.0, size)
                }
            };
            let ((x0, x1), (y0, y1)) = (axis(repeat_x, w), axis(repeat_y, h));
            Paint {
                paint: SurfacePaint::Image(SurfaceImage {
                    pixels: pattern.image.clone(),
                    extend_x: extend(repeat_x),
                    extend_y: extend(repeat_y),
                    quality: image_quality(state),
                    alpha: 1.0,
                }),
                transform: pattern.transform,
                bounds: (pattern.repetition != Repetition::Repeat)
                    .then(|| Rect::new(x0, y0, x1, y1)),
            }
        },
    }
}

/// The surface items for one drawing operation, or none when nothing can
/// be drawn (a stroke under a singular matrix).
pub fn lower(state: &DrawingState, geometry: Geometry, paint: Paint) -> Vec<SurfaceItem> {
    let ctm = state.transform;
    let (shape, transform) = match geometry {
        Geometry::Fill(path, rule) => (SurfaceShape::Fill { path, rule }, Affine::IDENTITY),
        Geometry::Rect(rect) => (SurfaceShape::Rect(rect), ctm),
        Geometry::Stroke(path) => {
            if !state.transform_is_invertible() {
                return Vec::new();
            }
            let stroke = state.line.kurbo();
            (
                SurfaceShape::Stroke {
                    path: ctm.inverse() * path,
                    stroke,
                },
                ctm,
            )
        },
    };
    // Paint lives in user space: the geometry transform already carries
    // the matrix for strokes and rectangles, device fills need it added.
    let paint_transform = if transform == Affine::IDENTITY {
        ctm * paint.transform
    } else {
        paint.transform
    };
    let draw = SurfaceDraw {
        shape,
        paint: paint.paint,
        transform,
        paint_transform,
    };
    let bounded = paint.bounds.map(|rect| {
        let mut layer = SurfaceLayer::new(BlendMode::default());
        layer.clips.push(SurfaceClip {
            path: (ctm * paint.transform) * rect.to_path(0.1),
            rule: peniko::Fill::NonZero,
        });
        layer
    });
    let body = |items: &mut Vec<SurfaceItem>| match &bounded {
        Some(layer) => {
            items.push(SurfaceItem::PushLayer(layer.clone()));
            items.push(SurfaceItem::Draw(draw.clone()));
            items.push(SurfaceItem::PopLayer);
        },
        None => items.push(SurfaceItem::Draw(draw.clone())),
    };

    let clips: Vec<SurfaceClip> = state
        .clips
        .iter()
        .map(|clip| SurfaceClip {
            path: clip.path.clone(),
            rule: clip.rule.peniko(),
        })
        .collect();
    let op = state.composite;
    let alpha = state.global_alpha as f32;
    let composite = || {
        let mut layer = SurfaceLayer::new(op.blend_mode());
        layer.clips = clips.clone();
        layer.opacity = alpha;
        layer
    };
    let mut items = Vec::new();
    let shadow = state.shadow;
    if shadow.is_drawn() {
        items.push(SurfaceItem::PushLayer(composite()));
        let mut filter = SurfaceLayer::new(BlendMode::default());
        filter.filter = Some(SurfaceFilter::DropShadowOnly {
            dx: shadow.offset_x as f32,
            dy: shadow.offset_y as f32,
            std_dev: (shadow.blur / 2.0) as f32,
            color: shadow.color.to_peniko(),
        });
        items.push(SurfaceItem::PushLayer(filter));
        body(&mut items);
        items.push(SurfaceItem::PopLayer);
        items.push(SurfaceItem::PopLayer);
    }
    let plain = op == CompositeOp::SourceOver && alpha >= 1.0 && clips.is_empty();
    if plain {
        body(&mut items);
    } else {
        items.push(SurfaceItem::PushLayer(composite()));
        body(&mut items);
        items.push(SurfaceItem::PopLayer);
    }
    items
}

/// A device-space path for a user-space rectangle.
pub fn rect_path(t: Affine, rect: Rect) -> BezPath {
    t * rect.to_path(0.1)
}
