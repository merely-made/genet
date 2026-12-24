use std::{fmt, ops::RangeInclusive};

use cssparser::{Parser, Token};

use super::read::{attempt, skip_block};
use super::{calc, format_number, numeric::NumericKind};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Integer {
    Plain(i32),
    Math(f32),
}

impl Integer {
    pub fn value(self) -> i32 {
        match self {
            Self::Plain(value) => value,
            Self::Math(value) => (f64::from(value) + 0.5).floor() as i32,
        }
    }

    pub(crate) fn computed(self, allowed: &RangeInclusive<i32>) -> Self {
        Self::Plain(self.value().clamp(*allowed.start(), *allowed.end()))
    }

    pub(crate) fn read(parser: &mut Parser<'_>, allowed: &RangeInclusive<i32>) -> Option<Self> {
        attempt(parser, |parser| {
            parser.skip_whitespace();
            let start = parser.position();
            match parser.next().ok()? {
                Token::Number {
                    int_value: Some(value),
                    ..
                } => allowed.contains(value).then_some(Self::Plain(*value)),
                Token::Function(_) => {
                    skip_block(parser)?;
                    calc::parse_unbounded(parser.slice_from(start), NumericKind::Number)
                        .map(Self::Math)
                },
                _ => None,
            }
        })
    }
}

impl fmt::Display for Integer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Plain(value) => value.fmt(formatter),
            Self::Math(value) if value.is_nan() => formatter.write_str("calc(NaN)"),
            Self::Math(value) => write!(formatter, "calc({})", format_number(*value)),
        }
    }
}
