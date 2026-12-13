// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Layers isolate the *source* only. The final clip, canvas shadow and
//! composite run against the backing surface, including on a GPU canvas.

use super::Context2d;
use crate::{
    filter::{self, Filter},
    keywords::CompositeOp,
    lower::{Geometry, Paint, lower},
    state::DrawingState,
};
use kurbo::{Affine, Rect};
use netrender::vello_backends::surface::{
    CpuSurface, SurfaceBatch, SurfaceClip, SurfaceImage, SurfaceItem, SurfaceLayer, SurfacePaint,
    premultiplied_pixmap,
};
use peniko::{Extend, ImageQuality};

pub(super) struct Layer {
    pub(super) items: Vec<SurfaceItem>,
    filter: Filter,
    depth: usize,
}

impl Context2d {
    pub(crate) fn begin_layer(&mut self, filter: Filter) {
        self.states.save();
        self.layers.push(Layer {
            items: vec![],
            filter,
            depth: self.states.depth(),
        });
        let state = &mut self.states.current;
        state.global_alpha = 1.;
        state.composite = CompositeOp::SourceOver;
        state.shadow = Default::default();
        state.filter = Filter::None;
        // The original clipping path applies to the result, not the
        // unfiltered input. A clip made within the layer is independent.
        state.clips = Default::default();
    }

    pub(crate) fn end_layer(&mut self) {
        if self
            .layers
            .last()
            .is_none_or(|layer| layer.depth != self.states.depth())
        {
            return;
        }
        let layer = self.layers.pop().unwrap();
        self.states.restore();
        if self.surface.is_none() {
            return;
        }
        let mut outer = self.states.current.clone();
        // No filter or shadow: stay on the destination's native layer
        // stack, including for destructive composites and nested groups.
        if matches!(layer.filter, Filter::None)
            && matches!(outer.filter, Filter::None)
            && !outer.shadow.is_drawn()
        {
            let mut group = SurfaceLayer::new(outer.composite.blend_mode());
            group.opacity = outer.global_alpha as f32;
            group.clips = outer
                .clips
                .iter()
                .map(|clip| SurfaceClip {
                    path: clip.path.clone(),
                    rule: clip.rule.peniko(),
                })
                .collect();
            let mut items = Vec::with_capacity(layer.items.len() + 2);
            items.push(SurfaceItem::PushLayer(group));
            items.extend(layer.items);
            items.push(SurfaceItem::PopLayer);
            self.push(items);
            return;
        }
        outer.transform = Affine::IDENTITY;
        let size = self.size();
        let result = filtered_image(layer.items, &layer.filter, size)
            .and_then(|(rect, paint)| draw_items(&outer, rect, paint, size));
        self.push_result(result);
    }

    pub(super) fn push_result(&mut self, items: Option<Vec<SurfaceItem>>) {
        if let Some(items) = items {
            self.push(items);
        } else {
            self.refused += 1;
        }
    }
}

pub(super) fn draw_items(
    state: &DrawingState,
    geometry: Geometry,
    paint: Paint,
    size: (u32, u32),
) -> Option<Vec<SurfaceItem>> {
    if state.filter.native() {
        return Some(lower(state, geometry, paint));
    }
    if let SurfacePaint::Solid(ink) = &paint.paint
        && let Some(color) = state.filter.solid(ink.components)
    {
        let mut paint = paint;
        if let SurfacePaint::Solid(ink) = &mut paint.paint {
            ink.components = color;
        }
        let mut dest = state.clone();
        dest.filter = Filter::None;
        return Some(lower(&dest, geometry, paint));
    }
    let mut src = state.clone();
    src.filter = Filter::None;
    src.clips = Default::default();
    src.shadow = Default::default();
    src.composite = CompositeOp::SourceOver;
    let items = lower(&src, geometry, paint);
    if items.is_empty() {
        return Some(items);
    }
    let (rect, paint) = filtered_image(items, &state.filter, size)?;
    let mut dest = state.clone();
    dest.transform = Affine::IDENTITY;
    dest.global_alpha = 1.;
    dest.filter = Filter::None;
    Some(lower(&dest, rect, paint))
}

fn raster(items: Vec<SurfaceItem>, size: (u32, u32)) -> Option<Vec<u8>> {
    let (w, h) = size;
    let mut bitmap = CpuSurface::new(w, h).ok()?;
    let report = bitmap.apply(&SurfaceBatch { items }).ok()?;
    if !report.refused.is_empty() {
        return None;
    }
    Some(bitmap.pixmap().data_as_u8_slice().to_vec())
}

fn image(pixels: Vec<u8>, (w, h): (u32, u32)) -> Option<(Geometry, Paint)> {
    let pixels = premultiplied_pixmap(pixels, w.try_into().ok()?, h.try_into().ok()?).ok()?;
    let paint = SurfacePaint::Image(SurfaceImage {
        pixels: pixels.into(),
        extend_x: Extend::Pad,
        extend_y: Extend::Pad,
        quality: ImageQuality::Low,
        alpha: 1.,
    });
    Some((
        Geometry::Rect(Rect::new(0., 0., w.into(), h.into())),
        Paint {
            paint,
            transform: Affine::IDENTITY,
            bounds: None,
        },
    ))
}

fn filtered_image(
    items: Vec<SurfaceItem>,
    filter: &Filter,
    size: (u32, u32),
) -> Option<(Geometry, Paint)> {
    let mut pixels = raster(items, size)?;
    for step in filter.steps() {
        if matches!(step, Filter::None) {
            continue;
        }
        if step.native() {
            let (rect, paint) = image(pixels, size)?;
            let state = DrawingState {
                filter: step.clone(),
                ..Default::default()
            };
            pixels = raster(lower(&state, rect, paint), size)?;
        } else {
            filter::apply(step, &mut pixels, size);
        }
    }
    image(pixels, size)
}
