use super::{CssomRule, CssomRuleKind};
use crate::css_source::split_top_level;
use crate::values::{FontFeatureSettings, FontStyle, FontWeight, single_family_name};

const OTHER_DESCRIPTORS: [&str; 9] = [
    "ascent-override",
    "descent-override",
    "font-display",
    "font-language-override",
    "font-named-instance",
    "font-variation-settings",
    "line-gap-override",
    "size-adjust",
    "unicode-range",
];

const READABLE_FORMATS: [&str; 8] = [
    "collection",
    "opentype",
    "opentype-variations",
    "truetype",
    "truetype-variations",
    "woff",
    "woff2",
    "woff2-variations",
];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FaceTraits {
    pub weight: Option<u16>,
    pub style: Option<FontStyle>,
    pub width_permille: Option<u16>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FontFaceRule {
    family: Box<str>,
    sources: Box<[Box<str>]>,
    feature_settings: FontFeatureSettings,
    traits: FaceTraits,
    descriptors: Box<[(Box<str>, Box<str>)]>,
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

    pub fn traits(&self) -> FaceTraits {
        self.traits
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
        let mut style_text = format!("font-family: {family}; src: {sources};");
        if !matches!(&self.feature_settings, FontFeatureSettings::Normal) {
            style_text += &format!(" font-feature-settings: {};", self.feature_settings);
        }
        for (name, value) in &self.descriptors {
            style_text += &format!(" {name}: {value};");
        }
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
    let mut traits = FaceTraits::default();
    let mut descriptors: Vec<(Box<str>, Box<str>)> = Vec::new();
    for declaration in split_top_level(input, ';') {
        let Some((name, value)) = declaration.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim();
        let understood = match name.as_str() {
            "font-family" => {
                family = single_family_name(value)
                    .map(String::into_boxed_str)
                    .or(family);
                false
            },
            "src" => {
                sources = font_face_urls(value);
                false
            },
            "font-feature-settings" => {
                feature_settings = value.parse().unwrap_or(feature_settings);
                false
            },
            "font-weight" => replace(&mut traits.weight, face_weight(value)),
            "font-style" => replace(&mut traits.style, face_style(value)),
            "font-stretch" | "font-width" => {
                replace(&mut traits.width_permille, face_width_permille(value))
            },
            name => OTHER_DESCRIPTORS.contains(&name) && !value.is_empty(),
        };
        if understood {
            descriptors.retain(|(seen, _)| **seen != name);
            descriptors.push((name.into(), value.into()));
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
        traits,
        descriptors: descriptors.into_boxed_slice(),
    })
}

fn replace<T>(slot: &mut Option<T>, parsed: Option<Option<T>>) -> bool {
    parsed.is_some_and(|value| {
        *slot = value;
        true
    })
}

fn face_weight(value: &str) -> Option<Option<u16>> {
    if value.eq_ignore_ascii_case("auto") {
        return Some(None);
    }
    let mut weights =
        value
            .split_ascii_whitespace()
            .map(|weight| match weight.parse::<FontWeight>().ok()? {
                FontWeight::Normal => Some(400),
                FontWeight::Bold => Some(700),
                FontWeight::Number(weight) => Some(weight),
                FontWeight::Bolder | FontWeight::Lighter => None,
            });
    let first = weights.next()??;
    match (weights.next(), weights.next()) {
        (None, _) => Some(Some(first)),
        (Some(Some(last)), None) => Some((first == last).then_some(first)),
        _ => None,
    }
}

fn face_style(value: &str) -> Option<Option<FontStyle>> {
    let mut words = value.split_ascii_whitespace();
    let keyword = words.next()?;
    if keyword.eq_ignore_ascii_case("auto") {
        return Some(None);
    }
    let style = keyword.parse::<FontStyle>().ok()?;
    let angles = words
        .map(|angle| angle.to_ascii_lowercase())
        .collect::<Vec<_>>();
    let is_angle = |angle: &String| {
        ["deg", "grad", "rad", "turn"]
            .iter()
            .find_map(|unit| angle.strip_suffix(unit))
            .is_some_and(|number| number.parse::<f32>().is_ok_and(f32::is_finite))
    };
    let allowed = if style == FontStyle::Oblique { 2 } else { 0 };
    (angles.len() <= allowed && angles.iter().all(is_angle)).then_some(Some(style))
}

fn face_width_permille(value: &str) -> Option<Option<u16>> {
    if value.eq_ignore_ascii_case("auto") {
        return Some(None);
    }
    let mut widths = value.split_ascii_whitespace().map(|width| {
        Some(match width.to_ascii_lowercase().as_str() {
            "ultra-condensed" => 50.0,
            "extra-condensed" => 62.5,
            "condensed" => 75.0,
            "semi-condensed" => 87.5,
            "normal" => 100.0,
            "semi-expanded" => 112.5,
            "expanded" => 125.0,
            "extra-expanded" => 150.0,
            "ultra-expanded" => 200.0,
            percent => percent
                .strip_suffix('%')?
                .parse::<f32>()
                .ok()
                .filter(|percent| *percent >= 0.0)?,
        })
    });
    let first = widths.next()??;
    match (widths.next(), widths.next()) {
        (None, _) => Some(Some(permille(first))),
        (Some(Some(last)), None) => Some((first == last).then_some(permille(first))),
        _ => None,
    }
}

fn permille(percent: f32) -> u16 {
    (percent * 10.0).round() as u16
}

fn unquoted(value: &str) -> &str {
    ['"', '\'']
        .iter()
        .find_map(|quote| value.strip_prefix(*quote)?.strip_suffix(*quote))
        .unwrap_or(value)
        .trim()
}

fn font_face_urls(input: &str) -> Vec<Box<str>> {
    let mut urls: Vec<Box<str>> = Vec::new();
    for source in split_top_level(input, ',') {
        let source = source.trim();
        let Some(url) = function(source, "url") else {
            continue;
        };
        let rest = source["url(".len() + url.len() + 1..].trim_start();
        let readable = function(rest, "format").is_none_or(|format| {
            let format = unquoted(format.trim()).to_ascii_lowercase();
            READABLE_FORMATS.contains(&format.as_str())
        });
        let url = unquoted(url.trim());
        if readable && !url.is_empty() && !urls.iter().any(|seen| seen.as_ref() == url) {
            urls.push(url.into());
        }
    }
    urls
}

fn function<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let open = name.len();
    let named = source.get(..open)?.eq_ignore_ascii_case(name);
    let arguments = source.get(open..)?.strip_prefix('(')?;
    if !named {
        return None;
    }
    let mut quote = None;
    let mut escaped = false;
    for (index, character) in arguments.char_indices() {
        match (quote, character) {
            _ if escaped => escaped = false,
            (_, '\\') => escaped = true,
            (Some(open), _) if character == open => quote = None,
            (None, '"' | '\'') => quote = Some(character),
            (None, ')') => return Some(&arguments[..index]),
            _ => {},
        }
    }
    None
}
