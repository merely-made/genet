use super::*;

const ANGLES: RangeInclusive<f32> = -90.0..=90.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FontStyle {
    Normal,
    Italic,
    Oblique(Option<Numeric>),
}

impl FontStyle {
    pub const DEFAULT_ANGLE: f32 = 14.0;

    pub(crate) fn read(parser: &mut Parser<'_>) -> Option<Self> {
        let style = named(
            parser,
            &[
                ("normal", Self::Normal),
                ("italic", Self::Italic),
                ("oblique", Self::Oblique(None)),
            ],
        )?;
        if style != Self::Oblique(None) {
            return Some(style);
        }
        let angle = attempt(parser, |parser| {
            Numeric::read(parser, NumericKind::Angle, &ANGLES)
        });
        Some(match angle {
            Some(angle) if angle.value() == 0.0 && !angle.is_math() => Self::Normal,
            angle => Self::Oblique(angle),
        })
    }

    pub fn oblique_angle(self) -> Option<f32> {
        match self {
            Self::Normal => Some(0.0),
            Self::Italic => None,
            Self::Oblique(None) => Some(Self::DEFAULT_ANGLE),
            Self::Oblique(Some(angle)) => Some(angle.computed(&ANGLES).value()),
        }
    }

    pub fn computed(self) -> Self {
        match self {
            Self::Oblique(Some(angle)) => Self::at(angle.computed(&ANGLES).value()),
            style => style,
        }
    }

    fn at(angle: f32) -> Self {
        if angle == 0.0 {
            Self::Normal
        } else {
            Self::Oblique(Some(Numeric::degrees(angle)))
        }
    }
}

impl FromStr for FontStyle {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read)
            .ok_or_else(|| ParseError::expected("normal, italic or oblique with an optional angle"))
    }
}

impl fmt::Display for FontStyle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Normal => formatter.write_str("normal"),
            Self::Italic => formatter.write_str("italic"),
            Self::Oblique(None) => formatter.write_str("oblique"),
            Self::Oblique(Some(angle)) => write!(formatter, "oblique {angle}"),
        }
    }
}

impl Interpolate for FontStyle {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        match (self.oblique_angle(), other.oblique_angle()) {
            (Some(from), Some(to)) => {
                Self::at(between(from, to, progress).clamp(*ANGLES.start(), *ANGLES.end()))
            },
            _ if progress < 0.5 => *self,
            _ => *other,
        }
    }
}
