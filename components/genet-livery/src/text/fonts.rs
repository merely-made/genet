use genet_fonts::{
    Coverage, FaceDeclaration, FaceRequest, FaceSlope, FaceSource, FontMetrics, FontSet, Span,
};
use livery::stylesheet::{FaceSource as DeclaredSource, FaceStyle};
use livery::values::{
    FontKerning, FontOpticalSizing, FontStyle as CssFontStyle, FontSynthesis, FontSynthesisStyle,
    FontVariantParts, FontVariationSetting,
};
use parley::fontique::Attributes;
use parley::setting::Tag;
use parley::{AllowedSynthesis, FontVariation, FontVariations, FontWidth, StyleSynthesis};

use std::collections::BTreeMap;

use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FontKey {
    size: u32,
    family: CssFontFamily,
    weight: u32,
    slant: Slant,
    width: u32,
    synthesis: AllowedSynthesis,
    optical_sizing: bool,
    variations: Vec<([u8; 4], u32)>,
    language_system: Option<[u8; 4]>,
}

impl FontKey {
    pub(crate) fn of(style: &ComputedValues) -> Self {
        Self {
            size: crate::paint::used_font_size(style).to_bits(),
            family: style.font_family.clone(),
            weight: style.font_weight.value(400.0).to_bits(),
            slant: Slant::of(style.font_style),
            width: style.font_width.fraction().to_bits(),
            synthesis: synthesis(style),
            optical_sizing: style.font_optical_sizing == FontOpticalSizing::Auto,
            variations: style
                .font_variation_settings
                .settings()
                .iter()
                .map(|setting| (setting.tag, setting.value.to_bits()))
                .collect(),
            language_system: style.font_language_override.system().map(language_tag),
        }
    }

    pub(super) fn properties(&self) -> [StyleProperty<'_, ()>; 9] {
        [
            StyleProperty::FontSize(self.size()),
            StyleProperty::FontFamily(self.family()),
            StyleProperty::FontWeight(self.weight()),
            StyleProperty::FontStyle(self.slant.parley()),
            StyleProperty::FontWidth(self.width()),
            StyleProperty::FontSynthesis(self.synthesis),
            StyleProperty::FontOpticalSizing(self.optical_sizing),
            StyleProperty::FontVariations(FontVariations::List(self.variations().collect())),
            StyleProperty::FontLanguageSystem(self.language_system.map(Tag::from_bytes)),
        ]
    }

    pub(super) fn first_available(&self, fonts: &mut FontSet) -> Option<FontMetrics> {
        let attributes = Attributes {
            width: self.width(),
            style: self.slant.parley(),
            weight: self.weight(),
            synthesis: self.synthesis,
            optical_size: self.optical_sizing.then_some(self.size()),
        };
        let variations = self.variations().collect::<Vec<_>>();
        fonts.first_available(&self.family(), attributes, self.size(), &variations)
    }

    fn size(&self) -> f32 {
        f32::from_bits(self.size)
    }

    fn weight(&self) -> FontWeight {
        FontWeight::new(f32::from_bits(self.weight))
    }

    fn width(&self) -> FontWidth {
        FontWidth::from_ratio(f32::from_bits(self.width))
    }

    fn family(&self) -> FontFamily<'_> {
        match &self.family {
            CssFontFamily::UserAgentDefault => FontFamily::from(GenericFamily::SansSerif),
            CssFontFamily::SystemUi => FontFamily::from(GenericFamily::SystemUi),
            CssFontFamily::Named(name) | CssFontFamily::List(name) => {
                FontFamily::Source(Cow::Borrowed(name))
            },
        }
    }

    fn variations(&self) -> impl Iterator<Item = FontVariation> {
        self.variations
            .iter()
            .map(|(tag, value)| FontVariation::new(Tag::from_bytes(*tag), f32::from_bits(*value)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Slant {
    Upright,
    Italic,
    Oblique(u32),
}

impl Slant {
    pub(super) fn of(style: CssFontStyle) -> Self {
        match style.oblique_angle() {
            None => Self::Italic,
            Some(0.0) => Self::Upright,
            Some(angle) => Self::Oblique(angle.to_bits()),
        }
    }

    pub(super) fn parley(self) -> FontStyle {
        match self {
            Self::Upright => FontStyle::Normal,
            Self::Italic => FontStyle::Italic,
            Self::Oblique(angle) => FontStyle::Oblique(Some(f32::from_bits(angle))),
        }
    }
}

fn synthesis(style: &ComputedValues) -> AllowedSynthesis {
    AllowedSynthesis {
        weight: style.font_synthesis_weight == FontSynthesis::Auto,
        style: match style.font_synthesis_style {
            FontSynthesisStyle::Auto => StyleSynthesis::Auto,
            FontSynthesisStyle::None => StyleSynthesis::None,
            FontSynthesisStyle::ObliqueOnly => StyleSynthesis::ObliqueOnly,
        },
    }
}

pub(super) fn kerning(style: &ComputedValues) -> Option<bool> {
    match style.font_kerning {
        FontKerning::Auto => None,
        FontKerning::Normal => Some(true),
        FontKerning::None => Some(false),
    }
}

pub(super) fn features(style: &ComputedValues) -> Vec<FontFeature> {
    let mut features = BTreeMap::<[u8; 4], u16>::new();
    let variants = FontVariantParts {
        ligatures: style.font_variant_ligatures,
        caps: style.font_variant_caps,
        alternates: style.font_variant_alternates,
        numeric: style.font_variant_numeric,
        east_asian: style.font_variant_east_asian,
        position: style.font_variant_position,
    };
    features.extend(
        variants
            .features()
            .map(|setting| (setting.tag, setting.value)),
    );
    if spacing_px(style.letter_spacing, crate::paint::used_font_size(style))
        .is_some_and(|spacing| spacing.abs() > f32::EPSILON)
    {
        let optional = [*b"liga", *b"clig", *b"dlig", *b"hlig", *b"calt"];
        features.extend(optional.map(|tag| (tag, 0)));
    }
    let settings = style.font_feature_settings.settings();
    features.extend(settings.iter().map(|setting| (setting.tag, setting.value)));
    features.into_iter().map(feature).collect()
}

fn language_tag(system: &str) -> [u8; 4] {
    let mut tag = [b' '; 4];
    for (padded, byte) in tag.iter_mut().zip(system.bytes()) {
        *padded = byte;
    }
    tag
}

fn variation(setting: &FontVariationSetting) -> FontVariation {
    FontVariation::new(Tag::from_bytes(setting.tag), setting.value)
}

fn feature((tag, value): ([u8; 4], u16)) -> FontFeature {
    FontFeature::new(Tag::from_bytes(tag), value)
}

pub(super) fn face_request(rule: &FontFaceRule) -> FaceRequest<'_> {
    let traits = rule.traits();
    let metrics = rule.metrics();
    let features = rule.feature_settings().settings().iter();
    let variations = rule.variation_settings().settings().iter();
    FaceRequest {
        family: rule.family(),
        sources: rule
            .sources()
            .iter()
            .filter_map(|source| match source {
                DeclaredSource::Local(name) => Some(FaceSource::Local(name)),
                DeclaredSource::Url { .. } => source.url().map(FaceSource::Url),
            })
            .collect(),
        named_instance: rule.named_instance(),
        declaration: FaceDeclaration {
            weight: traits.weight.map(|[low, high]| Span::new(low, high)),
            width: traits
                .width
                .map(|[low, high]| Span::new(low * 100.0, high * 100.0)),
            style: traits.style.map(|style| match style {
                FaceStyle::Italic => FaceSlope::Italic,
                FaceStyle::Oblique([low, high]) => FaceSlope::Oblique(Span::new(low, high)),
            }),
            coverage: rule
                .coverage()
                .map(|ranges| Coverage::new(ranges.iter().map(|[low, high]| (*low, *high)))),
            language_system: rule
                .language_override()
                .system()
                .map(|system| Tag::from_bytes(language_tag(system))),
            features: features
                .map(|setting| feature((setting.tag, setting.value)))
                .collect(),
            variations: variations.map(variation).collect(),
            size_adjust: metrics.size_adjust,
            ascent: metrics.ascent,
            descent: metrics.descent,
            line_gap: metrics.line_gap,
        },
    }
}
