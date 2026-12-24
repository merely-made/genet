use super::*;

impl Property {
    pub(in crate::text) fn parley(&self) -> StyleProperty<'_, Brush> {
        match self {
            Self::Size(v) => StyleProperty::FontSize(f32::from_bits(*v)),
            Self::Family(v) => StyleProperty::FontFamily(match v {
                Family::SansSerif => FontFamily::from(GenericFamily::SansSerif),
                Family::SystemUi => FontFamily::from(GenericFamily::SystemUi),
                Family::Source(s) => FontFamily::Source(Cow::Borrowed(s)),
            }),
            Self::Weight(v) => StyleProperty::FontWeight(FontWeight::new(f32::from_bits(*v))),
            Self::Style(v) => StyleProperty::FontStyle(v.parley()),
            Self::Width(v) => {
                StyleProperty::FontWidth(parley::FontWidth::from_ratio(f32::from_bits(*v)))
            },
            Self::Synthesis(v) => StyleProperty::FontSynthesis(*v),
            Self::OpticalSizing(v) => StyleProperty::FontOpticalSizing(*v),
            Self::Variations(v) => StyleProperty::FontVariations(parley::FontVariations::List(
                v.iter()
                    .map(|(tag, value)| {
                        parley::FontVariation::new(
                            parley::setting::Tag::from_bytes(*tag),
                            f32::from_bits(*value),
                        )
                    })
                    .collect(),
            )),
            Self::LanguageSystem(v) => {
                StyleProperty::FontLanguageSystem(v.map(parley::setting::Tag::from_bytes))
            },
            Self::Brush(c, source_index) => StyleProperty::Brush(Brush {
                color: c.map(f32::from_bits),
                source_index: *source_index,
            }),
            Self::LineHeight(k, v) => StyleProperty::LineHeight(match k {
                0 => parley::LineHeight::MetricsRelative(f32::from_bits(*v)),
                1 => parley::LineHeight::FontSizeRelative(f32::from_bits(*v)),
                _ => parley::LineHeight::Absolute(f32::from_bits(*v)),
            }),
            Self::Kerning(v) => StyleProperty::FontKerning(*v),
            Self::Features(v) => StyleProperty::FontFeatures(FontFeatures::List(Cow::Owned(
                v.iter()
                    .map(|(tag, value)| {
                        FontFeature::new(parley::setting::Tag::from_bytes(*tag), *value)
                    })
                    .collect(),
            ))),
            Self::WordBreak(v) => StyleProperty::WordBreak(match v {
                0 => ParleyWordBreak::Normal,
                1 => ParleyWordBreak::BreakAll,
                _ => ParleyWordBreak::KeepAll,
            }),
            Self::OverflowWrap(v) => StyleProperty::OverflowWrap(match v {
                0 => ParleyOverflowWrap::Normal,
                1 => ParleyOverflowWrap::Anywhere,
                _ => ParleyOverflowWrap::BreakWord,
            }),
            Self::TextWrap(v) => StyleProperty::TextWrapMode(if *v == 0 {
                ParleyTextWrapMode::Wrap
            } else {
                ParleyTextWrapMode::NoWrap
            }),
            Self::TabSize(v) => StyleProperty::TabSize(f32::from_bits(*v)),
            Self::LetterSpacing(v) => StyleProperty::LetterSpacing(f32::from_bits(*v)),
            Self::WordSpacing(v) => StyleProperty::WordSpacing(f32::from_bits(*v)),
            Self::Orientation(v) => StyleProperty::TextOrientation(orientation_from_code(*v)),
        }
    }
}

pub(crate) fn text_orientation(style: &ComputedValues) -> parley::TextOrientation {
    use livery::values::{TextOrientation as Css, WritingMode};
    match (style.writing_mode, style.text_orientation) {
        (WritingMode::HorizontalTb, _) => parley::TextOrientation::Horizontal,
        (WritingMode::SidewaysRl | WritingMode::SidewaysLr, _) | (_, Css::Sideways) => {
            parley::TextOrientation::Sideways
        },
        (_, Css::Upright) => parley::TextOrientation::Upright,
        (_, Css::Mixed) => parley::TextOrientation::Mixed,
    }
}

fn orientation_from_code(code: u8) -> parley::TextOrientation {
    match code {
        1 => parley::TextOrientation::Mixed,
        2 => parley::TextOrientation::Upright,
        3 => parley::TextOrientation::Sideways,
        _ => parley::TextOrientation::Horizontal,
    }
}

pub(super) fn orientation_code(orientation: parley::TextOrientation) -> u8 {
    match orientation {
        parley::TextOrientation::Horizontal => 0,
        parley::TextOrientation::Mixed => 1,
        parley::TextOrientation::Upright => 2,
        parley::TextOrientation::Sideways => 3,
    }
}
