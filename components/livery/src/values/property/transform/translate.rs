use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Translate {
    None,
    Values(LengthPercentage, LengthPercentage, LengthPercentage),
}

impl Translate {
    fn still(self) -> Self {
        let still = |axis: LengthPercentage| {
            if axis.has_percentage() {
                LengthPercentage::Percentage(0.0)
            } else {
                LengthPercentage::ZERO
            }
        };
        match self {
            Self::None => Self::None,
            Self::Values(x, y, z) => Self::Values(still(x), still(y), still(z)),
        }
    }

    pub fn to_matrix_3d(self, em: f32, reference_box: (f32, f32)) -> Option<Matrix3D> {
        let Self::Values(x, y, z) = self else {
            return None;
        };
        Some(translation(x, y, z, em, reference_box))
    }

    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        if named(parser, &[("none", ())]).is_some() {
            return Some(Self::None);
        }
        let x = value(parser)?;
        let y = value(parser);
        let z = y.and_then(|_| read_length(parser));
        Some(Self::Values(
            x,
            y.unwrap_or(LengthPercentage::ZERO),
            z.unwrap_or(LengthPercentage::ZERO),
        ))
    }
}

pub(crate) fn translation(
    x: LengthPercentage,
    y: LengthPercentage,
    z: LengthPercentage,
    em: f32,
    reference_box: (f32, f32),
) -> Matrix3D {
    Matrix3D::translation(
        x.to_px(em, 16.0, reference_box.0),
        y.to_px(em, 16.0, reference_box.1),
        z.to_px(em, 16.0, 0.0),
    )
}

impl FromStr for Translate {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read)
            .ok_or_else(|| ParseError::expected("none or one to three translations"))
    }
}

impl fmt::Display for Translate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self::Values(x, y, z) = self else {
            return formatter.write_str("none");
        };
        x.fmt(formatter)?;
        if !z.is_zero_length() {
            return write!(formatter, " {y} {z}");
        }
        if !y.is_zero_length() {
            return write!(formatter, " {y}");
        }
        Ok(())
    }
}

impl ResolveViewport for Translate {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::None => Self::None,
            Self::Values(x, y, z) => Self::Values(
                x.resolve_relative(environment),
                y.resolve_relative(environment),
                z.resolve_relative(environment),
            ),
        }
    }
}

impl Interpolate for Translate {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        let (from, to) = match (*self, *to) {
            (Self::None, to) => (to.still(), to),
            (from, Self::None) => (from, from.still()),
            ends => ends,
        };
        let (Self::Values(x, y, z), Self::Values(next_x, next_y, next_z)) = (from, to) else {
            return None;
        };
        Some(Self::Values(
            x.between(&next_x, progress)?,
            y.between(&next_y, progress)?,
            z.between(&next_z, progress)?,
        ))
    }
}
