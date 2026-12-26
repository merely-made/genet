use super::*;
use crate::values::{Interpolate, ResolveViewport};

pub type TextDecorationColor = crate::values::Color;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TextDecorationLine(u8);

impl TextDecorationLine {
    pub const NONE: Self = Self(0);
    pub const UNDERLINE: Self = Self(1);
    pub const OVERLINE: Self = Self(1 << 1);
    pub const LINE_THROUGH: Self = Self(1 << 2);
    pub const BLINK: Self = Self(1 << 3);
    pub const SPELLING_ERROR: Self = Self(1 << 4);
    pub const GRAMMAR_ERROR: Self = Self(1 << 5);

    const TOGETHER: [(Self, &str); 4] = [
        (Self::UNDERLINE, "underline"),
        (Self::OVERLINE, "overline"),
        (Self::LINE_THROUGH, "line-through"),
        (Self::BLINK, "blink"),
    ];
    const ALONE: [(Self, &str); 3] = [
        (Self::NONE, "none"),
        (Self::SPELLING_ERROR, "spelling-error"),
        (Self::GRAMMAR_ERROR, "grammar-error"),
    ];

    pub const fn contains(self, line: Self) -> bool {
        self.0 & line.0 != 0
    }

    pub const fn contains_underline(self) -> bool {
        self.contains(Self::UNDERLINE)
    }
}

impl FromStr for TextDecorationLine {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        const EXPECTED: ParseError = ParseError::expected("text-decoration-line keywords");
        let named = |lines: &[(Self, &str)], word: &str| {
            let mut lines = lines.iter();
            lines
                .find(|(_, name)| word.eq_ignore_ascii_case(name))
                .map(|(line, _)| *line)
        };
        if let Some(line) = named(&Self::ALONE, input.trim()) {
            return Ok(line);
        }
        let mut lines = Self::NONE;
        for word in input.split_ascii_whitespace() {
            let line = named(&Self::TOGETHER, word).ok_or(EXPECTED)?;
            if lines.contains(line) {
                return Err(ParseError::expected("unique text-decoration-line keywords"));
            }
            lines.0 |= line.0;
        }
        (lines != Self::NONE).then_some(lines).ok_or(EXPECTED)
    }
}

impl fmt::Display for TextDecorationLine {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some((_, name)) = Self::ALONE.iter().find(|(line, _)| line == self) {
            return formatter.write_str(name);
        }
        let named = Self::TOGETHER
            .iter()
            .filter(|(line, _)| self.contains(*line));
        for (place, (_, name)) in named.enumerate() {
            if place > 0 {
                formatter.write_str(" ")?;
            }
            formatter.write_str(name)?;
        }
        Ok(())
    }
}

keyword_value! {
    pub enum TextDecorationStyle {
        Solid => "solid",
        Double => "double",
        Dotted => "dotted",
        Dashed => "dashed",
        Wavy => "wavy",
    }
}

keyword_value! {
    pub enum TextDecorationSkipInk {
        Auto => "auto",
        None => "none",
        All => "all",
    }
}

keyword_value! {
    pub enum UnderlineHeight {
        Auto => "auto",
        FromFont => "from-font",
        Under => "under",
    }
}

keyword_value! {
    pub enum UnderlineSide {
        Auto => "auto",
        Left => "left",
        Right => "right",
    }
}

/// Where an underline lies: how far below the text, and on which side of vertical text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TextUnderlinePosition {
    pub height: UnderlineHeight,
    pub side: UnderlineSide,
}

impl TextUnderlinePosition {
    pub const AUTO: Self = Self {
        height: UnderlineHeight::Auto,
        side: UnderlineSide::Auto,
    };
}

impl FromStr for TextUnderlinePosition {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        const EXPECTED: ParseError = ParseError::expected("a text-underline-position");
        if input.trim().eq_ignore_ascii_case("auto") {
            return Ok(Self::AUTO);
        }
        let mut position = Self::AUTO;
        for word in input.split_ascii_whitespace() {
            match (word.parse(), word.parse()) {
                (Ok(UnderlineHeight::Auto), _) => return Err(EXPECTED),
                (Ok(height), _) if position.height == UnderlineHeight::Auto => {
                    position.height = height;
                },
                (_, Ok(side)) if position.side == UnderlineSide::Auto => position.side = side,
                _ => return Err(EXPECTED),
            }
        }
        (position != Self::AUTO).then_some(position).ok_or(EXPECTED)
    }
}

impl fmt::Display for TextUnderlinePosition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self {
                height,
                side: UnderlineSide::Auto,
            } => height.fmt(formatter),
            Self {
                height: UnderlineHeight::Auto,
                side,
            } => side.fmt(formatter),
            Self { height, side } => write!(formatter, "{height} {side}"),
        }
    }
}

/// How far the lines of a box stay inside its ends, or reach beyond them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextDecorationInset {
    Auto,
    Ends { start: Length, end: Length },
}

impl TextDecorationInset {
    pub const ZERO: Self = Self::Ends {
        start: Length::ZERO,
        end: Length::ZERO,
    };
}

impl FromStr for TextDecorationInset {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if input.trim().eq_ignore_ascii_case("auto") {
            return Ok(Self::Auto);
        }
        let (start, end) = match *split_top_level(input) {
            [both] => (both, both),
            [start, end] => (start, end),
            _ => return Err(ParseError::expected("auto or one or two lengths")),
        };
        Ok(Self::Ends {
            start: start.parse()?,
            end: end.parse()?,
        })
    }
}

impl fmt::Display for TextDecorationInset {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::Ends { start, end } if start == end => start.fmt(formatter),
            Self::Ends { start, end } => write!(formatter, "{start} {end}"),
        }
    }
}

impl ResolveViewport for TextDecorationInset {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::Auto => Self::Auto,
            Self::Ends { start, end } => Self::Ends {
                start: start.resolve_relative(environment),
                end: end.resolve_relative(environment),
            },
        }
    }
}

impl ResolveViewport for TextDecorationSkipInk {}
impl ResolveViewport for TextUnderlinePosition {}
impl ResolveViewport for TextDecorationStyle {}
impl Interpolate for TextDecorationStyle {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextDecorationThickness {
    Auto,
    FromFont,
    Length(LengthPercentage),
}

impl FromStr for TextDecorationThickness {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        match input.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "from-font" => Ok(Self::FromFont),
            _ => input
                .parse()
                .map(Self::Length)
                .map_err(|_| ParseError::expected("auto, from-font or a length")),
        }
    }
}

impl fmt::Display for TextDecorationThickness {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::FromFont => formatter.write_str("from-font"),
            Self::Length(length) => length.fmt(formatter),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextUnderlineOffset {
    Auto,
    Length(LengthPercentage),
}

impl FromStr for TextUnderlineOffset {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if input.trim().eq_ignore_ascii_case("auto") {
            return Ok(Self::Auto);
        }
        input
            .parse()
            .map(Self::Length)
            .map_err(|_| ParseError::expected("auto or a length"))
    }
}

impl fmt::Display for TextUnderlineOffset {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::Length(length) => length.fmt(formatter),
        }
    }
}

macro_rules! resolves_its_length {
    ($($name:ident),+) => {
        $(impl ResolveViewport for $name {
            const RESOLVES_RELATIVE: bool = true;

            fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
                match *self {
                    Self::Length(length) => Self::Length(length.resolve_relative(environment)),
                    keyword => keyword,
                }
            }
        })+
    };
}

resolves_its_length!(TextDecorationThickness, TextUnderlineOffset);
