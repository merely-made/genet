use cssparser::Parser;

use super::{CssomRule, CssomRuleKind};
use crate::css_source::split_top_level;
use crate::values::{
    FontFeatureSettings, FontLanguageOverride, FontVariationSettings, keyword_value,
    serialized_family_name, single_family_name,
};

mod descriptor;
mod source;

pub use source::{FaceSource, FaceSourceHints};
pub(crate) use source::{is_font_format, is_font_technology};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FaceStyle {
    Italic,
    Oblique([f32; 2]),
}

impl FaceStyle {
    pub const UPRIGHT: Self = Self::Oblique([0.0; 2]);
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FaceTraits {
    pub weight: Option<[f32; 2]>,
    pub width: Option<[f32; 2]>,
    pub style: Option<FaceStyle>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceMetrics {
    pub size_adjust: f32,
    pub ascent: Option<f32>,
    pub descent: Option<f32>,
    pub line_gap: Option<f32>,
}

impl Default for FaceMetrics {
    fn default() -> Self {
        Self {
            size_adjust: 1.0,
            ascent: None,
            descent: None,
            line_gap: None,
        }
    }
}

keyword_value! {
    pub enum FontDisplay {
        Auto => "auto",
        Block => "block",
        Swap => "swap",
        Fallback => "fallback",
        Optional => "optional",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FontFaceRule {
    declarations: Vec<(Box<str>, Box<str>)>,
    family: Option<Box<str>>,
    sources: Box<[FaceSource]>,
    traits: FaceTraits,
    metrics: FaceMetrics,
    coverage: Option<Box<[[u32; 2]]>>,
    feature_settings: FontFeatureSettings,
    variation_settings: FontVariationSettings,
    named_instance: Option<Box<str>>,
    language_override: FontLanguageOverride,
    display: FontDisplay,
}

impl Default for FontFaceRule {
    fn default() -> Self {
        Self {
            declarations: Vec::new(),
            family: None,
            sources: Box::default(),
            traits: FaceTraits::default(),
            metrics: FaceMetrics::default(),
            coverage: None,
            feature_settings: FontFeatureSettings::Normal,
            variation_settings: FontVariationSettings::Normal,
            named_instance: None,
            language_override: FontLanguageOverride::Normal,
            display: FontDisplay::Auto,
        }
    }
}

impl FontFaceRule {
    pub fn parse(block: &str) -> Self {
        let mut rule = Self::default();
        for declaration in split_top_level(block, ';') {
            let mut parser = Parser::new(declaration);
            let Ok(name) = parser.expect_ident_cloned() else {
                continue;
            };
            if parser.expect_colon().is_err() {
                continue;
            }
            let value = &declaration[parser.position().byte_index()..];
            if !is_important(value) {
                rule.declare(&name.to_ascii_lowercase(), value);
            }
        }
        rule
    }

    pub fn declare(&mut self, name: &str, value: &str) -> bool {
        let name = if name == "font-width" {
            "font-stretch"
        } else {
            name
        };
        let Some(text) = self.store(name, value) else {
            return false;
        };
        self.declarations
            .retain(|(declared, _)| **declared != *name);
        self.declarations.push((name.into(), text.into()));
        true
    }

    fn store(&mut self, name: &str, value: &str) -> Option<String> {
        use descriptor::whole;
        match name {
            "font-family" => {
                let family = single_family_name(value)?;
                let text = serialized_family_name(&family);
                self.family = Some(family.into());
                Some(text)
            },
            "src" => keep(&mut self.sources, source::sources(value)),
            "font-weight" => keep(&mut self.traits.weight, whole(value, descriptor::weight)),
            "font-stretch" => keep(&mut self.traits.width, whole(value, descriptor::width)),
            "font-style" => keep(&mut self.traits.style, whole(value, descriptor::style)),
            "unicode-range" => keep(&mut self.coverage, whole(value, descriptor::coverage)),
            "size-adjust" => keep(
                &mut self.metrics.size_adjust,
                whole(value, descriptor::size_adjust),
            ),
            "ascent-override" => keep(&mut self.metrics.ascent, whole(value, descriptor::metric)),
            "descent-override" => keep(&mut self.metrics.descent, whole(value, descriptor::metric)),
            "line-gap-override" => {
                keep(&mut self.metrics.line_gap, whole(value, descriptor::metric))
            },
            "font-feature-settings" => keep_value(&mut self.feature_settings, value),
            "font-variation-settings" => keep_value(&mut self.variation_settings, value),
            "font-language-override" => keep_value(&mut self.language_override, value),
            "font-named-instance" => keep(
                &mut self.named_instance,
                whole(value, descriptor::named_instance),
            ),
            "font-display" => keep_value(&mut self.display, value),
            _ => None,
        }
    }

    pub fn is_usable(&self) -> bool {
        self.family.is_some() && !self.sources.is_empty()
    }

    pub fn family(&self) -> &str {
        self.family.as_deref().unwrap_or_default()
    }

    pub fn sources(&self) -> &[FaceSource] {
        &self.sources
    }

    pub fn remap_source_urls(mut self, mut remap: impl FnMut(&str) -> String) -> Self {
        self.sources = self
            .sources
            .iter()
            .map(|source| source.remapped(&mut remap))
            .collect();
        self
    }

    pub fn traits(&self) -> FaceTraits {
        self.traits
    }

    pub fn metrics(&self) -> FaceMetrics {
        self.metrics
    }

    pub fn coverage(&self) -> Option<&[[u32; 2]]> {
        self.coverage.as_deref()
    }

    pub fn feature_settings(&self) -> &FontFeatureSettings {
        &self.feature_settings
    }

    pub fn variation_settings(&self) -> &FontVariationSettings {
        &self.variation_settings
    }

    pub fn named_instance(&self) -> Option<&str> {
        self.named_instance.as_deref()
    }

    pub fn language_override(&self) -> &FontLanguageOverride {
        &self.language_override
    }

    pub fn display(&self) -> FontDisplay {
        self.display
    }

    pub(super) fn cssom_rule(&self) -> CssomRule {
        let style_text = self
            .declarations
            .iter()
            .map(|(name, value)| format!("{name}: {value};"))
            .collect::<Vec<_>>()
            .join(" ");
        let separator = if style_text.is_empty() { "" } else { " " };
        CssomRule {
            kind: CssomRuleKind::FontFace,
            css_text: format!("@font-face {{ {style_text}{separator}}}"),
            selector_text: None,
            style_text: Some(style_text),
            condition_text: None,
            name: self.family.as_deref().map(str::to_owned),
            key_text: None,
            children: Vec::new(),
        }
    }
}

fn keep<T>(slot: &mut T, accepted: descriptor::Accepted<T>) -> Option<String> {
    let (value, text) = accepted?;
    *slot = value;
    Some(text)
}

fn keep_value<T: std::str::FromStr + std::fmt::Display>(
    slot: &mut T,
    value: &str,
) -> Option<String> {
    *slot = value.parse().ok()?;
    Some(slot.to_string())
}

fn is_important(value: &str) -> bool {
    value
        .rsplit_once('!')
        .is_some_and(|(_, flag)| flag.trim().eq_ignore_ascii_case("important"))
}
