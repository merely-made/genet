// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Canvas text: shaping through `genet-fonts`, alignment, baselines,
//! `maxWidth` squeezing, glyph outlines and `TextMetrics`.

use crate::font::FontStyle;
use crate::keywords::{Direction, FontKerning, FontVariantCaps, TextAlign, TextBaseline};
use crate::state::TextState;
use genet_fonts::{
    FaceFeature, FontSet, GlyphOutlines, OutlineLimits, RunMetrics, RunShaper, RunStyle, ShapedRun,
    ink_bounds,
};
use kurbo::{Affine, BezPath};

/// `TextMetrics`, in CSS pixels relative to the alignment point.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TextMetrics {
    pub width: f64,
    pub actual_left: f64,
    pub actual_right: f64,
    pub font_ascent: f64,
    pub font_descent: f64,
    pub actual_ascent: f64,
    pub actual_descent: f64,
    pub em_ascent: f64,
    pub em_descent: f64,
    pub hanging_baseline: f64,
    pub alphabetic_baseline: f64,
    pub ideographic_baseline: f64,
}

/// Shapes and outlines text for one context.
pub struct TextEngine {
    pub fonts: FontSet,
    shaper: RunShaper,
    outlines: GlyphOutlines,
}

/// A shaped run placed relative to the alignment point.
pub struct PlacedRun {
    pub run: ShapedRun,
    /// Offset of the run's start from the alignment point, before squeezing.
    pub dx: f64,
    /// Height of the `textBaseline` line above the alphabetic baseline.
    pub baseline: f64,
    /// Horizontal squeeze for `maxWidth`.
    pub scale_x: f64,
}

/// ASCII whitespace becomes U+0020, as the text preparation algorithm says.
pub fn prepare(text: &str) -> String {
    text.chars()
        .map(|c| {
            if matches!(c, '\t' | '\n' | '\u{c}' | '\r') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

fn features(state: &TextState) -> Vec<FaceFeature> {
    let on = |tag: &[u8; 4]| FaceFeature {
        tag: *tag,
        value: 1,
    };
    let mut out = Vec::new();
    let caps = if state.font.small_caps && state.variant_caps == FontVariantCaps::Normal {
        FontVariantCaps::SmallCaps
    } else {
        state.variant_caps
    };
    match caps {
        FontVariantCaps::Normal => {},
        FontVariantCaps::SmallCaps => out.push(on(b"smcp")),
        FontVariantCaps::AllSmallCaps => out.extend([on(b"smcp"), on(b"c2sc")]),
        FontVariantCaps::PetiteCaps => out.push(on(b"pcap")),
        FontVariantCaps::AllPetiteCaps => out.extend([on(b"pcap"), on(b"c2pc")]),
        FontVariantCaps::Unicase => out.push(on(b"unic")),
        FontVariantCaps::TitlingCaps => out.push(on(b"titl")),
    }
    if state.kerning == FontKerning::None {
        out.push(FaceFeature {
            tag: *b"kern",
            value: 0,
        });
    }
    out
}

impl TextEngine {
    pub fn new(fonts: FontSet) -> Self {
        Self {
            fonts,
            shaper: RunShaper::new(),
            outlines: GlyphOutlines::new(OutlineLimits::default()),
        }
    }

    /// Shape `text` under `state`; `inherited_rtl` resolves `inherit`.
    pub fn place(&mut self, state: &TextState, text: &str, inherited_rtl: bool) -> PlacedRun {
        let rtl = match state.direction {
            Direction::Ltr => false,
            Direction::Rtl => true,
            Direction::Inherit => inherited_rtl,
        };
        let features = features(state);
        let locale = (state.lang != "inherit" && !state.lang.is_empty()).then_some(&*state.lang);
        let style = RunStyle {
            families: &state.font.families,
            size: state.font.size as f32,
            weight: f32::from(state.font.weight),
            italic: state.font.style != FontStyle::Normal,
            width: state.stretch.ratio(),
            features: &features,
            letter_spacing: state.letter_spacing.1 as f32,
            word_spacing: state.word_spacing.1 as f32,
            rtl,
            locale,
        };
        let run = self.shaper.shape(&mut self.fonts, &prepare(text), &style);
        let width = f64::from(run.advance);
        let left = matches!(
            (state.align, rtl),
            (TextAlign::Left, _) | (TextAlign::Start, false) | (TextAlign::End, true)
        );
        let dx = match state.align {
            TextAlign::Center => -width / 2.0,
            _ if left => 0.0,
            _ => -width,
        };
        PlacedRun {
            baseline: baseline_height(&run.metrics, state.baseline),
            run,
            dx,
            scale_x: 1.0,
        }
    }

    /// The user-space outline of a placed run drawn at (x, y).
    pub fn outline(&mut self, placed: &PlacedRun, x: f64, y: f64) -> BezPath {
        let mut path = BezPath::new();
        let origin = Affine::translate((x, y + placed.baseline))
            * Affine::scale_non_uniform(placed.scale_x, 1.0);
        for glyph in &placed.run.glyphs {
            let font = &placed.run.fonts[glyph.font];
            let Some(outline) = self.outlines.glyph(font, glyph.id) else {
                continue;
            };
            let skew = font.synthesis.skew().map_or(Affine::IDENTITY, |deg| {
                Affine::skew(-f64::from(deg).to_radians().tan(), 0.0)
            });
            let t = origin
                * Affine::translate((placed.dx + f64::from(glyph.x), f64::from(glyph.y)))
                * skew
                * Affine::scale(outline.scale);
            path.extend(outline.path.elements().iter().map(|el| t * *el));
        }
        path
    }

    pub fn measure(&mut self, state: &TextState, text: &str, inherited_rtl: bool) -> TextMetrics {
        let placed = self.place(state, text, inherited_rtl);
        let m = placed.run.metrics;
        let h = placed.baseline;
        let f = |v: f32| f64::from(v);
        let ink = ink_bounds(&placed.run).unwrap_or_default();
        TextMetrics {
            width: f(placed.run.advance),
            actual_left: -(ink.x0 + placed.dx),
            actual_right: ink.x1 + placed.dx,
            font_ascent: f(m.font_ascent) - h,
            font_descent: f(m.font_descent) + h,
            actual_ascent: -ink.y0 - h,
            actual_descent: ink.y1 + h,
            em_ascent: f(m.em_ascent) - h,
            em_descent: f(m.em_descent) + h,
            hanging_baseline: f(m.hanging) - h,
            alphabetic_baseline: -h,
            ideographic_baseline: f(m.ideographic) - h,
        }
    }
}

/// The height of a `textBaseline` line above the alphabetic baseline.
fn baseline_height(m: &RunMetrics, baseline: TextBaseline) -> f64 {
    let f = |v: f32| f64::from(v);
    match baseline {
        TextBaseline::Top => f(m.em_ascent),
        TextBaseline::Hanging => f(m.hanging),
        TextBaseline::Middle => (f(m.em_ascent) - f(m.em_descent)) / 2.0,
        TextBaseline::Alphabetic => 0.0,
        TextBaseline::Ideographic => f(m.ideographic),
        TextBaseline::Bottom => -f(m.em_descent),
    }
}

/// Apply `maxWidth`: `None` draws nothing (zero, negative or NaN).
pub fn squeeze(mut placed: PlacedRun, max_width: Option<f64>) -> Option<PlacedRun> {
    if let Some(max) = max_width {
        if max.is_nan() || max <= 0.0 {
            return None;
        }
        let width = f64::from(placed.run.advance);
        if width > max {
            placed.scale_x = max / width;
        }
    }
    Some(placed)
}
