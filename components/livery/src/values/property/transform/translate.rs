use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Translate {
    None,
    Values(LengthPercentage, LengthPercentage, LengthPercentage),
}

impl Translate {
    const STILL: Self = Self::Values(
        LengthPercentage::ZERO,
        LengthPercentage::ZERO,
        LengthPercentage::ZERO,
    );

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
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        let (from, to) = match (*self, *other) {
            (Self::None, Self::None) => return Self::None,
            (Self::None, to) => (Self::STILL, to),
            (from, Self::None) => (from, Self::STILL),
            ends => ends,
        };
        let (Self::Values(fx, fy, fz), Self::Values(tx, ty, tz)) = (from, to) else {
            return from;
        };
        Self::Values(
            fx.between(tx, progress),
            fy.between(ty, progress),
            fz.between(tz, progress),
        )
    }
}
