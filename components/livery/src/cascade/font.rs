use crate::values::{
    FontFeatureSettings, FontKerning, FontLanguageOverride, FontOpticalSizing, FontParts,
    FontSynthesisParts, FontVariantParts, FontVariationSettings,
};
use crate::{PropertyId, PropertyValue, ShorthandId};

pub(super) fn expand(
    shorthand: ShorthandId,
    value: &str,
) -> Option<Vec<(PropertyId, PropertyValue)>> {
    match shorthand {
        ShorthandId::Font => value.parse().ok().map(font),
        ShorthandId::FontVariant => value.parse().ok().map(font_variant),
        ShorthandId::FontSynthesis => value.parse().ok().map(font_synthesis),
        _ => None,
    }
}

fn font(parts: FontParts) -> Vec<(PropertyId, PropertyValue)> {
    let variant = FontVariantParts {
        caps: parts.caps,
        ..FontVariantParts::NORMAL
    };
    let mut longhands = vec![
        (PropertyId::FontStyle, PropertyValue::FontStyle(parts.style)),
        (
            PropertyId::FontVariantCaps,
            PropertyValue::FontVariantCaps(parts.caps),
        ),
        (
            PropertyId::FontWeight,
            PropertyValue::FontWeight(parts.weight),
        ),
        (PropertyId::FontWidth, PropertyValue::FontWidth(parts.width)),
        (PropertyId::FontSize, PropertyValue::FontSize(parts.size)),
        (
            PropertyId::LineHeight,
            PropertyValue::LineHeight(parts.line_height),
        ),
        (
            PropertyId::FontFamily,
            PropertyValue::FontFamily(parts.family),
        ),
    ];
    longhands.extend(
        font_variant(variant)
            .into_iter()
            .filter(|(property, _)| *property != PropertyId::FontVariantCaps),
    );
    longhands.extend([
        (
            PropertyId::FontKerning,
            PropertyValue::FontKerning(FontKerning::Auto),
        ),
        (
            PropertyId::FontFeatureSettings,
            PropertyValue::FontFeatureSettings(FontFeatureSettings::Normal),
        ),
        (
            PropertyId::FontVariationSettings,
            PropertyValue::FontVariationSettings(FontVariationSettings::Normal),
        ),
        (
            PropertyId::FontLanguageOverride,
            PropertyValue::FontLanguageOverride(FontLanguageOverride::Normal),
        ),
        (
            PropertyId::FontOpticalSizing,
            PropertyValue::FontOpticalSizing(FontOpticalSizing::Auto),
        ),
    ]);
    longhands
}

fn font_variant(parts: FontVariantParts) -> Vec<(PropertyId, PropertyValue)> {
    vec![
        (
            PropertyId::FontVariantLigatures,
            PropertyValue::FontVariantLigatures(parts.ligatures),
        ),
        (
            PropertyId::FontVariantCaps,
            PropertyValue::FontVariantCaps(parts.caps),
        ),
        (
            PropertyId::FontVariantAlternates,
            PropertyValue::FontVariantAlternates(parts.alternates),
        ),
        (
            PropertyId::FontVariantNumeric,
            PropertyValue::FontVariantNumeric(parts.numeric),
        ),
        (
            PropertyId::FontVariantEastAsian,
            PropertyValue::FontVariantEastAsian(parts.east_asian),
        ),
        (
            PropertyId::FontVariantPosition,
            PropertyValue::FontVariantPosition(parts.position),
        ),
    ]
}

fn font_synthesis(parts: FontSynthesisParts) -> Vec<(PropertyId, PropertyValue)> {
    vec![
        (
            PropertyId::FontSynthesisWeight,
            PropertyValue::FontSynthesis(parts.weight),
        ),
        (
            PropertyId::FontSynthesisStyle,
            PropertyValue::FontSynthesisStyle(parts.style),
        ),
        (
            PropertyId::FontSynthesisSmallCaps,
            PropertyValue::FontSynthesis(parts.small_caps),
        ),
        (
            PropertyId::FontSynthesisPosition,
            PropertyValue::FontSynthesis(parts.position),
        ),
    ]
}
