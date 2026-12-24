use std::ops::RangeInclusive;

use super::*;
use crate::values::read::whole;
use crate::values::{Numeric, NumericKind, ResolveViewport};

macro_rules! time {
    ($name:ident, $range:expr, $expected:literal) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct $name(Numeric);

        impl $name {
            pub const ZERO: Self = Self(Numeric::seconds(0.0));

            const RANGE: RangeInclusive<f32> = $range;

            pub fn milliseconds(self) -> f32 {
                self.0.computed(&Self::RANGE).milliseconds()
            }
        }

        impl FromStr for $name {
            type Err = ParseError;

            fn from_str(input: &str) -> Result<Self, Self::Err> {
                whole(input, |parser| {
                    Numeric::read(parser, NumericKind::Time, &Self::RANGE)
                })
                .map(Self)
                .ok_or(ParseError::expected($expected))
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(formatter)
            }
        }

        impl ResolveViewport for $name {
            const RESOLVES_RELATIVE: bool = true;

            fn resolve_relative_lengths(&self, _environment: RelativeLengthEnvironment) -> Self {
                Self(self.0.computed(&Self::RANGE))
            }
        }
    };
}

time!(Duration, 0.0..=f32::MAX, "a time that is not negative");
time!(Delay, f32::MIN..=f32::MAX, "a time");
