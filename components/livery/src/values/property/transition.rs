use cssparser::Parser;

use super::*;
use crate::values::read::{component, named, take, whole};
use crate::values::{CommaList, Direction, WritingMode};
use crate::{PropertyId, ShorthandId};

#[derive(Clone, Debug, PartialEq)]
pub enum TransitionProperty {
    None,
    Targets(CommaList<TransitionTarget>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TransitionTarget {
    All,
    Longhand(PropertyId),
    Shorthand(ShorthandId),
    Unknown(Box<str>),
}

keyword_value! {
    pub enum TransitionBehavior {
        Normal => "normal",
        AllowDiscrete => "allow-discrete",
    }
}

impl TransitionProperty {
    pub const ALL: Self = Self::Targets(CommaList::one(TransitionTarget::All));

    pub fn targets(&self) -> &[TransitionTarget] {
        match self {
            Self::None => &[],
            Self::Targets(targets) => targets.items(),
        }
    }

    pub fn position(
        &self,
        property: PropertyId,
        writing_mode: WritingMode,
        direction: Direction,
    ) -> Option<usize> {
        let same = |id: PropertyId| id.to_physical(writing_mode, direction) == property;
        self.targets().iter().rposition(|target| match target {
            TransitionTarget::All => true,
            TransitionTarget::Longhand(id) => same(*id),
            TransitionTarget::Shorthand(id) => id.metadata().longhands.iter().copied().any(same),
            TransitionTarget::Unknown(_) => false,
        })
    }
}

impl TransitionTarget {
    pub(crate) fn named(name: &str) -> Option<Self> {
        const RESERVED: [&str; 7] = [
            "none",
            "default",
            "inherit",
            "initial",
            "unset",
            "revert",
            "revert-layer",
        ];
        if name.starts_with("--") {
            return Some(Self::Unknown(name.into()));
        }
        let lower = name.to_ascii_lowercase();
        if RESERVED.contains(&lower.as_str()) {
            return None;
        }
        Some(if lower == "all" {
            Self::All
        } else if let Some(property) = PropertyId::from_css_name(&lower) {
            Self::Longhand(property)
        } else if let Some(shorthand) = ShorthandId::from_css_name(&lower) {
            Self::Shorthand(shorthand)
        } else {
            Self::Unknown(name.into())
        })
    }
}

impl FromStr for TransitionTarget {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, |parser| Self::named(parser.expect_ident().ok()?))
            .ok_or(ParseError::expected("all or a property name"))
    }
}

impl fmt::Display for TransitionTarget {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::All => formatter.write_str("all"),
            Self::Longhand(property) => formatter.write_str(property.metadata().name),
            Self::Shorthand(shorthand) => formatter.write_str(shorthand.metadata().name),
            Self::Unknown(name) => cssparser::serialize_identifier(name, formatter),
        }
    }
}

impl FromStr for TransitionProperty {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if input.trim().eq_ignore_ascii_case("none") {
            return Ok(Self::None);
        }
        input.parse().map(Self::Targets)
    }
}

impl fmt::Display for TransitionProperty {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::Targets(targets) => targets.fmt(formatter),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TransitionParts {
    pub property: TransitionProperty,
    pub duration: CommaList<Duration>,
    pub timing: CommaList<TimingFunction>,
    pub delay: CommaList<Delay>,
    pub behavior: CommaList<TransitionBehavior>,
}

struct SingleTransition {
    target: Option<TransitionTarget>,
    duration: Duration,
    timing: TimingFunction,
    delay: Delay,
    behavior: TransitionBehavior,
}

impl SingleTransition {
    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        fn next<T: FromStr>(parser: &mut Parser<'_>) -> Option<T> {
            component(parser)?.parse().ok()
        }
        let (mut target, mut duration, mut timing, mut delay, mut behavior) =
            (None, None, None, None, None);
        while !parser.is_exhausted() {
            let taken = take(&mut duration, parser, next)
                || take(&mut delay, parser, next)
                || take(&mut timing, parser, TimingFunction::read)
                || take(&mut behavior, parser, next)
                || take(&mut target, parser, |parser| {
                    named(parser, &[("none", ())])
                        .map(|()| None)
                        .or_else(|| next(parser).map(Some))
                });
            taken.then_some(())?;
        }
        Some(Self {
            target: target.unwrap_or(Some(TransitionTarget::All)),
            duration: duration.unwrap_or(Duration::ZERO),
            timing: timing.unwrap_or(TimingFunction::Ease),
            delay: delay.unwrap_or(Delay::ZERO),
            behavior: behavior.unwrap_or(TransitionBehavior::Normal),
        })
    }

    fn write(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let has_delay = self.delay != Delay::ZERO;
        let has_duration = has_delay || self.duration != Duration::ZERO;
        let has_timing = self.timing != TimingFunction::Ease;
        let has_behavior = self.behavior != TransitionBehavior::Normal;
        let target = match &self.target {
            None => Some("none".to_owned()),
            Some(TransitionTarget::All) => {
                (!(has_duration || has_timing || has_behavior)).then(|| "all".to_owned())
            },
            Some(target) => Some(target.to_string()),
        };
        let parts = [
            target,
            has_duration.then(|| self.duration.to_string()),
            has_timing.then(|| self.timing.to_string()),
            has_delay.then(|| self.delay.to_string()),
            has_behavior.then(|| self.behavior.to_string()),
        ];
        formatter.write_str(&parts.into_iter().flatten().collect::<Vec<_>>().join(" "))
    }
}

impl FromStr for TransitionParts {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        const EXPECTED: ParseError = ParseError::expected("a list of transitions");
        let singles = crate::css_source::split_top_level(input, ',')
            .into_iter()
            .map(|single| {
                whole(single, |parser| {
                    (!parser.is_exhausted()).then_some(())?;
                    SingleTransition::read(parser)
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(EXPECTED)?;
        fn list<T>(
            singles: &[SingleTransition],
            part: impl Fn(&SingleTransition) -> T,
        ) -> Result<CommaList<T>, ParseError> {
            CommaList::of(singles.iter().map(part).collect()).ok_or(EXPECTED)
        }
        let property = if let [SingleTransition { target: None, .. }] = singles.as_slice() {
            TransitionProperty::None
        } else {
            singles
                .iter()
                .map(|single| single.target.clone())
                .collect::<Option<Vec<_>>>()
                .and_then(CommaList::of)
                .map(TransitionProperty::Targets)
                .ok_or(EXPECTED)?
        };
        Ok(Self {
            property,
            duration: list(&singles, |single| single.duration)?,
            timing: list(&singles, |single| single.timing.clone())?,
            delay: list(&singles, |single| single.delay)?,
            behavior: list(&singles, |single| single.behavior)?,
        })
    }
}

impl TransitionParts {
    pub fn serialize(&self) -> Option<String> {
        let count = self.property.targets().len().max(1);
        let same_length = self.duration.items().len() == count
            && self.timing.items().len() == count
            && self.delay.items().len() == count
            && self.behavior.items().len() == count;
        same_length.then(|| self.to_string())
    }
}

impl fmt::Display for TransitionParts {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for index in 0..self.property.targets().len().max(1) {
            if index > 0 {
                formatter.write_str(", ")?;
            }
            SingleTransition {
                target: self.property.targets().get(index).cloned(),
                duration: *self.duration.cycled(index),
                timing: self.timing.cycled(index).clone(),
                delay: *self.delay.cycled(index),
                behavior: *self.behavior.cycled(index),
            }
            .write(formatter)?;
        }
        Ok(())
    }
}
