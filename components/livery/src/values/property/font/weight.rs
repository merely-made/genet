use super::*;

const WEIGHTS: RangeInclusive<f32> = 1.0..=1000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FontWeight {
    Normal,
    Bold,
    Bolder,
    Lighter,
    Number(Numeric),
}

impl FontWeight {
    pub const fn number(weight: f32) -> Self {
        Self::Number(Numeric::number(weight))
    }

    pub(crate) fn read(parser: &mut Parser<'_>) -> Option<Self> {
        named(
            parser,
            &[
                ("normal", Self::Normal),
                ("bold", Self::Bold),
                ("bolder", Self::Bolder),
                ("lighter", Self::Lighter),
            ],
        )
        .or_else(|| Numeric::read(parser, NumericKind::Number, &WEIGHTS).map(Self::Number))
    }

    pub fn value(self, inherited: f32) -> f32 {
        match self {
            Self::Normal => 400.0,
            Self::Bold => 700.0,
            Self::Bolder => match inherited {
                ..350.0 => 400.0,
                350.0..550.0 => 700.0,
                550.0..900.0 => 900.0,
                _ => inherited,
            },
            Self::Lighter => match inherited {
                ..100.0 => inherited,
                100.0..550.0 => 100.0,
                550.0..750.0 => 400.0,
                _ => 700.0,
            },
            Self::Number(weight) => weight.computed(&WEIGHTS).value(),
        }
    }

    pub fn computed(self, inherited: f32) -> Self {
        Self::number(self.value(inherited))
    }
}

impl FromStr for FontWeight {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read)
            .ok_or_else(|| ParseError::expected("a font weight from 1 through 1000"))
    }
}

impl fmt::Display for FontWeight {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Normal => formatter.write_str("normal"),
            Self::Bold => formatter.write_str("bold"),
            Self::Bolder => formatter.write_str("bolder"),
            Self::Lighter => formatter.write_str("lighter"),
            Self::Number(weight) => weight.fmt(formatter),
        }
    }
}

impl Interpolate for FontWeight {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        let (from, to) = (self.value(400.0), other.value(400.0));
        Self::number(between(from, to, progress).clamp(*WEIGHTS.start(), *WEIGHTS.end()))
    }
}
