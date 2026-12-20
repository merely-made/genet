use std::{fmt, str::FromStr};

use super::{Color, SpecifiedColor, SystemColor};
use crate::media::SystemPalette;
use crate::values::ColorScheme;
use crate::values::ParseError;

#[derive(Clone, Debug, PartialEq)]
pub enum ComputedColor {
    Absolute(Color),
    CurrentColor,
    System(SystemColor),
    Expression(Box<SpecifiedColor>),
}

#[derive(Clone, Copy)]
pub struct UsedColorContext {
    current_color: Color,
    palette: SystemPalette,
    scheme: ColorScheme,
}

impl UsedColorContext {
    pub fn with_palette(current_color: Color, palette: SystemPalette, scheme: ColorScheme) -> Self {
        Self {
            current_color,
            palette,
            scheme,
        }
    }

    pub fn legacy(current_color: Color) -> Self {
        Self::with_palette(current_color, SystemPalette::default(), ColorScheme::Light)
    }

    fn system_color(self, color: SystemColor) -> Color {
        self.palette.get(self.scheme, color)
    }
}

impl ComputedColor {
    pub const TRANSPARENT: Self = Self::Absolute(Color::TRANSPARENT);
    pub const CURRENT_COLOR: Self = Self::CurrentColor;
    pub const CANVAS_TEXT: Self = Self::System(SystemColor::CanvasText);

    pub fn resolve_used(&self, context: UsedColorContext) -> Color {
        match self {
            Self::Absolute(color) => *color,
            Self::CurrentColor => context.current_color,
            Self::System(system) => context.system_color(*system),
            Self::Expression(expression) => resolve_expression(expression, context),
        }
    }

    pub fn resolve_system_colors(&self, context: UsedColorContext) -> Self {
        match self {
            Self::Absolute(_) | Self::CurrentColor => self.clone(),
            Self::System(system) => Self::Absolute(context.system_color(*system)),
            Self::Expression(expression) => {
                let mut css = expression.to_string();
                for system in SystemColor::all() {
                    replace_keyword(
                        &mut css,
                        system.css_name(),
                        &context.system_color(system).to_string(),
                    );
                }
                css.parse::<Self>().expect(
                    "a validated specified color stays valid after system colors become absolute",
                )
            },
        }
    }

    pub fn to_srgb(&self) -> Option<(f32, f32, f32, f32)> {
        match self {
            Self::Absolute(color) => color.to_srgb(),
            Self::CurrentColor | Self::System(_) | Self::Expression(_) => None,
        }
    }

    pub fn to_srgb8(&self) -> Option<(u8, u8, u8, u8)> {
        match self {
            Self::Absolute(color) => color.to_srgb8(),
            Self::CurrentColor | Self::System(_) | Self::Expression(_) => None,
        }
    }

    pub fn interpolate(&self, other: &Self, progress: f32) -> Self {
        match (self, other) {
            (Self::Absolute(from), Self::Absolute(to)) => {
                Self::Absolute(from.interpolate(*to, progress))
            },
            _ if progress.clamp(0.0, 1.0) < 0.5 => self.clone(),
            _ => other.clone(),
        }
    }

    pub fn interpolate_used(
        &self,
        other: &Self,
        from_context: UsedColorContext,
        to_context: UsedColorContext,
        progress: f32,
    ) -> Self {
        Self::Absolute(
            self.resolve_used(from_context)
                .interpolate(other.resolve_used(to_context), progress),
        )
    }
}

impl From<Color> for ComputedColor {
    fn from(color: Color) -> Self {
        match color {
            Color::CurrentColor => Self::CurrentColor,
            Color::System(system) => Self::System(system),
            Color::Absolute { .. } => Self::Absolute(color),
        }
    }
}

impl FromStr for ComputedColor {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let specified = input.parse::<SpecifiedColor>()?;
        Ok(match specified.resolved() {
            Some(color) => Self::from(color),
            None => Self::Expression(Box::new(specified)),
        })
    }
}

impl fmt::Display for ComputedColor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Absolute(color) => color.fmt(formatter),
            Self::CurrentColor => formatter.write_str("currentcolor"),
            Self::System(system) => formatter.write_str(system.css_name()),
            Self::Expression(expression) => expression.fmt(formatter),
        }
    }
}

impl PartialEq<Color> for ComputedColor {
    fn eq(&self, other: &Color) -> bool {
        matches!(self, Self::Absolute(color) if color == other)
            || matches!(self, Self::CurrentColor if *other == Color::CurrentColor)
            || matches!(self, Self::System(system) if *other == Color::System(*system))
    }
}

impl PartialEq<ComputedColor> for Color {
    fn eq(&self, other: &ComputedColor) -> bool {
        other == self
    }
}

fn resolve_expression(expression: &SpecifiedColor, context: UsedColorContext) -> Color {
    let mut css = expression.to_string();
    replace_keyword(&mut css, "currentcolor", &context.current_color.to_string());
    for system in SystemColor::all() {
        replace_keyword(
            &mut css,
            system.css_name(),
            &context.system_color(system).to_string(),
        );
    }
    css.parse::<Color>()
        .expect("a validated specified color resolves after its used context is supplied")
}

fn replace_keyword(source: &mut String, keyword: &str, replacement: &str) {
    let bytes = source.as_bytes();
    let mut output = String::with_capacity(source.len());
    let mut index = 0;
    while index < bytes.len() {
        let matches = bytes[index..]
            .get(..keyword.len())
            .is_some_and(|candidate| candidate.eq_ignore_ascii_case(keyword.as_bytes()));
        let before_is_ident = index > 0 && is_ident(bytes[index - 1]);
        let after = index + keyword.len();
        let after_is_ident = after < bytes.len() && is_ident(bytes[after]);
        if matches && !before_is_ident && !after_is_ident {
            output.push_str(replacement);
            index = after;
        } else {
            let ch = source[index..]
                .chars()
                .next()
                .expect("index remains on a character boundary");
            output.push(ch);
            index += ch.len_utf8();
        }
    }
    *source = output;
}

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contextual_expression_stays_retained_until_used_resolution() {
        let color = "color-mix(in srgb, currentcolor 100%, white)"
            .parse::<ComputedColor>()
            .unwrap();
        assert!(matches!(color, ComputedColor::Expression(_)));
        assert_eq!(
            color
                .resolve_used(UsedColorContext::legacy("#3568b8".parse().unwrap()))
                .to_srgb(),
            "#3568b8".parse::<Color>().unwrap().to_srgb()
        );
    }

    #[test]
    fn replacement_does_not_touch_an_identifier_substring() {
        let mut value = "color(currentcolorx currentcolor)".to_owned();
        replace_keyword(&mut value, "currentcolor", "red");
        assert_eq!(value, "color(currentcolorx red)");
    }
}
