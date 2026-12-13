// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! `CanvasRenderingContext2D` and `OffscreenCanvasRenderingContext2D`
//! behaviour, shared by both: state, transforms, paths, drawing and text.
//! Drawing records surface items; they reach the pixels at `flush`, which
//! every pixel read and frame calls.

use crate::color::Rgba;
use crate::font::{CanvasFont, FontBase};
use crate::keywords::{CompositeOp, FillRule};
use crate::lower::{Geometry, Paint, lower, style_paint};
use crate::path::{self, CanvasPath};
use crate::state::{StateStack, Style};
use crate::surface::CanvasSurface;
use crate::text::{TextEngine, TextMetrics, squeeze};
use genet_fonts::FontSet;
use kurbo::{Affine, BezPath, Point, Rect};
use netrender::vello_backends::surface::{SurfaceBatch, SurfaceItem, SurfacePaint};

mod layers;
pub mod pixels;

/// Pending items past this many are applied without waiting for a read.
const FLUSH_ITEMS: usize = 4096;

pub struct Context2d {
    surface: Option<Box<dyn CanvasSurface>>,
    pending: Vec<SurfaceItem>,
    layers: Vec<layers::Layer>,
    pub states: StateStack,
    pub path: CanvasPath,
    pub text: TextEngine,
    /// What relative font sizes resolve against.
    pub font_base: FontBase,
    /// The canvas element's direction, for `direction = "inherit"`.
    pub inherited_rtl: bool,
    /// `alpha: false`: the backing store is opaque black underneath.
    pub opaque: bool,
    /// Items the surface refused (geometry it could not flatten).
    pub refused: usize,
    /// Times a read moved the bitmap off the GPU.
    pub demotions: usize,
    /// HTML's origin-clean flag. Once cleared it stays cleared: a resize or a
    /// new surface does not clean the bitmap's history.
    pub origin_clean: bool,
}

fn finite(values: &[f64]) -> bool {
    values.iter().all(|v| v.is_finite())
}

impl Context2d {
    pub fn new(surface: Option<Box<dyn CanvasSurface>>, fonts: FontSet, opaque: bool) -> Self {
        let mut context = Self {
            surface,
            pending: Vec::new(),
            layers: Vec::new(),
            states: StateStack::default(),
            path: CanvasPath::new(),
            text: TextEngine::new(fonts),
            font_base: FontBase::default(),
            inherited_rtl: false,
            opaque,
            refused: 0,
            demotions: 0,
            origin_clean: true,
        };
        context.clear_bitmap();
        context
    }

    pub fn size(&self) -> (u32, u32) {
        self.surface.as_ref().map_or((0, 0), |s| s.size())
    }

    pub fn generation(&self) -> u64 {
        self.surface.as_ref().map_or(0, |s| s.generation())
    }

    /// The external texture a GPU-backed bitmap paints through.
    pub fn texture_key(&self) -> Option<u64> {
        self.surface.as_ref().and_then(|s| s.texture_key())
    }

    /// Whether the device holding the bitmap was lost.
    pub fn lost(&self) -> bool {
        self.surface.as_ref().is_some_and(|s| s.lost())
    }

    /// Move a GPU-backed bitmap to the CPU before script reads it: the only
    /// way script makes the GPU wait (R11). Drawing state is kept.
    pub fn demote(&mut self) {
        let Some(surface) = &self.surface else {
            return;
        };
        // A lost bitmap stays lost until restored.
        if surface.texture_key().is_none() || surface.lost() {
            return;
        }
        self.flush();
        if let Some(cpu) = self.surface.as_ref().and_then(|s| s.download()) {
            self.surface = Some(Box::new(cpu));
            self.demotions += 1;
        }
    }

    /// A new bitmap (the canvas was resized): state and path reset.
    pub fn replace_surface(&mut self, surface: Option<Box<dyn CanvasSurface>>) {
        self.surface = surface;
        self.pending.clear();
        self.layers.clear();
        self.states.reset();
        self.path.clear();
        self.clear_bitmap();
    }

    /// A new bitmap after device loss: the state (reset at loss) stays.
    pub fn restore_surface(&mut self, surface: Box<dyn CanvasSurface>) {
        self.surface = Some(surface);
        self.pending.clear();
        self.layers.clear();
        self.clear_bitmap();
    }

    /// `reset()`.
    pub fn reset(&mut self) {
        self.pending.clear();
        self.layers.clear();
        self.states.reset();
        self.path.clear();
        self.clear_bitmap();
    }

    /// Transparent black, or opaque black for an opaque context.
    pub fn clear_bitmap(&mut self) {
        let opaque = self.opaque;
        if let Some(surface) = &mut self.surface {
            surface.clear();
            if opaque {
                let (w, h) = surface.size();
                let mut black = vec![0u8; (w * h * 4) as usize];
                black
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .for_each(|px| px[3] = 255);
                // The region is the whole surface and the pixels are valid.
                let _ = surface.write([0, 0, w, h], &black);
            }
        }
    }

    /// Apply every pending item to the pixels.
    pub fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let batch = SurfaceBatch {
            items: std::mem::take(&mut self.pending),
        };
        if let Some(surface) = &mut self.surface {
            match surface.apply(&batch) {
                Ok(report) => self.refused += report.refused.len(),
                Err(_) => self.refused += 1,
            }
        }
    }

    fn push(&mut self, items: Vec<SurfaceItem>) {
        if self.surface.is_none() {
            return;
        }
        if let Some(layer) = self.layers.last_mut() {
            layer.items.extend(items);
            return;
        }
        // A graph paint retains a full output texture until its segment
        // composites. Do not accumulate thousands of such roots under the
        // ordinary path-item limit. Keep each draw and its shadow together.
        let filtered=items.iter().any(|item|matches!(item,SurfaceItem::Draw(draw) if matches!(draw.paint,SurfacePaint::Filtered(_))));
        self.pending.extend(items);
        if filtered || self.pending.len() > FLUSH_ITEMS {
            self.flush();
        }
    }

    fn draw(&mut self, geometry: Geometry, paint: Paint) {
        if self.surface.is_none() {
            return;
        }
        let items = layers::draw_items(
            &self.states.current,
            geometry,
            paint,
            self.size(),
            self.output_rect(),
        );
        self.push_result(items);
    }

    fn fill_paint(&self) -> Paint {
        style_paint(&self.states.current.fill, &self.states.current)
    }

    fn stroke_paint(&self) -> Paint {
        style_paint(&self.states.current.stroke, &self.states.current)
    }

    pub fn ctm(&self) -> Affine {
        self.states.current.transform
    }

    // Transforms. Non-finite arguments are ignored.

    pub fn transform(&mut self, m: [f64; 6]) {
        if finite(&m) {
            let t = &mut self.states.current.transform;
            *t *= Affine::new(m);
        }
    }

    pub fn set_transform(&mut self, m: [f64; 6]) {
        if finite(&m) {
            self.states.current.transform = Affine::new(m);
        }
    }

    pub fn scale(&mut self, x: f64, y: f64) {
        self.transform([x, 0.0, 0.0, y, 0.0, 0.0]);
    }

    pub fn translate(&mut self, x: f64, y: f64) {
        self.transform([1.0, 0.0, 0.0, 1.0, x, y]);
    }

    pub fn rotate(&mut self, angle: f64) {
        if angle.is_finite() {
            let (s, c) = angle.sin_cos();
            self.transform([c, s, -s, c, 0.0, 0.0]);
        }
    }

    // Attributes whose setters validate.

    pub fn set_global_alpha(&mut self, alpha: f64) {
        if (0.0..=1.0).contains(&alpha) {
            self.states.current.global_alpha = alpha;
        }
    }

    pub fn set_composite(&mut self, op: &str) {
        if let Some(op) = CompositeOp::parse(op) {
            self.states.current.composite = op;
        }
    }

    pub fn set_line_width(&mut self, width: f64) {
        if width.is_finite() && width > 0.0 {
            self.states.current.line.width = width;
        }
    }

    pub fn set_miter_limit(&mut self, limit: f64) {
        if limit.is_finite() && limit > 0.0 {
            self.states.current.line.miter_limit = limit;
        }
    }

    pub fn set_shadow_blur(&mut self, blur: f64) {
        if blur.is_finite() && blur >= 0.0 {
            self.states.current.shadow.blur = blur;
        }
    }

    pub fn set_shadow_offset(&mut self, x: Option<f64>, y: Option<f64>) {
        let shadow = &mut self.states.current.shadow;
        if let Some(x) = x.filter(|v| v.is_finite()) {
            shadow.offset_x = x;
        }
        if let Some(y) = y.filter(|v| v.is_finite()) {
            shadow.offset_y = y;
        }
    }

    /// `currentcolor` is black for a context: canvas colours are parsed
    /// without an element's computed colour.
    pub fn parse_color(&self, source: &str) -> Option<Rgba> {
        Rgba::parse(source, Rgba::BLACK)
    }

    pub fn set_style_color(&mut self, stroke: bool, source: &str) {
        if let Some(color) = self.parse_color(source) {
            let style = Style::Color(color);
            if stroke {
                self.states.current.stroke = style;
            } else {
                self.states.current.fill = style;
            }
        }
    }

    pub fn set_shadow_color(&mut self, source: &str) {
        if let Some(color) = self.parse_color(source) {
            self.states.current.shadow.color = color;
        }
    }

    pub fn set_font(&mut self, source: &str) {
        if let Some(font) = CanvasFont::parse(source, self.font_base) {
            let text = &mut self.states.current.text;
            text.stretch = font.stretch;
            text.variant_caps = crate::keywords::FontVariantCaps::Normal;
            text.font = font;
        }
    }

    // Paths.

    pub fn begin_path(&mut self) {
        self.path.clear();
    }

    /// A path argument in device space: the default path, or a `Path2D`
    /// under the current matrix.
    fn device_path(&self, path: Option<&CanvasPath>) -> BezPath {
        match path {
            None => self.path.bez().clone(),
            Some(path) => self.ctm() * path.bez().clone(),
        }
    }

    pub fn fill(&mut self, path: Option<&CanvasPath>, rule: FillRule) {
        let device = self.device_path(path);
        let paint = self.fill_paint();
        self.draw(Geometry::Fill(device, rule.peniko()), paint);
    }

    pub fn stroke(&mut self, path: Option<&CanvasPath>) {
        let device = self.device_path(path);
        let paint = self.stroke_paint();
        self.draw(Geometry::Stroke(device), paint);
    }

    pub fn clip(&mut self, path: Option<&CanvasPath>, rule: FillRule) {
        let device = self.device_path(path);
        self.states.current.push_clip(device, rule);
    }

    pub fn is_point_in_path(
        &self,
        path: Option<&CanvasPath>,
        x: f64,
        y: f64,
        rule: FillRule,
    ) -> bool {
        path::fill_contains(&self.device_path(path), rule, Point::new(x, y))
    }

    pub fn is_point_in_stroke(&self, path: Option<&CanvasPath>, x: f64, y: f64) -> bool {
        let state = &self.states.current;
        path::stroke_contains(
            &self.device_path(path),
            &state.line.kurbo(),
            state.transform,
            Point::new(x, y),
        )
    }

    // Rectangles.

    pub fn fill_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        if finite(&[x, y, w, h]) && w != 0.0 && h != 0.0 {
            let paint = self.fill_paint();
            self.draw(Geometry::Rect(Rect::new(x, y, x + w, y + h).abs()), paint);
        }
    }

    pub fn stroke_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        if !finite(&[x, y, w, h]) || (w == 0.0 && h == 0.0) {
            return;
        }
        let mut rect = CanvasPath::new();
        rect.rect(self.ctm(), x, y, w, h);
        let paint = self.stroke_paint();
        self.draw(Geometry::Stroke(rect.bez().clone()), paint);
    }

    /// Clear to transparent black inside the clip, ignoring filters, shadows,
    /// globalAlpha and the composite operator.
    pub fn clear_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        if !finite(&[x, y, w, h]) || w == 0.0 || h == 0.0 {
            return;
        }
        let state = &self.states.current;
        let mut clearing = state.clone();
        clearing.shadow = Default::default();
        clearing.filter = Default::default();
        clearing.global_alpha = 1.0;
        clearing.composite = CompositeOp::DestinationOut;
        let rect = Rect::new(x, y, x + w, y + h).abs();
        let items = lower(&clearing, Geometry::Rect(rect), Paint::solid(Rgba::BLACK));
        self.push(items);
    }

    // Text.

    pub fn fill_text(&mut self, text: &str, x: f64, y: f64, max_width: Option<f64>) {
        self.text_draw(text, x, y, max_width, false);
    }

    pub fn stroke_text(&mut self, text: &str, x: f64, y: f64, max_width: Option<f64>) {
        self.text_draw(text, x, y, max_width, true);
    }

    fn text_draw(&mut self, text: &str, x: f64, y: f64, max_width: Option<f64>, stroke: bool) {
        if !finite(&[x, y]) {
            return;
        }
        let state = self.states.current.text.clone();
        let placed = self.text.place(&state, text, self.inherited_rtl);
        let Some(placed) = squeeze(placed, max_width) else {
            return;
        };
        let device = self.ctm() * self.text.outline(&placed, x, y);
        if stroke {
            let paint = self.stroke_paint();
            self.draw(Geometry::Stroke(device), paint);
        } else {
            let paint = self.fill_paint();
            self.draw(Geometry::Fill(device, peniko::Fill::NonZero), paint);
        }
    }

    pub fn measure_text(&mut self, text: &str) -> TextMetrics {
        let state = self.states.current.text.clone();
        self.text.measure(&state, text, self.inherited_rtl)
    }
}
