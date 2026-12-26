use std::sync::atomic::{AtomicU64, Ordering};

use livery::values::FontLength;

use super::*;

const WATER: char = '\u{6c34}';

static NEXT_TEXT_SYSTEM: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FontState {
    system: u64,
    generation: u64,
}

pub(super) fn next_text_system() -> u64 {
    NEXT_TEXT_SYSTEM.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct FontBoxMetrics {
    pub(super) font_size: f32,
    pub(super) ascent: f32,
    pub(super) descent: f32,
    pub(super) line_gap: f32,
    pub(super) x_height: f32,
    pub(super) cap_height: f32,
    pub(super) underline: Option<f32>,
    pub(super) underline_depth: Option<f32>,
}

impl FontBoxMetrics {
    fn new(font_size: f32, measured: Option<genet_fonts::FontMetrics>) -> Self {
        let Some(measured) = measured else {
            return Self {
                font_size,
                ascent: font_size * 0.8,
                descent: font_size * 0.2,
                line_gap: 0.0,
                x_height: font_size * 0.5,
                cap_height: font_size * 0.8,
                underline: None,
                underline_depth: None,
            };
        };
        let height =
            |value: Option<f32>| value.filter(|height| height.is_finite() && *height > 0.0);
        Self {
            font_size,
            ascent: measured.ascent,
            descent: measured.descent,
            line_gap: measured.line_gap,
            x_height: height(measured.x_height).unwrap_or(font_size * 0.5),
            cap_height: height(measured.cap_height).unwrap_or(measured.ascent),
            underline: height(measured.underline_thickness),
            underline_depth: measured.underline_depth.filter(|depth| depth.is_finite()),
        }
    }
}

impl TextSystem {
    /// The width of a text that is set in one line.
    pub(crate) fn line_width(&mut self, text: &str, style: &ComputedValues) -> f32 {
        let span = SourceSpan {
            first_letter: false,
            kind: SpanKind::Generated(None),
            source: None::<u8>,
            owners: Vec::new(),
            style: style.clone(),
            range: 0..text.len(),
        };
        let most = Some(IntrinsicSizeKind::MaxContent);
        let boxes = &HashMap::new();
        let shaped = self.shape(
            text,
            &[span],
            &[],
            boxes,
            false,
            f32::INFINITY,
            style,
            None,
            most,
        );
        shaped.content_inline_extent
    }

    pub(crate) fn font_state(&self) -> FontState {
        FontState {
            system: self.id,
            generation: self.font_generation,
        }
    }

    pub(crate) fn font_length(&mut self, style: &ComputedValues, length: FontLength) -> f32 {
        match length {
            FontLength::Size => crate::paint::used_font_size(style),
            FontLength::LineHeight => used_line_height(style, self.alphabetic_box_metrics(style)),
            FontLength::ZeroAdvance => self.ch_advance(style),
            FontLength::CapHeight => self.alphabetic_box_metrics(style).cap_height,
            FontLength::XHeight => self.alphabetic_box_metrics(style).x_height,
            FontLength::IdeographAdvance => self.unit_advance(WATER, 1.0, style),
        }
    }

    fn sample(
        &mut self,
        text: &str,
        style: &ComputedValues,
        extra: impl IntoIterator<Item = StyleProperty<'static, Brush>>,
    ) -> parley::Layout<Brush> {
        let mut builder = self.worker.layout_context.ranged_builder(
            self.worker.fonts.context_mut(),
            text,
            1.0,
            true,
        );
        fonts::visit(style, |property| {
            builder.push_default(property.owned().parley());
        });
        for property in extra {
            builder.push_default(property);
        }
        self.shaping_stats.layout_builds = self.shaping_stats.layout_builds.saturating_add(1);
        self.shaping_stats.metric_layout_builds =
            self.shaping_stats.metric_layout_builds.saturating_add(1);
        let mut layout = builder.build(text);
        layout.break_all_lines(None);
        layout
    }

    pub(super) fn ch_advance(&mut self, style: &ComputedValues) -> f32 {
        self.unit_advance('0', 0.5, style)
    }

    fn unit_advance(&mut self, character: char, share: f32, style: &ComputedValues) -> f32 {
        self.cached_advance(character, share, style, |text| {
            let layout = text.sample(character.encode_utf8(&mut [0; 4]), style, None);
            first_run(&layout, |run| {
                run.glyphs()
                    .all(|glyph| glyph.id != 0)
                    .then(|| run.advance())
            })
        })
    }

    fn cached_advance(
        &mut self,
        character: char,
        share: f32,
        style: &ComputedValues,
        measure: impl FnOnce(&mut Self) -> Option<f32>,
    ) -> f32 {
        let key = (FontKey::of(style), character);
        if let Some(advance) = self.advances.get(&key) {
            return *advance;
        }
        let advance = measure(self)
            .filter(|advance| advance.is_finite() && *advance > 0.0)
            .unwrap_or(crate::paint::used_font_size(style) * share);
        self.advances.insert(key, advance);
        advance
    }

    pub(super) fn box_metrics(&mut self, style: &ComputedValues) -> FontBoxMetrics {
        let mut metrics = self.alphabetic_box_metrics(style);
        if self
            .line_central_baseline
            .unwrap_or_else(|| prepared::line_central_baseline(style))
        {
            let half = (metrics.ascent + metrics.descent) / 2.0;
            metrics.ascent = half;
            metrics.descent = half;
        }
        metrics
    }

    fn alphabetic_box_metrics(&mut self, style: &ComputedValues) -> FontBoxMetrics {
        let key = FontKey::of(style);
        if let Some(metrics) = self.box_metrics.get(&key) {
            return *metrics;
        }
        let font_size = crate::paint::used_font_size(style);
        let measured = fonts::first_available(&mut self.worker.fonts, style)
            .or_else(|| self.fallback_metrics(style));
        let metrics = FontBoxMetrics::new(font_size, measured);
        self.box_metrics.insert(key, metrics);
        metrics
    }

    fn fallback_metrics(&mut self, style: &ComputedValues) -> Option<genet_fonts::FontMetrics> {
        first_run(&self.sample("x", style, None), |run| {
            let metrics = run.run().metrics();
            Some(genet_fonts::FontMetrics {
                ascent: metrics.ascent,
                descent: metrics.descent,
                line_gap: metrics.leading,
                x_height: metrics.x_height,
                cap_height: metrics.cap_height,
                underline_thickness: Some(metrics.underline_size),
                underline_depth: Some(-metrics.underline_offset),
            })
        })
    }

    pub(crate) fn line_box(&mut self, style: &ComputedValues) -> (f32, f32) {
        let metrics = self.box_metrics(style);
        let (above, below) = leading_extent(
            metrics.ascent,
            metrics.descent,
            used_line_height(style, metrics),
        );
        (above, above + below)
    }

    pub(super) fn space_advance(&mut self, style: &ComputedValues) -> f32 {
        self.cached_advance(' ', 0.5, style, |text| {
            first_run(&text.sample("0 0", style, None), |run| {
                run.run()
                    .clusters()
                    .find(|cluster| cluster.text_range() == (1..2))
                    .map(|cluster| cluster.advance())
            })
        })
    }

    pub(super) fn character_advance(&mut self, character: char, style: &ComputedValues) -> f32 {
        let features = FontFeatures::List(Cow::Owned(fonts::features(style)));
        let letter_spacing = spacing_px(style.letter_spacing, crate::paint::used_font_size(style));
        let extra = [StyleProperty::FontFeatures(features)]
            .into_iter()
            .chain(letter_spacing.map(StyleProperty::LetterSpacing));
        let layout = self.sample(&character.to_string(), style, extra);
        first_run(&layout, |run| Some(run.advance()))
            .filter(|advance| advance.is_finite() && *advance > 0.0)
            .unwrap_or(0.0)
    }
}

fn first_run<T>(
    layout: &parley::Layout<Brush>,
    read: impl Fn(&parley::GlyphRun<'_, Brush>) -> Option<T>,
) -> Option<T> {
    layout.lines().next().and_then(|line| {
        line.items().find_map(|item| match item {
            PositionedLayoutItem::GlyphRun(run) => read(&run),
            PositionedLayoutItem::InlineBox(_) => None,
        })
    })
}
