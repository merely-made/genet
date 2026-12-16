// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! The canvas `font` attribute: the CSS `font` shorthand with relative
//! sizes resolved against a base, serialized without line-height.

use crate::keywords::FontStretch;
use cssparser::{Parser, Token};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontStyle {
    Normal,
    Italic,
    Oblique,
}

/// What relative font sizes resolve against: the canvas element's computed
/// font, or 10px for a canvas without one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontBase {
    pub size: f64,
    pub root_size: f64,
    pub weight: u16,
}

impl Default for FontBase {
    fn default() -> Self {
        Self {
            size: 10.0,
            root_size: 10.0,
            weight: 400,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CanvasFont {
    pub style: FontStyle,
    pub small_caps: bool,
    pub weight: u16,
    pub stretch: FontStretch,
    /// Pixels.
    pub size: f64,
    /// The family list as CSS, for `genet-fonts`.
    pub families: String,
}

impl Default for CanvasFont {
    fn default() -> Self {
        Self {
            style: FontStyle::Normal,
            small_caps: false,
            weight: 400,
            stretch: FontStretch::Normal,
            size: 10.0,
            families: "sans-serif".to_owned(),
        }
    }
}

const SYSTEM_FONTS: [&str; 6] = [
    "caption",
    "icon",
    "menu",
    "message-box",
    "small-caption",
    "status-bar",
];

impl CanvasFont {
    /// Parse a `font` value; `None` leaves the attribute unchanged.
    pub fn parse(source: &str, base: FontBase) -> Option<Self> {
        let mut parser = Parser::new(source);
        let font = parse_font(&mut parser, base)?;
        parser.expect_exhausted().ok()?;
        Some(font)
    }

    /// The serialized form, without line-height.
    pub fn serialize(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        match self.style {
            FontStyle::Normal => {},
            FontStyle::Italic => parts.push("italic".into()),
            FontStyle::Oblique => parts.push("oblique".into()),
        }
        if self.small_caps {
            parts.push("small-caps".into());
        }
        match self.weight {
            400 => {},
            700 => parts.push("bold".into()),
            weight => parts.push(weight.to_string()),
        }
        if self.stretch != FontStretch::Normal {
            parts.push(self.stretch.name().into());
        }
        parts.push(format!("{}px", css_number(self.size)));
        parts.push(self.families.clone());
        parts.join(" ")
    }
}

/// A CSS number: at most six significant digits, no trailing zeros.
pub fn css_number(value: f64) -> String {
    if value == value.trunc() && value.abs() < 1e15 {
        return format!("{value:.0}");
    }
    let digits = 6 - (value.abs().log10().floor() as i32 + 1);
    let text = format!("{:.*}", digits.clamp(0, 12) as usize, value);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    text.to_owned()
}

fn parse_font(input: &mut Parser<'_>, base: FontBase) -> Option<CanvasFont> {
    let mut font = CanvasFont::default();
    let state = input.state();
    if let Ok(name) = input.expect_ident_cloned()
        && SYSTEM_FONTS.contains(&&*name.to_ascii_lowercase())
        && input.is_exhausted()
    {
        font.size = 13.0;
        font.families = "system-ui".to_owned();
        return Some(font);
    }
    input.reset(&state);
    let (mut style, mut caps, mut weight, mut stretch) = (false, false, false, false);
    for _ in 0..5 {
        let state = input.state();
        let token = input.next().ok()?.clone();
        match token {
            Token::Ident(ref name) => {
                let lower = name.to_ascii_lowercase();
                match lower.as_str() {
                    "normal" => {},
                    "italic" | "oblique" if !style => {
                        style = true;
                        font.style = if lower == "italic" {
                            FontStyle::Italic
                        } else {
                            FontStyle::Oblique
                        };
                    },
                    "small-caps" if !caps => {
                        caps = true;
                        font.small_caps = true;
                    },
                    "bold" | "bolder" | "lighter" if !weight => {
                        weight = true;
                        font.weight = match lower.as_str() {
                            "bold" => 700,
                            "bolder" => bolder(base.weight),
                            _ => lighter(base.weight),
                        };
                    },
                    _ => {
                        if let Some(kw) = FontStretch::parse(&lower).filter(|_| !stretch) {
                            stretch = true;
                            font.stretch = kw;
                        } else {
                            input.reset(&state);
                            break;
                        }
                    },
                }
            },
            Token::Number { value, .. } if !weight && (1.0..=1000.0).contains(&value) => {
                weight = true;
                font.weight = value as u16;
            },
            _ => {
                input.reset(&state);
                break;
            },
        }
    }
    font.size = parse_size(input, base)?;
    if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        match input.next().ok()? {
            Token::Ident(name) if name.eq_ignore_ascii_case("normal") => {},
            Token::Number { value, .. }
            | Token::Percentage {
                unit_value: value, ..
            } if *value >= 0.0 => {},
            Token::Dimension { value, .. } if *value >= 0.0 => {},
            _ => return None,
        }
    }
    font.families = parse_families(input)?;
    Some(font)
}

fn bolder(weight: u16) -> u16 {
    match weight {
        0..350 => 400,
        350..550 => 700,
        _ => 900,
    }
}

fn lighter(weight: u16) -> u16 {
    match weight {
        0..550 => 100,
        550..750 => 400,
        _ => 700,
    }
}

fn parse_size(input: &mut Parser<'_>, base: FontBase) -> Option<f64> {
    let medium = 16.0;
    let size = match input.next().ok()?.clone() {
        Token::Ident(name) => match &*name.to_ascii_lowercase() {
            "xx-small" => medium * 3.0 / 5.0,
            "x-small" => medium * 3.0 / 4.0,
            "small" => medium * 8.0 / 9.0,
            "medium" => medium,
            "large" => medium * 6.0 / 5.0,
            "x-large" => medium * 3.0 / 2.0,
            "xx-large" => medium * 2.0,
            "xxx-large" => medium * 3.0,
            "larger" => base.size * 1.2,
            "smaller" => base.size / 1.2,
            _ => return None,
        },
        Token::Percentage { unit_value, .. } => f64::from(unit_value) * base.size,
        Token::Number { value: 0.0, .. } => 0.0,
        Token::Dimension { value, unit, .. } => length_px(value, &unit, base)?,
        _ => return None,
    };
    (size >= 0.0 && size.is_finite()).then_some(size)
}

/// Signed CSS lengths in the context's font space.
pub(crate) fn length_px(value: f32, unit: &str, base: FontBase) -> Option<f64> {
    Some(
        f64::from(value)
            * match &*unit.to_ascii_lowercase() {
                "px" => 1.0,
                "pt" => 4.0 / 3.0,
                "pc" => 16.0,
                "in" => 96.0,
                "cm" => 96.0 / 2.54,
                "mm" => 96.0 / 25.4,
                "q" => 96.0 / 101.6,
                "em" => base.size,
                "rem" => base.root_size,
                "ex" | "ch" => base.size / 2.0,
                _ => return None,
            },
    )
}

const WIDE_KEYWORDS: [&str; 6] = [
    "inherit",
    "initial",
    "unset",
    "default",
    "revert",
    "revert-layer",
];

fn parse_families(input: &mut Parser<'_>) -> Option<String> {
    let mut families = Vec::new();
    loop {
        let family = match input.next().ok()?.clone() {
            Token::QuotedString(name) => {
                let mut quoted = String::new();
                cssparser::serialize_string(&name, &mut quoted).ok()?;
                quoted
            },
            Token::Ident(first) => {
                let mut words = vec![first.to_string()];
                while let Ok(word) = input.try_parse(|i| i.expect_ident_cloned()) {
                    words.push(word.to_string());
                }
                if words.len() == 1 && WIDE_KEYWORDS.contains(&&*words[0].to_ascii_lowercase()) {
                    return None;
                }
                words.join(" ")
            },
            _ => return None,
        };
        families.push(family);
        if input.is_exhausted() {
            break;
        }
        input.expect_comma().ok()?;
    }
    Some(families.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font(source: &str) -> Option<String> {
        CanvasFont::parse(source, FontBase::default()).map(|f| f.serialize())
    }

    #[test]
    fn the_font_shorthand_parses_and_serializes() {
        assert_eq!(font("10px sans-serif").as_deref(), Some("10px sans-serif"));
        assert_eq!(font("bold 12px serif").as_deref(), Some("bold 12px serif"));
        assert_eq!(
            font("small-caps italic 400 12px/2 Unknown Font, sans-serif").as_deref(),
            Some("italic small-caps 12px Unknown Font, sans-serif")
        );
        assert_eq!(
            font("italic 300 12px 'A B'").as_deref(),
            Some("italic 300 12px \"A B\"")
        );
        assert_eq!(font("2em serif").as_deref(), Some("20px serif"));
        assert_eq!(font("1000% serif").as_deref(), Some("100px serif"));
        assert_eq!(font("10pt serif").as_deref(), Some("13.3333px serif"));
        assert_eq!(
            font("condensed 10px serif").as_deref(),
            Some("condensed 10px serif")
        );
        assert_eq!(font("12px"), None);
        assert_eq!(font("12px inherit"), None);
        assert_eq!(font("-1px serif"), None);
        assert_eq!(font("bold bold 12px serif"), None);
        assert!(font("message-box").is_some_and(|f| f != "message-box"));
    }
}
