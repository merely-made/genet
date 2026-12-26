use std::fmt;
use std::str::FromStr;

use cssparser::Parser;

use super::read::{attempt, named, value, whole};
use super::{
    Interpolate, LengthPercentage, ParseError, RelativeLengthEnvironment, ResolveViewport,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EdgeOffset {
    Start,
    Center,
    End,
    Offset(LengthPercentage),
    FromStart(LengthPercentage),
    FromEnd(LengthPercentage),
}

impl EdgeOffset {
    pub const MIDDLE: Self = Self::Offset(LengthPercentage::Percentage(0.5));

    pub fn length_percentage(self) -> LengthPercentage {
        match self {
            Self::Start => LengthPercentage::Percentage(0.0),
            Self::Center => LengthPercentage::Percentage(0.5),
            Self::End => LengthPercentage::Percentage(1.0),
            Self::Offset(offset) | Self::FromStart(offset) => offset,
            Self::FromEnd(offset) => offset.from_far_edge(),
        }
    }

    pub fn to_px(self, em: f32, extent: f32) -> f32 {
        self.length_percentage().to_px(em, 16.0, extent)
    }

    pub(crate) fn computed(self, environment: RelativeLengthEnvironment) -> Self {
        Self::Offset(self.length_percentage().resolve_relative(environment))
    }

    pub(crate) fn write(
        self,
        formatter: &mut fmt::Formatter<'_>,
        [start, end]: [&str; 2],
    ) -> fmt::Result {
        match self {
            Self::Start => formatter.write_str(start),
            Self::Center => formatter.write_str("center"),
            Self::End => formatter.write_str(end),
            Self::Offset(offset) => write!(formatter, "{offset}"),
            Self::FromStart(offset) => write!(formatter, "{start} {offset}"),
            Self::FromEnd(offset) => write!(formatter, "{end} {offset}"),
        }
    }
}

pub(crate) const HORIZONTAL: [&str; 2] = ["left", "right"];
pub(crate) const VERTICAL: [&str; 2] = ["top", "bottom"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Part {
    Horizontal(EdgeOffset),
    Vertical(EdgeOffset),
    Center,
    Offset(LengthPercentage),
}

impl Part {
    const KEYWORDS: [(&'static str, Self); 5] = [
        ("left", Self::Horizontal(EdgeOffset::Start)),
        ("right", Self::Horizontal(EdgeOffset::End)),
        ("top", Self::Vertical(EdgeOffset::Start)),
        ("bottom", Self::Vertical(EdgeOffset::End)),
        ("center", Self::Center),
    ];

    pub(crate) fn read(parser: &mut Parser<'_>) -> Option<Self> {
        named(parser, &Self::KEYWORDS).or_else(|| value(parser).map(Self::Offset))
    }

    fn horizontal(self) -> Option<EdgeOffset> {
        match self {
            Self::Horizontal(edge) => Some(edge),
            Self::Center => Some(EdgeOffset::Center),
            Self::Vertical(_) | Self::Offset(_) => None,
        }
    }

    fn vertical(self) -> Option<EdgeOffset> {
        match self {
            Self::Vertical(edge) => Some(edge),
            Self::Center => Some(EdgeOffset::Center),
            Self::Horizontal(_) | Self::Offset(_) => None,
        }
    }

    fn moved(self, offset: LengthPercentage) -> Option<Self> {
        let away = |edge| match edge {
            EdgeOffset::Start => EdgeOffset::FromStart(offset),
            _ => EdgeOffset::FromEnd(offset),
        };
        match self {
            Self::Horizontal(edge) => Some(Self::Horizontal(away(edge))),
            Self::Vertical(edge) => Some(Self::Vertical(away(edge))),
            Self::Center | Self::Offset(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgePosition {
    pub x: EdgeOffset,
    pub y: EdgeOffset,
}

impl EdgePosition {
    pub const CENTER: Self = Self {
        x: EdgeOffset::MIDDLE,
        y: EdgeOffset::MIDDLE,
    };

    pub fn used(self, em: f32, width: f32, height: f32) -> (f32, f32) {
        (self.x.to_px(em, width), self.y.to_px(em, height))
    }

    pub(crate) fn of_one(part: Part) -> Self {
        let (x, y) = match part {
            Part::Horizontal(x) => (x, EdgeOffset::Center),
            Part::Vertical(y) => (EdgeOffset::Center, y),
            Part::Offset(x) => (EdgeOffset::Offset(x), EdgeOffset::Center),
            Part::Center => (EdgeOffset::Center, EdgeOffset::Center),
        };
        Self { x, y }
    }

    pub(crate) fn of_two(first: Part, second: Part) -> Option<Self> {
        if let (Some(x), Some(y)) = (first.horizontal(), second.vertical()) {
            return Some(Self { x, y });
        }
        if let (Some(y), Some(x)) = (first.vertical(), second.horizontal()) {
            return Some(Self { x, y });
        }
        let or_offset = |edge: Option<EdgeOffset>, part| match part {
            Part::Offset(offset) => Some(EdgeOffset::Offset(offset)),
            _ => edge,
        };
        Some(Self {
            x: or_offset(first.horizontal(), first)?,
            y: or_offset(second.vertical(), second)?,
        })
    }

    pub(crate) fn read(parser: &mut Parser<'_>) -> Option<Self> {
        attempt(parser, Self::read_four)
            .or_else(|| {
                attempt(parser, |parser| {
                    Self::of_two(Part::read(parser)?, Part::read(parser)?)
                })
            })
            .or_else(|| Part::read(parser).map(Self::of_one))
    }

    pub(crate) fn read_with_three(parser: &mut Parser<'_>) -> Option<Self> {
        attempt(parser, Self::read_four)
            .or_else(|| attempt(parser, Self::read_three))
            .or_else(|| Self::read(parser))
    }

    fn read_three(parser: &mut Parser<'_>) -> Option<Self> {
        let named = |part: &Part| !matches!(part, Part::Offset(_));
        let first = Part::read(parser).filter(named)?;
        if let Some(offset) = value(parser) {
            return Self::of_two(first.moved(offset)?, Part::read(parser).filter(named)?);
        }
        let second = Part::read(parser)?;
        Self::of_two(first, second.moved(value(parser)?)?)
    }

    fn read_four(parser: &mut Parser<'_>) -> Option<Self> {
        let mut edge = || Part::read(parser)?.moved(value(parser)?);
        Self::of_two(edge()?, edge()?)
    }
}

impl FromStr for EdgePosition {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read).ok_or_else(|| ParseError::expected("a position"))
    }
}

impl fmt::Display for EdgePosition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.x.write(formatter, HORIZONTAL)?;
        formatter.write_str(" ")?;
        self.y.write(formatter, VERTICAL)
    }
}

impl ResolveViewport for EdgePosition {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        Self {
            x: self.x.computed(environment),
            y: self.y.computed(environment),
        }
    }
}

impl Interpolate for EdgeOffset {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        self.length_percentage()
            .between(&to.length_percentage(), progress)
            .map(Self::Offset)
    }
}

impl Interpolate for EdgePosition {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        Some(Self {
            x: self.x.between(&to.x, progress)?,
            y: self.y.between(&to.y, progress)?,
        })
    }
}
