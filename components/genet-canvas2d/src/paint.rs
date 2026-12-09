// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! `CanvasGradient` and `CanvasPattern`.

use crate::color::Rgba;
use kurbo::{Affine, Point};
use netrender::vello_backends::surface::SurfacePixmap;
use std::f64::consts::TAU;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GradientKind {
    Linear {
        from: Point,
        to: Point,
    },
    Radial {
        from: Point,
        r0: f64,
        to: Point,
        r1: f64,
    },
    Conic {
        center: Point,
        angle: f64,
    },
}

/// `addColorStop` threw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopError {
    /// The offset is outside 0..=1: `IndexSizeError`.
    IndexSize,
    /// The colour did not parse: `SyntaxError`.
    Syntax,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CanvasGradient {
    pub kind: GradientKind,
    /// Sorted by offset; equal offsets keep insertion order.
    stops: Vec<(f64, Rgba)>,
}

impl CanvasGradient {
    pub fn new(kind: GradientKind) -> Self {
        Self {
            kind,
            stops: Vec::new(),
        }
    }

    /// `addColorStop`.
    ///
    /// # Errors
    /// `IndexSize` for an offset outside 0..=1, `Syntax` for a bad colour.
    pub fn add_color_stop(&mut self, offset: f64, color: &str) -> Result<(), StopError> {
        if !(0.0..=1.0).contains(&offset) {
            return Err(StopError::IndexSize);
        }
        let color = Rgba::parse(color, Rgba::BLACK).ok_or(StopError::Syntax)?;
        let at = self.stops.partition_point(|(o, _)| *o <= offset);
        self.stops.insert(at, (offset, color));
        Ok(())
    }

    /// Add a parsed stop; offsets outside 0..=1 are ignored.
    pub fn push_stop(&mut self, offset: f64, color: Rgba) {
        if (0.0..=1.0).contains(&offset) {
            let at = self.stops.partition_point(|(o, _)| *o <= offset);
            self.stops.insert(at, (offset, color));
        }
    }

    pub fn stops(&self) -> &[(f64, Rgba)] {
        &self.stops
    }

    /// The paint, or `None` when the gradient paints nothing (transparent
    /// black): no stops, or degenerate geometry.
    pub fn to_peniko(&self) -> Option<peniko::Gradient> {
        if self.stops.is_empty() {
            return None;
        }
        let gradient = match self.kind {
            GradientKind::Linear { from, to } => {
                if from == to {
                    return None;
                }
                peniko::Gradient::new_linear(from, to)
            },
            GradientKind::Radial { from, r0, to, r1 } => {
                if from == to && r0 == r1 {
                    return None;
                }
                peniko::Gradient::new_two_point_radial(from, r0 as f32, to, r1 as f32)
            },
            GradientKind::Conic { center, angle } => {
                let start = angle.rem_euclid(TAU) as f32;
                peniko::Gradient::new_sweep(center, start, start + TAU as f32)
            },
        };
        let stops: Vec<(f32, peniko::Color)> = self
            .stops
            .iter()
            .map(|(o, c)| (*o as f32, c.to_peniko()))
            .collect();
        Some(gradient.with_stops(&stops[..]))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repetition {
    Repeat,
    RepeatX,
    RepeatY,
    NoRepeat,
}

impl Repetition {
    /// The `createPattern` repetition argument; the empty string repeats.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "" | "repeat" => Some(Self::Repeat),
            "repeat-x" => Some(Self::RepeatX),
            "repeat-y" => Some(Self::RepeatY),
            "no-repeat" => Some(Self::NoRepeat),
            _ => None,
        }
    }

    pub fn repeats(self) -> (bool, bool) {
        match self {
            Self::Repeat => (true, true),
            Self::RepeatX => (true, false),
            Self::RepeatY => (false, true),
            Self::NoRepeat => (false, false),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CanvasPattern {
    /// A snapshot of the source image, premultiplied.
    pub image: Arc<SurfacePixmap>,
    pub repetition: Repetition,
    /// `setTransform` on the pattern, applied before the context's matrix.
    pub transform: Affine,
}

impl CanvasPattern {
    pub fn new(image: Arc<SurfacePixmap>, repetition: Repetition) -> Self {
        Self {
            image,
            repetition,
            transform: Affine::IDENTITY,
        }
    }
}
