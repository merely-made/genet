use std::{cmp::Ordering, fmt};

use cssparser::{Parser, Token};

use super::known::{Known, Subject, Value};
use crate::values::RelativeLengthEnvironment;
use crate::values::read::{attempt, skip_block, whole};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Comparison {
    Less,
    LessOrEqual,
    Equal,
    GreaterOrEqual,
    Greater,
}

impl Comparison {
    fn read(input: &mut Parser<'_>) -> Option<Self> {
        let &Token::Delim(first) = input.next().ok()? else {
            return None;
        };
        let mut or_equal = || {
            attempt(input, |input| {
                matches!(input.next_including_whitespace(), Ok(Token::Delim('='))).then_some(())
            })
            .is_some()
        };
        match first {
            '=' => Some(Self::Equal),
            '<' if or_equal() => Some(Self::LessOrEqual),
            '<' => Some(Self::Less),
            '>' if or_equal() => Some(Self::GreaterOrEqual),
            '>' => Some(Self::Greater),
            _ => None,
        }
    }

    const fn flipped(self) -> Self {
        match self {
            Self::Less => Self::Greater,
            Self::LessOrEqual => Self::GreaterOrEqual,
            Self::Equal => Self::Equal,
            Self::GreaterOrEqual => Self::LessOrEqual,
            Self::Greater => Self::Less,
        }
    }

    const fn direction(self) -> Option<bool> {
        match self {
            Self::Less | Self::LessOrEqual => Some(false),
            Self::Equal => None,
            Self::GreaterOrEqual | Self::Greater => Some(true),
        }
    }

    const fn accepts(self, order: Ordering) -> bool {
        match self {
            Self::Less => order.is_lt(),
            Self::LessOrEqual => order.is_le(),
            Self::Equal => order.is_eq(),
            Self::GreaterOrEqual => order.is_ge(),
            Self::Greater => order.is_gt(),
        }
    }

    const fn symbol(self) -> &'static str {
        match self {
            Self::Less => "<",
            Self::LessOrEqual => "<=",
            Self::Equal => "=",
            Self::GreaterOrEqual => ">=",
            Self::Greater => ">",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Asked {
    Exists,
    Named(Comparison, Value),
    Compared {
        before: Option<(Value, Comparison)>,
        after: Option<(Comparison, Value)>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Feature<S: Subject> {
    known: &'static Known<S>,
    asked: Asked,
}

const WEBKIT: &str = "-webkit-";

fn name(source: &str) -> Option<String> {
    whole(source, |input| {
        input
            .expect_ident()
            .ok()
            .map(|name| name.to_ascii_lowercase())
    })
}

fn find<S: Subject>(name: &str) -> Option<&'static Known<S>> {
    S::FEATURES.iter().find(|known| known.name == name)
}

fn bounded<S: Subject>(name: &str) -> Option<(&'static Known<S>, Comparison)> {
    if let Some(known) = find(name) {
        return Some((known, Comparison::Equal));
    }
    let (vendor, name) = match name.strip_prefix(WEBKIT) {
        Some(name) => (WEBKIT, name),
        None => ("", name),
    };
    let (name, bound) = match name.strip_prefix("min-") {
        Some(name) => (name, Comparison::GreaterOrEqual),
        None => (name.strip_prefix("max-")?, Comparison::LessOrEqual),
    };
    find(&format!("{vendor}{name}"))
        .filter(|known| known.is_range())
        .map(|known| (known, bound))
}

fn part<'i>(input: &mut Parser<'i>) -> Option<&'i str> {
    input.skip_whitespace();
    let start = input.position();
    loop {
        let before = input.state();
        let opens = match input.next() {
            Ok(Token::Colon | Token::Delim('<' | '>' | '=')) => {
                input.reset(&before);
                break;
            },
            Ok(
                Token::Function(_)
                | Token::ParenthesisBlock
                | Token::SquareBracketBlock
                | Token::CurlyBracketBlock,
            ) => true,
            Ok(_) => false,
            Err(_) => break,
        };
        if opens {
            skip_block(input)?;
        }
    }
    let part = input.slice_from(start).trim();
    (!part.is_empty()).then_some(part)
}

impl<S: Subject> Feature<S> {
    pub(super) fn read(input: &mut Parser<'_>) -> Option<Self> {
        let ranged = |source| find::<S>(&name(source)?).filter(|known| known.is_range());
        let first = part(input)?;
        if input.is_exhausted() {
            return Some(Self {
                known: find(&name(first)?)?,
                asked: Asked::Exists,
            });
        }
        if attempt(input, |input| input.expect_colon().ok()).is_some() {
            let (known, bound) = bounded(&name(first)?)?;
            return Some(Self {
                known,
                asked: Asked::Named(bound, known.read(part(input)?)?),
            });
        }
        let comparison = Comparison::read(input)?;
        let second = part(input)?;
        if !input.is_exhausted() {
            let next = Comparison::read(input)?;
            if comparison.direction()? != next.direction()? {
                return None;
            }
            let known = ranged(second)?;
            return Some(Self {
                known,
                asked: Asked::Compared {
                    before: Some((known.read(first)?, comparison)),
                    after: Some((next, known.read(part(input)?)?)),
                },
            });
        }
        let (known, before, after) = if let Some(known) = ranged(first) {
            (known, None, Some((comparison, known.read(second)?)))
        } else {
            let known = ranged(second)?;
            (known, Some((known.read(first)?, comparison)), None)
        };
        Some(Self {
            known,
            asked: Asked::Compared { before, after },
        })
    }

    pub(crate) fn name(&self) -> &'static str {
        self.known.name
    }

    pub(crate) fn measure(&self, environment: RelativeLengthEnvironment<'_>) {
        let measure = |value: &Value| {
            if let Value::Length(length) = value {
                let _ = length.resolve_relative(environment);
            }
        };
        match &self.asked {
            Asked::Exists => {},
            Asked::Named(_, value) => measure(value),
            Asked::Compared { before, after } => {
                before.iter().for_each(|(value, _)| measure(value));
                after.iter().for_each(|(_, value)| measure(value));
            },
        }
    }

    pub(super) fn holds(&self, subject: &S, environment: RelativeLengthEnvironment<'_>) -> bool {
        let holds = |comparison: Comparison, value| {
            self.known
                .order(subject, value, environment)
                .is_some_and(|order| comparison.accepts(order))
        };
        match &self.asked {
            Asked::Exists => self.known.exists(subject),
            Asked::Named(bound, value) => holds(*bound, value),
            Asked::Compared { before, after } => {
                before
                    .as_ref()
                    .is_none_or(|(value, comparison)| holds(comparison.flipped(), value))
                    && after
                        .as_ref()
                        .is_none_or(|(comparison, value)| holds(*comparison, value))
            },
        }
    }
}

impl<S: Subject> fmt::Display for Feature<S> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = self.known.name;
        match &self.asked {
            Asked::Exists => formatter.write_str(name),
            Asked::Named(bound, value) => {
                let (vendor, plain) = match name.strip_prefix(WEBKIT) {
                    Some(plain) => (WEBKIT, plain),
                    None => ("", name),
                };
                let prefix = match bound {
                    Comparison::GreaterOrEqual => "min-",
                    Comparison::LessOrEqual => "max-",
                    _ => "",
                };
                write!(formatter, "{vendor}{prefix}{plain}: {value}")
            },
            Asked::Compared { before, after } => {
                if let Some((value, comparison)) = before {
                    write!(formatter, "{value} {} ", comparison.symbol())?;
                }
                formatter.write_str(name)?;
                if let Some((comparison, value)) = after {
                    write!(formatter, " {} {value}", comparison.symbol())?;
                }
                Ok(())
            },
        }
    }
}
