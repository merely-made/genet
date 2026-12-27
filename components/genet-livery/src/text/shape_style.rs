use livery::ComputedValues;
use livery::values::{TextOrientation as CssTextOrientation, WritingMode};
use parley::setting::Tag;
use parley::{FontFeature, FontFeatures, StyleProperty, TextOrientation};

use super::fonts::{self, FontKey};
use super::spacing_px;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct ShapeStyle {
    font: FontKey,
    kerning: Option<bool>,
    features: Vec<([u8; 4], u16)>,
    letter_spacing: u32,
    word_spacing: u32,
    orientation: TextOrientation,
}

impl ShapeStyle {
    pub(super) fn of(style: &ComputedValues) -> Self {
        let font_size = crate::paint::used_font_size(style);
        let spacing = |value| spacing_px(value, font_size).unwrap_or(0.0).to_bits();
        Self {
            font: FontKey::of(style),
            kerning: fonts::kerning(style),
            features: fonts::features(style)
                .iter()
                .map(|feature| (feature.tag.to_bytes(), feature.value))
                .collect(),
            letter_spacing: spacing(style.letter_spacing),
            word_spacing: spacing(style.word_spacing),
            orientation: text_orientation(style),
        }
    }

    pub(super) fn properties(&self) -> impl Iterator<Item = StyleProperty<'_, ()>> {
        let features = self
            .features
            .iter()
            .map(|(tag, value)| FontFeature::new(Tag::from_bytes(*tag), *value))
            .collect();
        self.font.properties().into_iter().chain([
            StyleProperty::FontKerning(self.kerning),
            StyleProperty::FontFeatures(FontFeatures::List(features)),
            StyleProperty::LetterSpacing(f32::from_bits(self.letter_spacing)),
            StyleProperty::WordSpacing(f32::from_bits(self.word_spacing)),
            StyleProperty::TextOrientation(self.orientation),
        ])
    }
}

pub(super) fn text_orientation(style: &ComputedValues) -> TextOrientation {
    match (style.writing_mode, style.text_orientation) {
        (WritingMode::HorizontalTb, _) => TextOrientation::Horizontal,
        (WritingMode::SidewaysRl | WritingMode::SidewaysLr, _)
        | (_, CssTextOrientation::Sideways) => TextOrientation::Sideways,
        (_, CssTextOrientation::Upright) => TextOrientation::Upright,
        (_, CssTextOrientation::Mixed) => TextOrientation::Mixed,
    }
}

pub(super) fn line_central_baseline(style: &ComputedValues) -> bool {
    text_orientation(style).uses_central_baseline()
}
