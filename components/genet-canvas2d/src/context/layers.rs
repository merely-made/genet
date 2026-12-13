// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Layers isolate the *source* only. The final clip, canvas shadow and
//! composite run against the backing surface, including on a GPU canvas.

use super::Context2d;
use crate::{
    filter::Filter,
    keywords::CompositeOp,
    lower::{Geometry, Paint, lower},
    state::DrawingState,
};
use kurbo::{Affine, Rect};
use netrender::vello_backends::surface::{
    SurfaceBatch, SurfaceClip, SurfaceItem, SurfaceLayer, SurfacePaint, graph::FilteredSource,
};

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

fn filtered_image(
    items: Vec<SurfaceItem>,
    filter: &Filter,
    (w, h): (u32, u32),
) -> Option<(Geometry, Paint)> {
    let graph = filter.surface_graph(w, h)?;
    let paint = SurfacePaint::Filtered(
        FilteredSource {
            source: SurfaceBatch { items },
            graph,
        }
        .into(),
    );
    Some((
        Geometry::Rect(Rect::new(0., 0., w.into(), h.into())),
        Paint {
            paint,
            transform: Affine::IDENTITY,
            bounds: None,
        },
    ))
}
