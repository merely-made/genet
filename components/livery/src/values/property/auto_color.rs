use super::*;
use crate::values::{Color, Interpolate, ResolveViewport, SystemColor};

/// `auto | <color>`. What `auto` stands for depends on the property and is settled when the color
/// is used, so it inherits as `auto`.
#[derive(Clone, Debug, PartialEq)]
pub enum AutoColor {
    Auto,
    Color(ComputedColor),
}

impl AutoColor {
    /// `accent-color`, where `auto` is the system's own.
    pub fn used_accent(&self, context: UsedColorContext) -> Color {
        match self {
            Self::Auto => ComputedColor::System(SystemColor::AccentColor).resolve_used(context),
            Self::Color(color) => color.resolve_used(context),
        }
    }

    /// `outline-color`, where `auto` is the accent color beside `outline-style: auto` and
    /// `currentcolor` beside any other style.
    pub fn used_outline(
        &self,
        style: OutlineStyle,
        accent: &Self,
        context: UsedColorContext,
    ) -> Color {
        match self {
            Self::Auto if style == OutlineStyle::Auto => accent.used_accent(context),
            Self::Auto => ComputedColor::CURRENT_COLOR.resolve_used(context),
            Self::Color(color) => color.resolve_used(context),
        }
    }

    #[must_use]
    pub fn map(self, resolve: impl FnOnce(ComputedColor) -> ComputedColor) -> Self {
        match self {
            Self::Auto => Self::Auto,
            Self::Color(color) => Self::Color(resolve(color)),
        }
    }
}

impl ResolveViewport for AutoColor {}

impl Interpolate for AutoColor {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        match (self, other) {
            (Self::Color(from), Self::Color(to)) => Self::Color(from.interpolate(to, progress)),
            _ if progress < 0.5 => self.clone(),
            _ => other.clone(),
        }
    }
}

impl FromStr for AutoColor {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if input.trim().eq_ignore_ascii_case("auto") {
            return Ok(Self::Auto);
        }
        input.parse().map(Self::Color)
    }
}

impl fmt::Display for AutoColor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::Color(color) => color.fmt(formatter),
        }
    }
}
