// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! The drawing state and its save stack.

use crate::color::Rgba;
use crate::font::CanvasFont;
use crate::keywords::{
    CompositeOp, Direction, FillRule, FontKerning, FontStretch, FontVariantCaps, LineCap, LineJoin,
    SmoothingQuality, TextAlign, TextBaseline, TextRendering,
};
use crate::paint::{CanvasGradient, CanvasPattern};
use kurbo::{Affine, BezPath};
use std::sync::Arc;

/// A fill or stroke style.
#[derive(Debug, Clone)]
pub enum Style {
    Color(Rgba),
    Gradient(Arc<CanvasGradient>),
    Pattern(Arc<CanvasPattern>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct LineStyle {
    pub width: f64,
    pub cap: LineCap,
    pub join: LineJoin,
    pub miter_limit: f64,
    /// Even-length: an odd list is doubled when set.
    pub dash: Arc<[f64]>,
    pub dash_offset: f64,
}

impl Default for LineStyle {
    fn default() -> Self {
        Self {
            width: 1.0,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 10.0,
            dash: Arc::from([]),
            dash_offset: 0.0,
        }
    }
}

impl LineStyle {
    /// `setLineDash`: ignored unless every value is finite and non-negative.
    pub fn set_dash(&mut self, segments: &[f64]) -> bool {
        if segments.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return false;
        }
        let mut dash = segments.to_vec();
        if dash.len() % 2 == 1 {
            dash.extend_from_slice(segments);
        }
        self.dash = dash.into();
        true
    }

    pub fn kurbo(&self) -> kurbo::Stroke {
        let join = match self.join {
            LineJoin::Round => kurbo::Join::Round,
            LineJoin::Bevel => kurbo::Join::Bevel,
            LineJoin::Miter => kurbo::Join::Miter,
        };
        let cap = match self.cap {
            LineCap::Butt => kurbo::Cap::Butt,
            LineCap::Round => kurbo::Cap::Round,
            LineCap::Square => kurbo::Cap::Square,
        };
        let stroke = kurbo::Stroke::new(self.width)
            .with_join(join)
            .with_caps(cap)
            .with_miter_limit(self.miter_limit);
        // An all-zero pattern draws as solid.
        if self.dash.iter().any(|v| *v > 0.0) {
            stroke.with_dashes(self.dash_offset, self.dash.iter().copied())
        } else {
            stroke
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub offset_x: f64,
    pub offset_y: f64,
    pub blur: f64,
    pub color: Rgba,
}

impl Default for Shadow {
    fn default() -> Self {
        Self {
            offset_x: 0.0,
            offset_y: 0.0,
            blur: 0.0,
            color: Rgba::TRANSPARENT,
        }
    }
}

impl Shadow {
    /// Whether shadows are drawn at all.
    pub fn is_drawn(&self) -> bool {
        !self.color.is_transparent()
            && (self.blur != 0.0 || self.offset_x != 0.0 || self.offset_y != 0.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextState {
    pub font: CanvasFont,
    pub align: TextAlign,
    pub baseline: TextBaseline,
    pub direction: Direction,
    /// Serialized as set, applied in pixels.
    pub letter_spacing: (String, f64),
    pub word_spacing: (String, f64),
    pub kerning: FontKerning,
    pub stretch: FontStretch,
    pub variant_caps: FontVariantCaps,
    pub rendering: TextRendering,
    pub lang: String,
}

impl Default for TextState {
    fn default() -> Self {
        Self {
            font: CanvasFont::default(),
            align: TextAlign::Start,
            baseline: TextBaseline::Alphabetic,
            direction: Direction::Inherit,
            letter_spacing: ("0px".to_owned(), 0.0),
            word_spacing: ("0px".to_owned(), 0.0),
            kerning: FontKerning::Auto,
            stretch: FontStretch::Normal,
            variant_caps: FontVariantCaps::Normal,
            rendering: TextRendering::Auto,
            lang: "inherit".to_owned(),
        }
    }
}

/// One device-space clip region; a state's clips intersect.
#[derive(Debug, Clone)]
pub struct Clip {
    pub path: BezPath,
    pub rule: FillRule,
}

#[derive(Debug, Clone)]
pub struct DrawingState {
    pub transform: Affine,
    pub fill: Style,
    pub stroke: Style,
    pub line: LineStyle,
    pub shadow: Shadow,
    pub global_alpha: f64,
    pub composite: CompositeOp,
    pub image_smoothing: bool,
    pub smoothing_quality: SmoothingQuality,
    pub filter: crate::filter::Filter,
    /// Shared so `save` is cheap; `clip` copies on write.
    pub clips: Arc<Vec<Clip>>,
    pub text: TextState,
}

impl Default for DrawingState {
    fn default() -> Self {
        Self {
            transform: Affine::IDENTITY,
            fill: Style::Color(Rgba::BLACK),
            stroke: Style::Color(Rgba::BLACK),
            line: LineStyle::default(),
            shadow: Shadow::default(),
            global_alpha: 1.0,
            composite: CompositeOp::SourceOver,
            image_smoothing: true,
            smoothing_quality: SmoothingQuality::Low,
            filter: Default::default(),
            clips: Arc::new(Vec::new()),
            text: TextState::default(),
        }
    }
}

impl DrawingState {
    pub fn push_clip(&mut self, path: BezPath, rule: FillRule) {
        Arc::make_mut(&mut self.clips).push(Clip { path, rule });
    }

    pub fn transform_is_invertible(&self) -> bool {
        let det = self.transform.determinant();
        det.is_finite() && det != 0.0
    }
}

/// The current state and the stack `save` pushes it on.
#[derive(Debug, Clone, Default)]
pub struct StateStack {
    pub current: DrawingState,
    saved: Vec<DrawingState>,
}

/// Saves past this depth are ignored, as engines bound the stack.
pub const MAX_SAVE_DEPTH: usize = 1 << 16;

impl StateStack {
    pub fn save(&mut self) {
        if self.saved.len() < MAX_SAVE_DEPTH {
            self.saved.push(self.current.clone());
        }
    }

    pub fn restore(&mut self) {
        if let Some(state) = self.saved.pop() {
            self.current = state;
        }
    }

    pub fn reset(&mut self) {
        self.saved.clear();
        self.current = DrawingState::default();
    }

    pub fn depth(&self) -> usize {
        self.saved.len()
    }
}
