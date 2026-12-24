use super::*;

const X: [f32; 3] = [1.0, 0.0, 0.0];
const Y: [f32; 3] = [0.0, 1.0, 0.0];
pub(super) const Z: [f32; 3] = [0.0, 0.0, 1.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rotate {
    None,
    Angle(Numeric),
    Deferred(MathLengthPercentage),
    Axis([f32; 3], Numeric),
}

impl Rotate {
    pub fn radians(self) -> Option<f32> {
        match self {
            Self::Angle(angle) => Some(angle.radians()),
            Self::None | Self::Deferred(_) | Self::Axis(..) => None,
        }
    }

    pub fn to_matrix_3d(self) -> Option<Matrix3D> {
        let turn = self.turn()?;
        let [x, y, z] = turn.axis;
        Matrix3D::rotation(x, y, z, turn.degrees.to_radians())
    }

    fn turn(self) -> Option<Turn> {
        let (axis, angle) = match self {
            Self::None | Self::Deferred(_) => return None,
            Self::Angle(angle) => (Z, angle),
            Self::Axis(axis, angle) => (axis, angle),
        };
        Some(Turn {
            axis,
            degrees: angle.value(),
        })
    }

    fn around(axis: [f32; 3], angle: Numeric) -> Self {
        let directed = |along: f32| {
            if along < 0.0 { angle.negated() } else { angle }
        };
        match axis {
            [0.0, 0.0, z] if z != 0.0 => Self::Angle(directed(z)),
            [x, 0.0, 0.0] if x != 0.0 => Self::Axis(X, directed(x)),
            [0.0, y, 0.0] if y != 0.0 => Self::Axis(Y, directed(y)),
            axis => Self::Axis(axis, angle),
        }
    }

    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        if named(parser, &[("none", ())]).is_some() {
            return Some(Self::None);
        }
        let angle = attempt(parser, read_angle);
        let axis = named(parser, &[("x", X), ("y", Y), ("z", Z)]).or_else(|| {
            attempt(parser, |parser| {
                Some([number(parser)?, number(parser)?, number(parser)?])
            })
        });
        let angle = match angle {
            Some(angle) => angle,
            None => read_angle(parser)?,
        };
        Some(axis.map_or(Self::Angle(angle), |axis| Self::around(axis, angle)))
    }
}

impl FromStr for Rotate {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if let Some(rotate) = whole(input, Self::read) {
            return Ok(rotate);
        }
        crate::values::calc::parse_angle_math(input.trim()).map(Self::Deferred)
    }
}

impl fmt::Display for Rotate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::Angle(angle) => angle.fmt(formatter),
            Self::Deferred(math) => math.fmt(formatter),
            Self::Axis(X, angle) => write!(formatter, "x {angle}"),
            Self::Axis(Y, angle) => write!(formatter, "y {angle}"),
            Self::Axis([x, y, z], angle) => write!(
                formatter,
                "{} {} {} {angle}",
                format_number(*x),
                format_number(*y),
                format_number(*z)
            ),
        }
    }
}

impl ResolveViewport for Rotate {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::None => Self::None,
            Self::Angle(angle) => Self::Angle(angle.computed(&ANY)),
            Self::Axis(axis, angle) => Self::Axis(axis, angle.computed(&ANY)),
            Self::Deferred(math) => {
                let math = math.resolve_relative(environment);
                math.resolved_px().map_or(Self::Deferred(math), |radians| {
                    Self::Angle(Numeric::degrees(radians.to_degrees()))
                })
            },
        }
    }
}

impl Interpolate for Rotate {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        let still = |turn: Option<Turn>| {
            turn.map(|turn| Turn {
                degrees: 0.0,
                ..turn
            })
        };
        let ends = match (*self, *other) {
            (Self::None, Self::None) => return Self::None,
            (Self::None, to) => still(to.turn()).zip(to.turn()),
            (from, Self::None) => from.turn().zip(still(from.turn())),
            (from, to) => from.turn().zip(to.turn()),
        };
        match ends {
            Some((from, to)) => {
                let turn = from.towards(to, progress);
                Self::around(turn.axis, Numeric::degrees(turn.degrees))
            },
            None if progress < 0.5 => *self,
            None => *other,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Turn {
    pub(super) axis: [f32; 3],
    pub(super) degrees: f32,
}

impl Turn {
    pub(super) fn towards(self, to: Self, progress: f32) -> Self {
        let axis = match (normalized(self.axis), normalized(to.axis)) {
            (Some(from), Some(target)) if from == target => Some(self.axis),
            (None, None) => Some(Z),
            (_, None) => Some(self.axis),
            (None, _) => Some(to.axis),
            _ if self.degrees == 0.0 && to.degrees == 0.0 => Some(Z),
            _ if self.degrees == 0.0 => Some(to.axis),
            _ if to.degrees == 0.0 => Some(self.axis),
            _ => None,
        };
        match axis {
            Some(axis) => Self {
                axis,
                degrees: between(self.degrees, to.degrees, progress),
            },
            None => Quaternion::from(self)
                .slerp(Quaternion::from(to), progress)
                .into(),
        }
    }
}

fn normalized(axis: [f32; 3]) -> Option<[f32; 3]> {
    let length = axis.iter().map(|part| part * part).sum::<f32>().sqrt();
    (length.is_finite() && length > 0.0).then(|| axis.map(|part| part / length))
}

#[derive(Clone, Copy, Debug)]
struct Quaternion([f32; 4]);

impl Quaternion {
    fn slerp(self, to: Self, progress: f32) -> Self {
        let mut from = self.0;
        let mut cosine = from.iter().zip(to.0).map(|(a, b)| a * b).sum::<f32>();
        if cosine < 0.0 {
            from = from.map(|part| -part);
            cosine = -cosine;
        }
        if cosine >= 1.0 {
            return self;
        }
        let half = cosine.acos();
        let ahead = (progress * half).sin() / (1.0 - cosine * cosine).sqrt();
        let behind = (progress * half).cos() - cosine * ahead;
        Self(std::array::from_fn(|part| {
            from[part] * behind + to.0[part] * ahead
        }))
    }
}

impl From<Turn> for Quaternion {
    fn from(turn: Turn) -> Self {
        let [x, y, z] = normalized(turn.axis).unwrap_or(Z);
        let (sine, cosine) = (turn.degrees.to_radians() / 2.0).sin_cos();
        Self([x * sine, y * sine, z * sine, cosine])
    }
}

impl From<Quaternion> for Turn {
    fn from(Quaternion([x, y, z, cosine]): Quaternion) -> Self {
        Self {
            axis: normalized([x, y, z]).unwrap_or(Z),
            degrees: 2.0 * cosine.clamp(-1.0, 1.0).acos().to_degrees(),
        }
    }
}
