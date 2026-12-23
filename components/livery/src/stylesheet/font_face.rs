use super::{CssomRule, CssomRuleKind};
use crate::css_source::split_top_level;
use crate::values::FontFeatureSettings;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FontFaceRule {
    family: Box<str>,
    sources: Box<[Box<str>]>,
    feature_settings: FontFeatureSettings,
    host_loadable: bool,
}

impl FontFaceRule {
    pub fn family(&self) -> &str {
        &self.family
    }

    pub fn sources(&self) -> &[Box<str>] {
        &self.sources
    }

    pub fn remap_source_urls(mut self, mut remap: impl FnMut(&str) -> String) -> Self {
        self.sources = self
            .sources
            .iter()
            .map(|source| remap(source).into_boxed_str())
            .collect();
        self
    }

    pub fn feature_settings(&self) -> &FontFeatureSettings {
        &self.feature_settings
    }

    pub fn is_host_loadable(&self) -> bool {
        self.host_loadable
    }

    pub(super) fn cssom_rule(&self) -> CssomRule {
        let family = if self.family.contains(char::is_whitespace) {
            format!("\"{}\"", self.family)
        } else {
            self.family.to_string()
        };
        let sources = self
            .sources
            .iter()
            .map(|source| format!("url(\"{source}\")"))
            .collect::<Vec<_>>()
            .join(", ");
        let features = if matches!(&self.feature_settings, FontFeatureSettings::Normal) {
            String::new()
        } else {
            format!(" font-feature-settings: {};", self.feature_settings)
        };
        let style_text = format!("font-family: {family}; src: {sources};{features}");
        CssomRule {
            kind: CssomRuleKind::FontFace,
            css_text: format!("@font-face {{ {style_text} }}"),
            selector_text: None,
            style_text: Some(style_text),
            condition_text: None,
            name: Some(self.family.to_string()),
            key_text: None,
            children: Vec::new(),
        }
    }
}
pub(super) fn parse_font_face(input: &str) -> Result<FontFaceRule, String> {
    let mut family = None;
    let mut sources = Vec::new();
    let mut feature_settings = FontFeatureSettings::Normal;
    let mut host_loadable = true;
    for declaration in split_top_level(input, ';') {
        let declaration = declaration.trim();
        if declaration.is_empty() {
            continue;
        }
        let parts = split_top_level(declaration, ':');
        let Some(name) = parts.first().map(|part| part.trim().to_ascii_lowercase()) else {
            continue;
        };
        let colon = parts.first().map_or(0, |part| part.len());
        if colon == declaration.len() {
            continue;
        }
        let value = declaration[colon + 1..].trim();
        match name.as_str() {
            "font-family" => {
                if value.is_empty() || value.contains(',') {
                    return Err("@font-face requires one font-family name".to_owned());
                }
                let value = value
                    .strip_prefix('"')
                    .and_then(|value| value.strip_suffix('"'))
                    .or_else(|| {
                        value
                            .strip_prefix('\'')
                            .and_then(|value| value.strip_suffix('\''))
                    })
                    .unwrap_or(value)
                    .trim();
                if value.is_empty() {
                    return Err("@font-face requires a nonempty font-family".to_owned());
                }
                family = Some(Box::<str>::from(value));
            },
            "src" => sources.extend(font_face_urls(value)),
            "font-feature-settings" => {
                feature_settings = value.parse::<FontFeatureSettings>().map_err(|error| {
                    format!("invalid @font-face font-feature-settings: {error}")
                })?;
            },
            _ => host_loadable = false,
        }
    }
    let family = family.ok_or_else(|| "@font-face is missing font-family".to_owned())?;
    if sources.is_empty() {
        return Err("@font-face has no supported url() source".to_owned());
    }
    Ok(FontFaceRule {
        family,
        sources: sources.into_boxed_slice(),
        feature_settings,
        host_loadable,
    })
}

fn font_face_urls(input: &str) -> Vec<Box<str>> {
    let lower = input.to_ascii_lowercase();
    let mut urls: Vec<Box<str>> = Vec::new();
    let mut cursor = 0;
    while let Some(offset) = lower[cursor..].find("url(") {
        let start = cursor + offset + 4;
        let Some(close) = input[start..].find(')') else {
            break;
        };
        let raw = input[start..start + close].trim();
        let url = raw
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .or_else(|| {
                raw.strip_prefix('\'')
                    .and_then(|value| value.strip_suffix('\''))
            })
            .unwrap_or(raw)
            .trim();
        if !url.is_empty() && !urls.iter().any(|seen| seen.as_ref() == url) {
            urls.push(Box::<str>::from(url));
        }
        cursor = start + close + 1;
    }
    urls
}
