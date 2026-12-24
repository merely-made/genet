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
use parley::{AllowedSynthesis, FontVariation, FontWidth, StyleSynthesis};

use std::collections::BTreeMap;

use super::prepared::{Property, PropertyRef};
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct FontKey(Vec<Property>);

impl FontKey {
    pub(super) fn of(style: &ComputedValues) -> Self {
        let mut properties = Vec::with_capacity(9);
        visit(style, |property| properties.push(property.owned()));
        Self(properties)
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

pub(super) fn visit<'a>(style: &'a ComputedValues, mut visit: impl FnMut(PropertyRef<'a>)) {
    let size = crate::paint::used_font_size(style);
    let weight = style.font_weight.value(400.0);
    let language_system = style.font_language_override.system().map(language_tag);
    visit(PropertyRef::Value(Property::Size(size.to_bits())));
    visit(PropertyRef::Family(&style.font_family));
    visit(PropertyRef::Value(Property::Weight(weight.to_bits())));
    visit(PropertyRef::Value(Property::Style(Slant::of(
        style.font_style,
    ))));
    visit(PropertyRef::Value(Property::Width(
        style.font_width.fraction().to_bits(),
    )));
    visit(PropertyRef::Value(Property::Synthesis(synthesis(style))));
    visit(PropertyRef::Value(Property::OpticalSizing(
        style.font_optical_sizing == FontOpticalSizing::Auto,
    )));
    visit(PropertyRef::Variations(
        style.font_variation_settings.settings(),
    ));
    visit(PropertyRef::Value(Property::LanguageSystem(
        language_system,
    )));
}

pub(super) fn first_available(fonts: &mut FontSet, style: &ComputedValues) -> Option<FontMetrics> {
    let size = crate::paint::used_font_size(style);
    let attributes = Attributes {
        width: FontWidth::from_ratio(style.font_width.fraction()),
        style: Slant::of(style.font_style).parley(),
        weight: FontWeight::new(style.font_weight.value(400.0)),
        synthesis: synthesis(style),
        optical_size: (style.font_optical_sizing == FontOpticalSizing::Auto).then_some(size),
    };
    let variations = style.font_variation_settings.settings().iter();
    let variations = variations.map(variation).collect::<Vec<_>>();
    fonts.first_available(&family(style), attributes, size, &variations)
}

fn family(style: &ComputedValues) -> FontFamily<'_> {
    match &style.font_family {
        CssFontFamily::UserAgentDefault => FontFamily::from(GenericFamily::SansSerif),
        CssFontFamily::SystemUi => FontFamily::from(GenericFamily::SystemUi),
        CssFontFamily::Named(name) | CssFontFamily::List(name) => {
            FontFamily::Source(Cow::Borrowed(name))
        },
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

pub(super) fn features(style: &ComputedValues) -> Vec<FontFeature> {
    let mut features = BTreeMap::<[u8; 4], u16>::new();
    let kerning = match style.font_kerning {
        FontKerning::Auto => None,
        FontKerning::Normal => Some(1),
        FontKerning::None => Some(0),
    };
    if let Some(on) = kerning {
        features.extend([(*b"kern", on), (*b"vkrn", on)]);
    }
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
            .map(|source| match source {
                DeclaredSource::Local(name) => FaceSource::Local(name),
                DeclaredSource::Url { url, .. } => FaceSource::Url(url),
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
