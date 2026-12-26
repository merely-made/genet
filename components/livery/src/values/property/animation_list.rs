use std::ops::RangeInclusive;

use cssparser::{Parser, Token};

use super::*;
use crate::values::read::{keyword, named, take, value, whole};
use crate::values::{CommaList, Numeric, NumericKind, ResolveViewport};

keyword_value! {
    pub enum AnimationPlayState {
        Running => "running",
        Paused => "paused",
    }
}

keyword_value! {
    pub enum AnimationDirection {
        Normal => "normal",
        Reverse => "reverse",
        Alternate => "alternate",
        AlternateReverse => "alternate-reverse",
    }
}

keyword_value! {
    pub enum AnimationFillMode {
        None => "none",
        Forwards => "forwards",
        Backwards => "backwards",
        Both => "both",
    }
}

impl AnimationFillMode {
    pub fn fills_before(self) -> bool {
        matches!(self, Self::Backwards | Self::Both)
    }

    pub fn fills_after(self) -> bool {
        matches!(self, Self::Forwards | Self::Both)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AnimationName {
    None,
    Name(Box<str>),
}

impl AnimationName {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::None => None,
            Self::Name(name) => Some(name),
        }
    }

    pub(crate) fn read(parser: &mut Parser<'_>) -> Option<Self> {
        named(parser, &[("none", ())])
            .map(|()| Self::None)
            .or_else(|| Self::read_name(parser).map(Self::Name))
    }

    pub(crate) fn read_name(parser: &mut Parser<'_>) -> Option<Box<str>> {
        match parser.next().ok()? {
            Token::Ident(name) if !reserved(name) => Some(name.as_ref().into()),
            Token::QuotedString(name) if !name.is_empty() => Some(name.as_ref().into()),
            _ => None,
        }
    }
}

fn reserved(name: &str) -> bool {
    [
        "none",
        "default",
        "initial",
        "inherit",
        "unset",
        "revert",
        "revert-layer",
        "revert-rule",
    ]
    .iter()
    .any(|word| name.eq_ignore_ascii_case(word))
}

impl FromStr for AnimationName {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read).ok_or(ParseError::expected("none or the name of an animation"))
    }
}

impl fmt::Display for AnimationName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::Name(name) if reserved(name) => cssparser::serialize_string(name, formatter),
            Self::Name(name) => cssparser::serialize_identifier(name, formatter),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnimationDuration {
    Auto,
    Time(Duration),
}

impl AnimationDuration {
    pub fn milliseconds(self) -> f32 {
        match self {
            Self::Auto => 0.0,
            Self::Time(time) => time.milliseconds(),
        }
    }
}

impl FromStr for AnimationDuration {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if input.trim().eq_ignore_ascii_case("auto") {
            Ok(Self::Auto)
        } else {
            input.parse().map(Self::Time)
        }
    }
}

impl fmt::Display for AnimationDuration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::Time(time) => time.fmt(formatter),
        }
    }
}

impl ResolveViewport for AnimationDuration {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::Auto => Self::Auto,
            Self::Time(time) => Self::Time(time.resolve_relative_lengths(environment)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnimationIterationCount {
    Infinite,
    Number(Numeric),
}

const COUNTS: RangeInclusive<f32> = 0.0..=f32::MAX;

impl AnimationIterationCount {
    pub const ONE: Self = Self::Number(Numeric::number(1.0));

    pub fn value(self) -> f64 {
        match self {
            Self::Infinite => f64::INFINITY,
            Self::Number(number) => f64::from(number.computed(&COUNTS).value()),
        }
    }
}

impl FromStr for AnimationIterationCount {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, |parser| {
            named(parser, &[("infinite", Self::Infinite)])
                .or_else(|| Numeric::read(parser, NumericKind::Number, &COUNTS).map(Self::Number))
        })
        .ok_or(ParseError::expected(
            "infinite or a number that is not negative",
        ))
    }
}

impl fmt::Display for AnimationIterationCount {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Infinite => formatter.write_str("infinite"),
            Self::Number(number) => number.fmt(formatter),
        }
    }
}

impl ResolveViewport for AnimationIterationCount {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, _environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::Infinite => Self::Infinite,
            Self::Number(number) => Self::Number(number.computed(&COUNTS)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnimationParts {
    pub names: CommaList<AnimationName>,
    pub durations: CommaList<AnimationDuration>,
    pub timings: CommaList<TimingFunction>,
    pub delays: CommaList<Delay>,
    pub counts: CommaList<AnimationIterationCount>,
    pub directions: CommaList<AnimationDirection>,
    pub fills: CommaList<AnimationFillMode>,
    pub plays: CommaList<AnimationPlayState>,
}

struct SingleAnimation {
    name: AnimationName,
    duration: AnimationDuration,
    timing: TimingFunction,
    delay: Delay,
    count: AnimationIterationCount,
    direction: AnimationDirection,
    fill: AnimationFillMode,
    play: AnimationPlayState,
}

impl SingleAnimation {
    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        let (mut name, mut duration, mut timing, mut delay) = (None, None, None, None);
        let (mut count, mut direction, mut fill, mut play) = (None, None, None, None);
        while !parser.is_exhausted() {
            let taken = take(&mut duration, parser, value)
                || duration.is_some() && take(&mut delay, parser, value)
                || take(&mut timing, parser, TimingFunction::read)
                || take(&mut count, parser, value)
                || take(&mut direction, parser, keyword)
                || take(&mut fill, parser, keyword)
                || take(&mut play, parser, keyword)
                || take(&mut name, parser, AnimationName::read);
            taken.then_some(())?;
        }
        Some(Self {
            name: name.unwrap_or(AnimationName::None),
            duration: duration.unwrap_or(AnimationDuration::Auto),
            timing: timing.unwrap_or(TimingFunction::Ease),
            delay: delay.unwrap_or(Delay::ZERO),
            count: count.unwrap_or(AnimationIterationCount::ONE),
            direction: direction.unwrap_or(AnimationDirection::Normal),
            fill: fill.unwrap_or(AnimationFillMode::None),
            play: play.unwrap_or(AnimationPlayState::Running),
        })
    }

    fn write(&self) -> String {
        fn reads_as<T: FromStr>(name: &str) -> bool {
            name.parse::<T>().is_ok()
        }
        let name = self.name.as_str().map(|_| self.name.to_string());
        let taken = |reads: fn(&str) -> bool| name.as_deref().is_some_and(reads);
        let has_delay = self.delay != Delay::ZERO;
        let has_duration = has_delay
            || self.duration != AnimationDuration::Auto
            || taken(reads_as::<AnimationDuration>);
        let duration = match self.duration {
            AnimationDuration::Auto => AnimationDuration::Time(Duration::ZERO),
            time => time,
        };
        let has_timing = self.timing != TimingFunction::Ease || taken(reads_as::<TimingFunction>);
        let has_count = self.count != AnimationIterationCount::ONE
            || taken(reads_as::<AnimationIterationCount>);
        let has_direction =
            self.direction != AnimationDirection::Normal || taken(reads_as::<AnimationDirection>);
        let has_fill = self.fill != AnimationFillMode::None || taken(reads_as::<AnimationFillMode>);
        let has_play =
            self.play != AnimationPlayState::Running || taken(reads_as::<AnimationPlayState>);
        let parts = [
            has_duration.then(|| duration.to_string()),
            has_timing.then(|| self.timing.to_string()),
            has_delay.then(|| self.delay.to_string()),
            has_count.then(|| self.count.to_string()),
            has_direction.then(|| self.direction.to_string()),
            has_fill.then(|| self.fill.to_string()),
            has_play.then(|| self.play.to_string()),
            name,
        ];
        let said: Vec<_> = parts.into_iter().flatten().collect();
        if said.is_empty() {
            "none".to_owned()
        } else {
            said.join(" ")
        }
    }
}

impl FromStr for AnimationParts {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        const EXPECTED: ParseError = ParseError::expected("a list of animations");
        fn list<T>(
            singles: &[SingleAnimation],
            part: impl Fn(&SingleAnimation) -> T,
        ) -> Result<CommaList<T>, ParseError> {
            CommaList::of(singles.iter().map(part).collect()).ok_or(EXPECTED)
        }
        let singles = crate::css_source::split_top_level(input, ',')
            .into_iter()
            .map(|single| {
                whole(single, |parser| {
                    (!parser.is_exhausted()).then_some(())?;
                    SingleAnimation::read(parser)
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(EXPECTED)?;
        Ok(Self {
            names: list(&singles, |single| single.name.clone())?,
            durations: list(&singles, |single| single.duration)?,
            timings: list(&singles, |single| single.timing.clone())?,
            delays: list(&singles, |single| single.delay)?,
            counts: list(&singles, |single| single.count)?,
            directions: list(&singles, |single| single.direction)?,
            fills: list(&singles, |single| single.fill)?,
            plays: list(&singles, |single| single.play)?,
        })
    }
}

impl AnimationParts {
    pub fn serialize(&self) -> Option<String> {
        let count = self.names.items().len();
        let same_length = self.durations.items().len() == count
            && self.timings.items().len() == count
            && self.delays.items().len() == count
            && self.counts.items().len() == count
            && self.directions.items().len() == count
            && self.fills.items().len() == count
            && self.plays.items().len() == count;
        same_length.then(|| {
            (0..count)
                .map(|index| {
                    SingleAnimation {
                        name: self.names.cycled(index).clone(),
                        duration: *self.durations.cycled(index),
                        timing: self.timings.cycled(index).clone(),
                        delay: *self.delays.cycled(index),
                        count: *self.counts.cycled(index),
                        direction: *self.directions.cycled(index),
                        fill: *self.fills.cycled(index),
                        play: *self.plays.cycled(index),
                    }
                    .write()
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
    }
}
