use std::ops::RangeInclusive;

use cssparser::Parser;

use super::*;
use crate::values::numeric::{Numeric, NumericKind};

const NARROWEST_RATIO: f32 = 1.0 / (1 << 25) as f32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AspectRatio {
    Auto,
    Ratio { width: f32, height: f32 },
    AutoRatio { width: f32, height: f32 },
}

impl AspectRatio {
    pub fn preferred_ratio(self) -> Option<f32> {
        let ratio = match self {
            Self::Auto => return None,
            Self::Ratio { width, height } | Self::AutoRatio { width, height } => width / height,
        };
        (ratio.is_finite() && ratio > 0.0)
            .then(|| ratio.clamp(NARROWEST_RATIO, 1.0 / NARROWEST_RATIO))
    }

    pub const fn uses_natural_ratio(self) -> bool {
        matches!(self, Self::Auto | Self::AutoRatio { .. })
    }
}

fn read_ratio(parser: &mut Parser<'_>) -> Option<(f32, f32)> {
    const ALLOWED: RangeInclusive<f32> = 0.0..=f32::MAX;
    let number = |parser: &mut Parser<'_>| {
        let number = Numeric::read(parser, NumericKind::Number, &ALLOWED)?;
        Some(number.computed(&ALLOWED).value())
    };
    let width = number(parser)?;
    let divided = parser.try_parse(|parser| parser.expect_delim('/')).is_ok();
    let height = if divided { number(parser)? } else { 1.0 };
    Some((width, height))
}

impl FromStr for AspectRatio {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let invalid = || ParseError::expected("auto, a ratio, or both");
        let mut parser = Parser::new(input);
        let (mut auto, mut ratio) = (false, None);
        while !parser.is_exhausted() {
            let keyword = parser.try_parse(|parser| parser.expect_ident_matching("auto"));
            match keyword {
                Ok(()) if !auto => auto = true,
                Err(_) if ratio.is_none() => {
                    ratio = Some(read_ratio(&mut parser).ok_or_else(invalid)?);
                },
                _ => return Err(invalid()),
            }
        }
        match (auto, ratio) {
            (true, None) => Ok(Self::Auto),
            (true, Some((width, height))) => Ok(Self::AutoRatio { width, height }),
            (false, Some((width, height))) => Ok(Self::Ratio { width, height }),
            (false, None) => Err(invalid()),
        }
    }
}

impl fmt::Display for AspectRatio {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (prefix, width, height) = match self {
            Self::Auto => return formatter.write_str("auto"),
            Self::Ratio { width, height } => ("", width, height),
            Self::AutoRatio { width, height } => ("auto ", width, height),
        };
        let [width, height] = [width, height].map(|side| format_number(*side));
        write!(formatter, "{prefix}{width} / {height}")
    }
}
