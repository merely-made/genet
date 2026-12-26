mod feature;
mod known;

use std::fmt;

use cssparser::{Parser, Token};

pub(crate) use feature::Feature;
pub(crate) use known::{Kind, Known, Subject, Word};

use crate::values::RelativeLengthEnvironment;

type Error = cssparser::ParseError<()>;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Condition<S: Subject> {
    Feature(Feature<S>),
    Unknown(String),
    Group(Box<Self>),
    Not(Box<Self>),
    And(Vec<Self>),
    Or(Vec<Self>),
}

impl<S: Subject> Condition<S> {
    pub(crate) fn read(input: &mut Parser<'_>) -> Result<Self, Error> {
        Self::joined(input, true)
    }

    pub(crate) fn read_without_or(input: &mut Parser<'_>) -> Result<Self, Error> {
        Self::joined(input, false)
    }

    fn joined(input: &mut Parser<'_>, allows_or: bool) -> Result<Self, Error> {
        if takes(input, "not") {
            return Self::in_parentheses(input).map(|inner| Self::Not(Box::new(inner)));
        }
        let first = Self::in_parentheses(input)?;
        let (word, join): (_, fn(Vec<Self>) -> Self) = if takes(input, "and") {
            ("and", Self::And)
        } else if allows_or && takes(input, "or") {
            ("or", Self::Or)
        } else {
            return Ok(first);
        };
        let mut parts = vec![first, Self::in_parentheses(input)?];
        while takes(input, word) {
            parts.push(Self::in_parentheses(input)?);
        }
        Ok(join(parts))
    }

    fn in_parentheses(input: &mut Parser<'_>) -> Result<Self, Error> {
        match input.next()?.clone() {
            Token::ParenthesisBlock => input.parse_nested_block(|block| {
                block
                    .try_parse(|block| {
                        let feature = Feature::read(block).ok_or_else(invalid)?;
                        block.expect_exhausted()?;
                        Ok(Self::Feature(feature))
                    })
                    .or_else(|_: Error| {
                        block.try_parse(|block| {
                            let inner = Self::read(block)?;
                            block.expect_exhausted()?;
                            Ok(Self::Group(Box::new(inner)))
                        })
                    })
                    .or_else(|_: Error| Ok(Self::Unknown(format!("({})", any_value(block)?))))
            }),
            Token::Function(name) => input.parse_nested_block(|block| {
                Ok(Self::Unknown(format!("{name}({})", any_value(block)?)))
            }),
            _ => Err(Error::unexpected_token()),
        }
    }

    pub(crate) fn holds(
        &self,
        subject: &S,
        environment: RelativeLengthEnvironment<'_>,
    ) -> Option<bool> {
        match self {
            Self::Feature(feature) => Some(feature.holds(subject, environment)),
            Self::Unknown(_) => None,
            Self::Group(inner) => inner.holds(subject, environment),
            Self::Not(inner) => inner.holds(subject, environment).map(|holds| !holds),
            Self::And(parts) => decided(parts, false, subject, environment),
            Self::Or(parts) => decided(parts, true, subject, environment),
        }
    }

    pub(crate) fn features(&self) -> Vec<&Feature<S>> {
        match self {
            Self::Feature(feature) => vec![feature],
            Self::Unknown(_) => Vec::new(),
            Self::Group(inner) | Self::Not(inner) => inner.features(),
            Self::And(parts) | Self::Or(parts) => parts.iter().flat_map(Self::features).collect(),
        }
    }

    pub(crate) fn is_known(&self) -> bool {
        match self {
            Self::Feature(_) => true,
            Self::Unknown(_) => false,
            Self::Group(inner) | Self::Not(inner) => inner.is_known(),
            Self::And(parts) | Self::Or(parts) => parts.iter().all(Self::is_known),
        }
    }
}

fn decided<S: Subject>(
    parts: &[Condition<S>],
    decisive: bool,
    subject: &S,
    environment: RelativeLengthEnvironment<'_>,
) -> Option<bool> {
    let mut result = Some(!decisive);
    for part in parts {
        match part.holds(subject, environment) {
            Some(holds) if holds == decisive => return Some(decisive),
            Some(_) => {},
            None => result = None,
        }
    }
    result
}

fn invalid() -> Error {
    Error::custom(())
}

fn any_value<'i>(input: &mut Parser<'i>) -> Result<&'i str, Error> {
    let start = input.position();
    input.expect_no_error_token()?;
    Ok(input.slice_from(start))
}

pub(crate) fn takes(input: &mut Parser<'_>, keyword: &str) -> bool {
    input
        .try_parse(|input| input.expect_ident_matching(keyword))
        .is_ok()
}

impl<S: Subject> fmt::Display for Condition<S> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut join = |parts: &[Self], word: &str| {
            for (index, part) in parts.iter().enumerate() {
                if index > 0 {
                    write!(formatter, " {word} ")?;
                }
                part.fmt(formatter)?;
            }
            Ok(())
        };
        match self {
            Self::And(parts) => join(parts, "and"),
            Self::Or(parts) => join(parts, "or"),
            Self::Feature(feature) => write!(formatter, "({feature})"),
            Self::Unknown(source) => formatter.write_str(source),
            Self::Group(inner) => write!(formatter, "({inner})"),
            Self::Not(inner) => write!(formatter, "not {inner}"),
        }
    }
}
