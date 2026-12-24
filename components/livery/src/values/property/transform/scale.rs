use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scale {
    None,
    Deferred(MathLengthPercentage),
    Values([Numeric; 3]),
}

impl Scale {
    pub const fn uniform(factor: f32) -> Self {
        Self::factors_of([factor, factor, 1.0])
    }

    pub const fn factors_of([x, y, z]: [f32; 3]) -> Self {
        Self::Values([Numeric::number(x), Numeric::number(y), Numeric::number(z)])
    }

    pub fn factors(self) -> Option<[f32; 3]> {
        match self {
            Self::None | Self::Deferred(_) => None,
            Self::Values(values) => Some(values.map(Numeric::value)),
        }
    }

    pub fn factor(self) -> Option<f32> {
        self.factors()
            .and_then(|[x, y, z]| (x == y && z == 1.0).then_some(x))
    }

    pub fn to_matrix_3d(self) -> Option<Matrix3D> {
        self.factors().map(|[x, y, z]| Matrix3D::scaling(x, y, z))
    }

    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        if named(parser, &[("none", ())]).is_some() {
            return Some(Self::None);
        }
        let x = read_factor(parser)?;
        let y = attempt(parser, read_factor);
        let z = y.and_then(|_| attempt(parser, read_factor));
        Some(Self::Values([
            x,
            y.unwrap_or(x),
            z.unwrap_or(Numeric::number(1.0)),
        ]))
    }
}

impl FromStr for Scale {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if let Some(scale) = whole(input, Self::read) {
            return Ok(scale);
        }
        crate::values::calc::parse_number_math(input.trim()).map(Self::Deferred)
    }
}

impl fmt::Display for Scale {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [x, y, z] = match self {
            Self::None => return formatter.write_str("none"),
            Self::Deferred(math) => return math.fmt(formatter),
            Self::Values(values) => values,
        };
        x.fmt(formatter)?;
        if z.value() != 1.0 {
            return write!(formatter, " {y} {z}");
        }
        if x != y {
            return write!(formatter, " {y}");
        }
        Ok(())
    }
}

impl ResolveViewport for Scale {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::None => Self::None,
            Self::Values(values) => Self::Values(values.map(computed_factor)),
            Self::Deferred(math) => {
                let math = math.resolve_relative(environment);
                math.resolved_px()
                    .map_or(Self::Deferred(math), Self::uniform)
            },
        }
    }
}

impl Interpolate for Scale {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        const STILL: Option<[f32; 3]> = Some([1.0; 3]);
        let ends = match (*self, *other) {
            (Self::None, Self::None) => return Self::None,
            (Self::None, to) => STILL.zip(to.factors()),
            (from, Self::None) => from.factors().zip(STILL),
            (from, to) => from.factors().zip(to.factors()),
        };
        match ends {
            Some((from, to)) => Self::factors_of(std::array::from_fn(|axis| {
                between(from[axis], to[axis], progress)
            })),
            None if progress < 0.5 => *self,
            None => *other,
        }
    }
}
