// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Single-run shaping for canvas text: one line, no wrapping, positioned
//! glyphs with the fonts that draw them, and the metrics `measureText`
//! reports. The caller has already replaced newlines and other whitespace
//! as the canvas text preparation algorithm requires.

use crate::{FaceFeature, FontSet};
use kurbo::Rect;
use parley::fontique::Synthesis;
use parley::setting::Tag;
use parley::{
    FontData, FontFamily, FontFeature, FontFeatures, FontStyle, FontWeight, FontWidth, LayoutContext,
    PositionedLayoutItem, StyleProperty,
};
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// What a run is shaped with, already resolved from the canvas `font`
/// shorthand and text attributes.
#[derive(Debug, Clone, PartialEq)]
pub struct RunStyle<'a> {
    /// A CSS `font-family` list.
    pub families: &'a str,
    /// Used font size in pixels.
    pub size: f32,
    pub weight: f32,
    pub italic: bool,
    /// `font-stretch` as a ratio, 1.0 for normal.
    pub width: f32,
    /// Settings applied over the face's `@font-face` defaults.
    pub features: &'a [FaceFeature],
    pub letter_spacing: f32,
    pub word_spacing: f32,
}

impl Default for RunStyle<'_> {
    fn default() -> Self {
        Self {
            families: "sans-serif",
            size: 10.0,
            weight: 400.0,
            italic: false,
            width: 1.0,
            features: &[],
            letter_spacing: 0.0,
            word_spacing: 0.0,
        }
    }
}

/// A font one or more glyphs of the run draw with.
#[derive(Debug, Clone)]
pub struct RunFont {
    pub data: FontData,
    pub size: f32,
    /// Variation coordinates in F2Dot14.
    pub coords: Vec<i16>,
    /// Fake bold or oblique the matcher asked for.
    pub synthesis: Synthesis,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunGlyph {
    /// Index into [`ShapedRun::fonts`].
    pub font: usize,
    pub id: u32,
    /// Origin from the run start, y down, alphabetic baseline at 0.
    pub x: f32,
    pub y: f32,
}

/// Metrics of the first available font, in pixels from the alphabetic
/// baseline, positive upward.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RunMetrics {
    pub font_ascent: f32,
    pub font_descent: f32,
    pub em_ascent: f32,
    pub em_descent: f32,
    pub hanging: f32,
    pub ideographic: f32,
}

#[derive(Debug, Clone, Default)]
pub struct ShapedRun {
    pub advance: f32,
    pub glyphs: Vec<RunGlyph>,
    pub fonts: Vec<RunFont>,
    pub metrics: RunMetrics,
    /// Union of glyph ink, y down, baseline at 0. `None` when nothing inks.
    pub ink: Option<Rect>,
}

/// Owns the layout scratch shaping reuses; pair it with a [`FontSet`].
#[derive(Default)]
pub struct RunShaper {
    layout: LayoutContext<()>,
}

impl std::fmt::Debug for RunShaper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunShaper").finish_non_exhaustive()
    }
}

impl RunShaper {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn shape(&mut self, fonts: &mut FontSet, text: &str, style: &RunStyle<'_>) -> ShapedRun {
        let mut run = ShapedRun {
            metrics: self.first_font_metrics(fonts, style),
            ..ShapedRun::default()
        };
        if text.is_empty() {
            return run;
        }
        let mut layout = self.build(fonts, text, style);
        layout.break_all_lines(None);
        let mut keys: Vec<(u64, u32, u32, Vec<i16>)> = Vec::new();
        for line in layout.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                let source = glyph_run.run();
                let key = (
                    source.font().data.id(),
                    source.font().index,
                    source.font_size().to_bits(),
                    source.normalized_coords().to_vec(),
                );
                let font = keys.iter().position(|k| *k == key).unwrap_or_else(|| {
                    keys.push(key);
                    run.fonts.push(RunFont {
                        data: source.font().clone(),
                        size: source.font_size(),
                        coords: source.normalized_coords().to_vec(),
                        synthesis: source.synthesis(),
                    });
                    run.fonts.len() - 1
                });
                let baseline = glyph_run.baseline();
                for glyph in glyph_run.positioned_glyphs() {
                    run.glyphs.push(RunGlyph {
                        font,
                        id: glyph.id,
                        x: glyph.x,
                        y: glyph.y - baseline,
                    });
                }
                run.advance += glyph_run.advance();
            }
        }
        run.ink = ink_bounds(&run);
        run
    }

    /// Metrics of the first available font: shape a space and read the run.
    fn first_font_metrics(&mut self, fonts: &mut FontSet, style: &RunStyle<'_>) -> RunMetrics {
        let mut layout = self.build(fonts, " ", style);
        layout.break_all_lines(None);
        let metrics = layout.lines().find_map(|line| {
            line.items().find_map(|item| match item {
                PositionedLayoutItem::GlyphRun(run) => Some(*run.run().metrics()),
                PositionedLayoutItem::InlineBox(_) => None,
            })
        });
        let (ascent, descent) = metrics.map_or((style.size * 0.8, style.size * 0.2), |m| (m.ascent, m.descent));
        let total = ascent + descent;
        let em_ascent = if total > 0.0 { style.size * ascent / total } else { style.size };
        RunMetrics {
            font_ascent: ascent,
            font_descent: descent,
            em_ascent,
            em_descent: style.size - em_ascent,
            // Without BASE table support, the conventional fallbacks.
            hanging: ascent * 0.8,
            ideographic: -descent,
        }
    }

    fn build(&mut self, fonts: &mut FontSet, text: &str, style: &RunStyle<'_>) -> parley::Layout<()> {
        let features = merged_features(fonts, style);
        let mut builder = self.layout.ranged_builder(fonts.context_mut(), text, 1.0, false);
        builder.push_default(StyleProperty::FontFamily(FontFamily::Source(Cow::Borrowed(style.families))));
        builder.push_default(StyleProperty::FontSize(style.size));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(style.weight)));
        builder.push_default(StyleProperty::FontStyle(if style.italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        }));
        builder.push_default(StyleProperty::FontWidth(FontWidth::from_ratio(style.width)));
        builder.push_default(StyleProperty::FontFeatures(FontFeatures::List(Cow::Owned(features))));
        if style.letter_spacing != 0.0 {
            builder.push_default(StyleProperty::LetterSpacing(style.letter_spacing));
        }
        if style.word_spacing != 0.0 {
            builder.push_default(StyleProperty::WordSpacing(style.word_spacing));
        }
        builder.build(text)
    }
}

/// Face defaults of the first listed family that has them, then the run's.
fn merged_features(fonts: &FontSet, style: &RunStyle<'_>) -> Vec<FontFeature> {
    let mut merged = BTreeMap::<[u8; 4], u16>::new();
    let first_family = style
        .families
        .split(',')
        .next()
        .map(|family| family.trim().trim_matches(['"', '\'']).to_ascii_lowercase());
    if let Some(defaults) = first_family.and_then(|family| fonts.face_features().get(&family)) {
        merged.extend(defaults.iter().map(|f| (f.tag, f.value)));
    }
    merged.extend(style.features.iter().map(|f| (f.tag, f.value)));
    merged
        .into_iter()
        .map(|(tag, value)| FontFeature::new(Tag::new(&tag), value))
        .collect()
}

fn ink_bounds(run: &ShapedRun) -> Option<Rect> {
    let mut ink: Option<Rect> = None;
    for (index, font) in run.fonts.iter().enumerate() {
        let Ok(font_ref) = FontRef::from_index(font.data.data.data(), font.data.index) else {
            continue;
        };
        let coords: Vec<NormalizedCoord> = font.coords.iter().map(|c| NormalizedCoord::from_bits(*c)).collect();
        let metrics = font_ref.glyph_metrics(Size::new(font.size), LocationRef::new(&coords));
        for glyph in run.glyphs.iter().filter(|g| g.font == index) {
            let Some(b) = metrics.bounds(GlyphId::new(glyph.id)) else {
                continue;
            };
            if b.x_min >= b.x_max || b.y_min >= b.y_max {
                continue;
            }
            let (x, y) = (f64::from(glyph.x), f64::from(glyph.y));
            let rect = Rect::new(
                x + f64::from(b.x_min),
                y - f64::from(b.y_max),
                x + f64::from(b.x_max),
                y - f64::from(b.y_min),
            );
            ink = Some(ink.map_or(rect, |ink| ink.union(rect)));
        }
    }
    ink
}
