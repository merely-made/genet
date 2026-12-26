use std::{cmp::Ordering, fmt, ops::RangeInclusive};

use cssparser::Parser;

use crate::values::read::whole;
use crate::values::{
    FontLengths, Integer, LengthPercentage, Numeric, NumericKind, RelativeLengthEnvironment,
};

pub(crate) trait Subject: Sized + 'static {
    const FEATURES: &'static [Known<Self>];
}

pub(crate) struct Known<S: 'static> {
    pub(crate) name: &'static str,
    pub(crate) kind: Kind<S>,
}

pub(crate) enum Kind<S: 'static> {
    Length(fn(&S) -> f32),
    Ratio(fn(&S) -> (f32, f32)),
    Integer(fn(&S) -> i32),
    Number(NumericKind, fn(&S) -> f32),
    Switch(fn(&S) -> bool),
    Words(&'static [Word<S>]),
}

pub(crate) struct Word<S> {
    text: &'static str,
    counts: bool,
    holds: fn(&S) -> bool,
}

impl<S> Word<S> {
    pub(crate) const fn new(text: &'static str, holds: fn(&S) -> bool) -> Self {
        Self {
            text,
            counts: true,
            holds,
        }
    }

    pub(crate) const fn off(text: &'static str, holds: fn(&S) -> bool) -> Self {
        Self {
            text,
            counts: false,
            holds,
        }
    }
}

impl<S> PartialEq for Known<S> {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl<S> fmt::Debug for Known<S> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Value {
    Length(LengthPercentage),
    Ratio(Numeric, Numeric),
    Integer(Integer),
    Number(Numeric),
    Infinite,
    Word(&'static str),
}

const POSITIVE: RangeInclusive<f32> = 0.0..=f32::INFINITY;

fn ratio(input: &mut Parser<'_>) -> Option<Value> {
    let mut number = |input: &mut Parser<'_>| Numeric::read(input, NumericKind::Number, &POSITIVE);
    let width = number(input)?;
    let height = if input.is_exhausted() {
        Numeric::number(1.0)
    } else {
        input.expect_delim('/').ok()?;
        number(input)?
    };
    Some(Value::Ratio(width, height))
}

impl<S> Known<S> {
    pub(super) const fn is_range(&self) -> bool {
        !matches!(self.kind, Kind::Switch(_) | Kind::Words(_))
    }

    pub(super) fn read(&self, text: &str) -> Option<Value> {
        let integer =
            |allowed| whole(text, |input| Integer::read(input, &allowed)).map(Value::Integer);
        match &self.kind {
            Kind::Length(_) => {
                let length = text.parse::<LengthPercentage>().ok()?;
                (!length.has_percentage()).then_some(Value::Length(length))
            },
            Kind::Ratio(_) => whole(text, ratio),
            Kind::Integer(_) => integer(i32::MIN..=i32::MAX),
            Kind::Switch(_) => integer(0..=1),
            Kind::Number(NumericKind::Resolution, _) if text.eq_ignore_ascii_case("infinite") => {
                Some(Value::Infinite)
            },
            Kind::Number(kind, _) => {
                whole(text, |input| Numeric::read(input, *kind, &POSITIVE)).map(Value::Number)
            },
            Kind::Words(words) => {
                let word = whole(text, |input| Some(input.expect_ident().ok()?.to_string()))?;
                words
                    .iter()
                    .find(|known| known.text.eq_ignore_ascii_case(&word))
                    .map(|known| Value::Word(known.text))
            },
        }
    }

    pub(super) fn exists(&self, subject: &S) -> bool {
        match &self.kind {
            Kind::Length(actual) | Kind::Number(_, actual) => actual(subject) != 0.0,
            Kind::Ratio(actual) => actual(subject).0 != 0.0,
            Kind::Integer(actual) => actual(subject) != 0,
            Kind::Switch(actual) => actual(subject),
            Kind::Words(words) => words
                .iter()
                .any(|word| word.counts && (word.holds)(subject)),
        }
    }

    pub(super) fn order(
        &self,
        subject: &S,
        value: &Value,
        environment: RelativeLengthEnvironment<'_>,
    ) -> Option<Ordering> {
        match (&self.kind, value) {
            (Kind::Length(actual), Value::Length(length)) => {
                close_order(actual(subject), used_px(*length, environment))
            },
            (Kind::Ratio(actual), Value::Ratio(width, height)) => {
                ratio_order(actual(subject), (width.value(), height.value()))
            },
            (Kind::Integer(actual), Value::Integer(value)) => {
                Some(actual(subject).cmp(&value.value()))
            },
            (Kind::Number(_, actual), Value::Number(value)) => {
                close_order(actual(subject), value.value())
            },
            (Kind::Number(..), Value::Infinite) => Some(Ordering::Less),
            (Kind::Switch(actual), Value::Integer(value)) => {
                (i32::from(actual(subject)) == value.value()).then_some(Ordering::Equal)
            },
            (Kind::Words(words), Value::Word(text)) => words
                .iter()
                .any(|word| word.text == *text && (word.holds)(subject))
                .then_some(Ordering::Equal),
            _ => None,
        }
    }
}

fn used_px(length: LengthPercentage, environment: RelativeLengthEnvironment<'_>) -> f32 {
    length.resolve_relative(environment).to_px(
        FontLengths::INITIAL_SIZE,
        FontLengths::INITIAL_SIZE,
        0.0,
    )
}

fn close_order(actual: f32, asked: f32) -> Option<Ordering> {
    if (actual - asked).abs() < 0.001 {
        Some(Ordering::Equal)
    } else {
        actual.partial_cmp(&asked)
    }
}

fn ratio_order(actual: (f32, f32), asked: (f32, f32)) -> Option<Ordering> {
    let [width, height, across, down] =
        [actual.0, actual.1, asked.0, asked.1].map(|side| f64::from(side.max(0.0)));
    let across = if across == 0.0 && down == 0.0 {
        1.0
    } else {
        across
    };
    let (left, right) = (width * down, across * height);
    if (left - right).abs() <= 1e-6 * left.abs().max(right.abs()) {
        Some(Ordering::Equal)
    } else {
        left.partial_cmp(&right)
    }
}

impl fmt::Display for Value {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Length(length) => length.fmt(formatter),
            Self::Ratio(width, height) => write!(formatter, "{width} / {height}"),
            Self::Integer(value) => value.fmt(formatter),
            Self::Number(value) => value.fmt(formatter),
            Self::Infinite => formatter.write_str("infinite"),
            Self::Word(text) => formatter.write_str(text),
        }
    }
}
