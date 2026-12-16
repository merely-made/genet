// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Single-run shaping for canvas text: one line, no wrapping, positioned
//! glyphs with the fonts that draw them, and the metrics `measureText`
//! reports. The caller has already replaced the whitespace the canvas text
//! preparation algorithm names.

use crate::{FaceFeature, FontSet};
use kurbo::Rect;
use parley::fontique::{Attributes, Language, QueryFamily, QueryStatus, Synthesis};
use parley::setting::Tag;
use parley::{
    FontData, FontFamily, FontFamilyName, FontFeature, FontFeatures, FontStyle, FontWeight, FontWidth,
    LayoutContext, PositionedLayoutItem, StyleProperty,
};
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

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
    /// Settings applied over the face's `@font-face` defaults, after the
    /// letter-spacing ligature rule: kerning, caps and the like.
    pub features: &'a [FaceFeature],
    pub letter_spacing: f32,
    pub word_spacing: f32,
    /// Paragraph direction (canvas `direction`, already resolved).
    pub rtl: bool,
    /// BCP 47 language for glyph selection (canvas `lang`).
    pub locale: Option<&'a str>,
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
            rtl: false,
            locale: None,
        }
    }
}

/// A font one or more glyphs of the run draw with.
#[derive(Debug, Clone)]
pub struct RunFont {
    pub data: FontData,
    pub size: f32,
    /// Variation coordinates in F2Dot14, shared with the outline cache key.
    pub coords: Arc<[i16]>,
    /// Fake bold or oblique the matcher asked for; the caller applies it.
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
}

type MetricsKey = (u64, String, [u32; 3], bool);

/// Owns the layout scratch and the first-font metrics cache; pair it with
/// one [`FontSet`]. The cache keys on the set's generation, so register
/// fonts through `FontSet`'s methods, not through `context_mut`.
#[derive(Default)]
pub struct RunShaper {
    layout: LayoutContext<()>,
    metrics: HashMap<MetricsKey, RunMetrics>,
}

impl std::fmt::Debug for RunShaper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunShaper")
            .field("cached_metrics", &self.metrics.len())
            .finish_non_exhaustive()
    }
}

const METRICS_CACHE: usize = 256;

impl RunShaper {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn shape(&mut self, fonts: &mut FontSet, text: &str, style: &RunStyle<'_>) -> ShapedRun {
        let mut run = ShapedRun {
            metrics: self.metrics(fonts, style),
            ..ShapedRun::default()
        };
        if text.is_empty() {
            return run;
        }
        let mut layout = self.build(fonts, text, style);
        layout.break_all_lines(None);
        // A mandatory break the caller left in splits lines; lay them end to end.
        let mut line_x = 0.0;
        for line in layout.lines() {
            let mut line_advance = 0.0;
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                let source = glyph_run.run();
                let (data, size, coords) = (source.font(), source.font_size(), source.normalized_coords());
                let font = run
                    .fonts
                    .iter()
                    .position(|f| {
                        f.data.data.id() == data.data.id()
                            && f.data.index == data.index
                            && f.size == size
                            && *f.coords == *coords
                    })
                    .unwrap_or_else(|| {
                        run.fonts.push(RunFont {
                            data: data.clone(),
                            size,
                            coords: coords.into(),
                            synthesis: source.synthesis(),
                        });
                        run.fonts.len() - 1
                    });
                let baseline = glyph_run.baseline();
                for glyph in glyph_run.positioned_glyphs() {
                    run.glyphs.push(RunGlyph {
                        font,
                        id: glyph.id,
                        x: line_x + glyph.x,
                        y: glyph.y - baseline,
                    });
                }
                line_advance += glyph_run.advance();
            }
            line_x += line_advance;
        }
        run.advance = line_x;
        run
    }

    /// Metrics of the first available font: the first family in the list,
    /// matched on weight, style and width, that the collection holds.
    pub fn metrics(&mut self, fonts: &mut FontSet, style: &RunStyle<'_>) -> RunMetrics {
        let key = (
            fonts.generation(),
            style.families.to_owned(),
            [style.size.to_bits(), style.weight.to_bits(), style.width.to_bits()],
            style.italic,
        );
        if let Some(metrics) = self.metrics.get(&key) {
            return *metrics;
        }
        let metrics = first_font_metrics(fonts, style);
        if self.metrics.len() >= METRICS_CACHE {
            self.metrics.clear();
        }
        self.metrics.insert(key, metrics);
        metrics
    }

    fn build(&mut self, fonts: &mut FontSet, text: &str, style: &RunStyle<'_>) -> parley::Layout<()> {
        let features = merged_features(fonts, style);
        let family = match default_text_face(fonts, style) {
            Some(name) => FontFamily::Single(FontFamilyName::Named(Cow::Owned(name))),
            None => FontFamily::Source(Cow::Borrowed(style.families)),
        };
        let mut builder = self.layout.ranged_builder(fonts.context_mut(), text, 1.0, false);
        builder.set_base_level(Some(u8::from(style.rtl)));
        builder.push_default(StyleProperty::FontFamily(family));
        builder.push_default(StyleProperty::FontSize(style.size));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(style.weight)));
        builder.push_default(StyleProperty::FontStyle(font_style(style)));
        builder.push_default(StyleProperty::FontWidth(FontWidth::from_ratio(style.width)));
        builder.push_default(StyleProperty::FontFeatures(FontFeatures::List(Cow::Owned(features))));
        if let Some(locale) = style.locale.and_then(|l| Language::parse(l).ok()) {
            builder.push_default(StyleProperty::Locale(Some(locale)));
        }
        if style.letter_spacing != 0.0 {
            builder.push_default(StyleProperty::LetterSpacing(style.letter_spacing));
        }
        if style.word_spacing != 0.0 {
            builder.push_default(StyleProperty::WordSpacing(style.word_spacing));
        }
        builder.build(text)
    }
}

fn font_style(style: &RunStyle<'_>) -> FontStyle {
    if style.italic { FontStyle::Italic } else { FontStyle::Normal }
}

fn families<'a>(style: &RunStyle<'a>) -> impl Iterator<Item = FontFamilyName<'a>> + 'a {
    FontFamilyName::parse_css_list(style.families).filter_map(Result::ok)
}

/// Parley appends its emoji generic to emoji-capable clusters, including
/// ordinary digits, before trying script fallback. Give an otherwise empty
/// stack the platform's normal text face first. Other scripts and emoji still
/// use Parley's per-cluster fallback when that face lacks their glyphs.
#[cfg(target_os = "linux")]
fn default_text_face(fonts: &mut FontSet, style: &RunStyle<'_>) -> Option<String> {
    use parley::fontique::{FallbackKey, Script};

    let collection = &mut fonts.context_mut().collection;
    if families(style).any(|family| match family {
        FontFamilyName::Named(name) => collection.family_id(&name).is_some(),
        FontFamilyName::Generic(_) => true,
    }) {
        return None;
    }
    let common = FallbackKey::new(Script::from_bytes(*b"Zyyy"), None);
    let id = collection.fallback_families(common).next()?;
    collection.family_name(id).map(str::to_owned)
}

#[cfg(not(target_os = "linux"))]
fn default_text_face(_fonts: &mut FontSet, _style: &RunStyle<'_>) -> Option<String> {
    None
}

fn first_font_metrics(fonts: &mut FontSet, style: &RunStyle<'_>) -> RunMetrics {
    let mut first = None;
    let names: Vec<_> = match default_text_face(fonts, style) {
        Some(name) => vec![FontFamilyName::Named(Cow::Owned(name))],
        None => families(style).collect(),
    };
    let context = fonts.context_mut();
    let mut query = context.collection.query(&mut context.source_cache);
    query.set_families(names.iter().map(|name| match name {
        FontFamilyName::Named(name) => QueryFamily::Named(name),
        FontFamilyName::Generic(generic) => QueryFamily::Generic(*generic),
    }));
    query.set_attributes(Attributes::new(
        FontWidth::from_ratio(style.width),
        font_style(style),
        FontWeight::new(style.weight),
    ));
    query.matches_with(|font| {
        first = Some((font.blob.clone(), font.index));
        QueryStatus::Stop
    });
    let read = first.and_then(|(blob, index)| {
        let font = FontRef::from_index(blob.data(), index).ok()?;
        let m = font.metrics(Size::new(style.size), LocationRef::default());
        Some((m.ascent, -m.descent))
    });
    let (ascent, descent) = read.unwrap_or((style.size * 0.8, style.size * 0.2));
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

/// Face defaults of the first listed family, the letter-spacing rule (CSS
/// turns optional ligatures off under non-zero spacing), then the run's own.
fn merged_features(fonts: &FontSet, style: &RunStyle<'_>) -> Vec<FontFeature> {
    let mut merged = BTreeMap::<[u8; 4], u16>::new();
    if let Some(FontFamilyName::Named(family)) = families(style).next()
        && let Some(defaults) = fonts.face_features().get(&family.to_ascii_lowercase())
    {
        merged.extend(defaults.iter().map(|f| (f.tag, f.value)));
    }
    if style.letter_spacing.abs() > f32::EPSILON {
        for tag in [*b"liga", *b"clig", *b"dlig", *b"hlig", *b"calt"] {
            merged.insert(tag, 0);
        }
    }
    merged.extend(style.features.iter().map(|f| (f.tag, f.value)));
    merged
        .into_iter()
        .map(|(tag, value)| FontFeature::new(Tag::new(&tag), value))
        .collect()
}

/// Union of glyph ink, y down, baseline at 0; `None` when nothing inks.
/// Outline fonts only: bitmap glyphs and synthesis are not included.
pub fn ink_bounds(run: &ShapedRun) -> Option<Rect> {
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
