use super::*;
use crate::values::{Interpolate, ResolveViewport};

keyword_value! {
    pub enum OutlineStyle {
        Auto => "auto",
        None => "none",
        Dotted => "dotted",
        Dashed => "dashed",
        Solid => "solid",
        Double => "double",
        Groove => "groove",
        Ridge => "ridge",
        Inset => "inset",
        Outset => "outset",
    }
}

impl ResolveViewport for OutlineStyle {}
impl Interpolate for OutlineStyle {}

/// `Inset` draws the outline inside the border edge, whatever its width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OutlineOffset {
    Inset,
    Length(Length),
}

impl OutlineOffset {
    pub const ZERO: Self = Self::Length(Length::ZERO);
}

impl ResolveViewport for OutlineOffset {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::Length(length) => Self::Length(length.resolve_relative(environment)),
            Self::Inset => Self::Inset,
        }
    }
}

impl Interpolate for OutlineOffset {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        match (*self, *other) {
            (Self::Length(from), Self::Length(to)) if from.unit == to.unit => {
                Self::Length(Length {
                    value: from.value + (to.value - from.value) * progress,
                    unit: from.unit,
                })
            },
            (from, _) if progress < 0.5 => from,
            (_, to) => to,
        }
    }
}

impl FromStr for OutlineOffset {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if input.trim().eq_ignore_ascii_case("inset") {
            return Ok(Self::Inset);
        }
        input.parse().map(Self::Length)
    }
}

impl fmt::Display for OutlineOffset {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inset => formatter.write_str("inset"),
            Self::Length(length) => length.fmt(formatter),
        }
    }
}
