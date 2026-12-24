use std::{fmt, ops::RangeInclusive};

use cssparser::{Parser, Token};

use super::read::{attempt, skip_block};
use super::{calc, format_number, percentage_number};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NumericKind {
    Number,
    Percentage,
    Angle,
    Time,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Unit {
    Number,
    Percent,
    Degree,
    Gradian,
    Radian,
    Turn,
    Second,
    Millisecond,
}

impl Unit {
    const fn of(kind: NumericKind) -> &'static [Self] {
        match kind {
            NumericKind::Number | NumericKind::Percentage => &[],
            NumericKind::Angle => &[Self::Degree, Self::Gradian, Self::Radian, Self::Turn],
            NumericKind::Time => &[Self::Second, Self::Millisecond],
        }
    }

    const fn suffix(self) -> &'static str {
        match self {
            Self::Number => "",
            Self::Percent => "%",
            Self::Degree => "deg",
            Self::Gradian => "grad",
            Self::Radian => "rad",
            Self::Turn => "turn",
            Self::Second => "s",
            Self::Millisecond => "ms",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Numeric {
    number: f32,
    unit: Unit,
    math: bool,
}

impl Numeric {
    pub const fn number(number: f32) -> Self {
        Self::plain(number, Unit::Number)
    }

    pub const fn percent(number: f32) -> Self {
        Self::plain(number, Unit::Percent)
    }

    pub const fn degrees(number: f32) -> Self {
        Self::plain(number, Unit::Degree)
    }

    pub const fn seconds(number: f32) -> Self {
        Self::plain(number, Unit::Second)
    }

    const fn plain(number: f32, unit: Unit) -> Self {
        Self {
            number,
            unit,
            math: false,
        }
    }

    pub const fn is_math(self) -> bool {
        self.math
    }

    pub(crate) const fn amount(self) -> f32 {
        self.number
    }

    pub fn value(self) -> f32 {
        match self.unit {
            Unit::Number | Unit::Degree | Unit::Second => self.number,
            Unit::Percent => self.number / 100.0,
            Unit::Millisecond => self.number / 1_000.0,
            angle => calc::angle_degrees(self.number, angle.suffix()).unwrap_or(f32::NAN),
        }
    }

    pub fn radians(self) -> f32 {
        match self.unit {
            Unit::Radian => self.number,
            Unit::Turn => self.number * std::f32::consts::TAU,
            _ => self.value().to_radians(),
        }
    }

    pub fn milliseconds(self) -> f32 {
        match self.unit {
            Unit::Millisecond => self.number,
            _ => self.value() * 1_000.0,
        }
    }

    pub(crate) fn negated(self) -> Self {
        Self {
            number: -self.number,
            ..self
        }
    }

    pub(crate) fn read_factor(parser: &mut Parser<'_>) -> Option<Self> {
        const ANY: RangeInclusive<f32> = f32::NEG_INFINITY..=f32::INFINITY;
        attempt(parser, |parser| {
            Self::read(parser, NumericKind::Number, &ANY)
        })
        .or_else(|| {
            let percentage = Self::read(parser, NumericKind::Percentage, &ANY)?;
            Some(if percentage.math {
                percentage
            } else {
                Self::number(percentage.value())
            })
        })
    }

    pub(crate) fn computed(self, allowed: &RangeInclusive<f32>) -> Self {
        let clamp = |value: f32, scale: f32| {
            let value = if value.is_nan() { 0.0 } else { value };
            value.clamp(allowed.start() * scale, allowed.end() * scale)
        };
        match self.unit {
            Unit::Number => Self::number(clamp(self.number, 1.0)),
            Unit::Percent => Self::percent(clamp(self.number, 100.0)),
            Unit::Second | Unit::Millisecond => Self::seconds(clamp(self.value(), 1.0)),
            _ => Self::degrees(clamp(self.value(), 1.0)),
        }
    }

    pub(crate) fn read(
        parser: &mut Parser<'_>,
        kind: NumericKind,
        allowed: &RangeInclusive<f32>,
    ) -> Option<Self> {
        parser.skip_whitespace();
        let start = parser.position();
        let plain = match (parser.next().ok()?.clone(), kind) {
            (Token::Function(_), _) => {
                skip_block(parser)?;
                let value = calc::parse_unbounded(parser.slice_from(start), kind)?;
                let plain = match kind {
                    NumericKind::Number => Self::number(value),
                    NumericKind::Percentage => Self::percent(percentage_number(value)),
                    NumericKind::Angle => Self::degrees(value),
                    NumericKind::Time => Self::seconds(value),
                };
                return Some(Self {
                    math: true,
                    ..plain
                });
            },
            (Token::Number { value, .. }, NumericKind::Number) => Self::number(value),
            (Token::Percentage { .. }, NumericKind::Percentage) => {
                let number = parser.slice_from(start).strip_suffix('%')?;
                Self::percent(number.parse().ok()?)
            },
            (Token::Dimension { value, unit, .. }, kind) => {
                let named = |known: &&Unit| known.suffix().eq_ignore_ascii_case(&unit);
                Self::plain(value, *Unit::of(kind).iter().find(named)?)
            },
            _ => return None,
        };
        allowed.contains(&plain.value()).then_some(plain)
    }
}

impl fmt::Display for Numeric {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let unit = self.unit.suffix();
        if self.math && self.number.is_nan() {
            return match unit {
                "" => formatter.write_str("calc(NaN)"),
                unit => write!(formatter, "calc(NaN * 1{unit})"),
            };
        }
        let number = format_number(self.number);
        if self.math {
            write!(formatter, "calc({number}{unit})")
        } else {
            write!(formatter, "{number}{unit}")
        }
    }
}
