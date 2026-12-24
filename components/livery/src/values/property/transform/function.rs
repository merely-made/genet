use cssparser::match_ignore_ascii_case;

use super::mix::TransformMix;
use super::rotate::Turn;
use super::translate::translation;
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub enum TransformFunction {
    Translate(LengthPercentage, Option<LengthPercentage>),
    TranslateX(LengthPercentage),
    TranslateY(LengthPercentage),
    TranslateZ(LengthPercentage),
    Translate3D(LengthPercentage, LengthPercentage, LengthPercentage),
    Scale(Numeric, Option<Numeric>),
    ScaleX(Numeric),
    ScaleY(Numeric),
    ScaleZ(Numeric),
    Scale3D(Numeric, Numeric, Numeric),
    Rotate(Numeric),
    RotateX(Numeric),
    RotateY(Numeric),
    RotateZ(Numeric),
    Rotate3D([f32; 3], Numeric),
    Skew(Numeric, Option<Numeric>),
    SkewX(Numeric),
    SkewY(Numeric),
    Perspective(Option<LengthPercentage>),
    Matrix(Matrix2D),
    Matrix3D(Matrix3D),
    Mix(Arc<TransformMix>),
}

const ONE: Numeric = Numeric::number(1.0);
const LEVEL: Numeric = Numeric::degrees(0.0);
const STILL: LengthPercentage = LengthPercentage::ZERO;

impl TransformFunction {
    pub fn is_3d(&self) -> bool {
        if let Self::Mix(mix) = self {
            return mix.functions().any(Self::is_3d);
        }
        matches!(
            self,
            Self::TranslateZ(_)
                | Self::Translate3D(..)
                | Self::ScaleZ(_)
                | Self::Scale3D(..)
                | Self::RotateX(_)
                | Self::RotateY(_)
                | Self::RotateZ(_)
                | Self::Rotate3D(..)
                | Self::Perspective(_)
                | Self::Matrix3D(_)
        )
    }

    pub(super) fn read(parser: &mut Parser<'_>) -> Option<Self> {
        let name = parser.expect_function().ok()?.clone();
        parser
            .parse_nested_block(|block| {
                Self::with_arguments(&name, block)
                    .ok_or_else(cssparser::ParseError::<()>::unexpected_token)
            })
            .ok()
    }

    fn with_arguments(name: &str, block: &mut Parser<'_>) -> Option<Self> {
        let mut arguments = Arguments::new(block);
        let depth = |parser: &mut Parser<'_>| {
            if named(parser, &[("none", ())]).is_some() {
                return Some(None);
            }
            read_positive_length(parser).map(Some)
        };
        Some(match_ignore_ascii_case! { name,
            "translate" => Self::Translate(arguments.next(value)?, arguments.optional(value)?),
            "translatex" => Self::TranslateX(arguments.next(value)?),
            "translatey" => Self::TranslateY(arguments.next(value)?),
            "translatez" => Self::TranslateZ(arguments.next(read_length)?),
            "translate3d" => Self::Translate3D(
                arguments.next(value)?,
                arguments.next(value)?,
                arguments.next(read_length)?,
            ),
            "scale" => Self::Scale(arguments.next(read_factor)?, arguments.optional(read_factor)?),
            "scalex" => Self::ScaleX(arguments.next(read_factor)?),
            "scaley" => Self::ScaleY(arguments.next(read_factor)?),
            "scalez" => Self::ScaleZ(arguments.next(read_factor)?),
            "scale3d" => Self::Scale3D(
                arguments.next(read_factor)?,
                arguments.next(read_factor)?,
                arguments.next(read_factor)?,
            ),
            "rotate" => Self::Rotate(arguments.next(read_angle_or_zero)?),
            "rotatex" => Self::RotateX(arguments.next(read_angle_or_zero)?),
            "rotatey" => Self::RotateY(arguments.next(read_angle_or_zero)?),
            "rotatez" => Self::RotateZ(arguments.next(read_angle_or_zero)?),
            "rotate3d" => Self::Rotate3D(
                [
                    arguments.next(number)?,
                    arguments.next(number)?,
                    arguments.next(number)?,
                ],
                arguments.next(read_angle_or_zero)?,
            ),
            "skew" => Self::Skew(
                arguments.next(read_angle_or_zero)?,
                arguments.optional(read_angle_or_zero)?,
            ),
            "skewx" => Self::SkewX(arguments.next(read_angle_or_zero)?),
            "skewy" => Self::SkewY(arguments.next(read_angle_or_zero)?),
            "perspective" => Self::Perspective(arguments.next(depth)?),
            "matrix" => {
                let mut cells = [0.0; 6];
                for cell in &mut cells {
                    *cell = arguments.next(number)?;
                }
                let [a, b, c, d, e, f] = cells;
                Self::Matrix(Matrix2D::new(a, b, c, d, e, f))
            },
            "matrix3d" => {
                let mut cells = [0.0; 16];
                for cell in &mut cells {
                    *cell = arguments.next(number)?;
                }
                Self::Matrix3D(Matrix3D(cells))
            },
            _ => return None,
        })
    }

    pub(crate) fn map_lengths(
        self,
        mut map: impl FnMut(LengthPercentage) -> LengthPercentage,
    ) -> Self {
        match self {
            Self::Translate(x, y) => Self::Translate(map(x), y.map(map)),
            Self::TranslateX(x) => Self::TranslateX(map(x)),
            Self::TranslateY(y) => Self::TranslateY(map(y)),
            Self::TranslateZ(z) => Self::TranslateZ(map(z)),
            Self::Translate3D(x, y, z) => Self::Translate3D(map(x), map(y), map(z)),
            Self::Perspective(depth) => Self::Perspective(depth.map(map)),
            other => other,
        }
    }

    pub(super) fn computed(self, environment: RelativeLengthEnvironment) -> Self {
        let angle = |angle: Numeric| angle.computed(&ANY);
        match self {
            Self::Scale(x, y) => Self::Scale(computed_factor(x), y.map(computed_factor)),
            Self::ScaleX(x) => Self::ScaleX(computed_factor(x)),
            Self::ScaleY(y) => Self::ScaleY(computed_factor(y)),
            Self::ScaleZ(z) => Self::ScaleZ(computed_factor(z)),
            Self::Scale3D(x, y, z) => {
                Self::Scale3D(computed_factor(x), computed_factor(y), computed_factor(z))
            },
            Self::Rotate(turn) => Self::Rotate(angle(turn)),
            Self::RotateX(turn) => Self::RotateX(angle(turn)),
            Self::RotateY(turn) => Self::RotateY(angle(turn)),
            Self::RotateZ(turn) => Self::RotateZ(angle(turn)),
            Self::Rotate3D(axis, turn) => Self::Rotate3D(axis, angle(turn)),
            Self::Skew(x, y) => Self::Skew(angle(x), y.map(angle)),
            Self::SkewX(x) => Self::SkewX(angle(x)),
            Self::SkewY(y) => Self::SkewY(angle(y)),
            other => other.map_lengths(|length| length.resolve_relative(environment)),
        }
    }

    pub(crate) fn has_percentage(&self) -> bool {
        match *self {
            Self::Mix(ref mix) => mix.functions().any(Self::has_percentage),
            Self::Translate(x, y) => {
                x.has_percentage() || y.is_some_and(LengthPercentage::has_percentage)
            },
            Self::TranslateX(x) => x.has_percentage(),
            Self::TranslateY(y) => y.has_percentage(),
            Self::Translate3D(x, y, _) => x.has_percentage() || y.has_percentage(),
            _ => false,
        }
    }

    pub(crate) fn to_matrix_3d(&self, em: f32, reference_box: (f32, f32)) -> Option<Matrix3D> {
        let matrix = if let Some(([x, y, z], _)) = self.translation() {
            translation(x, y, z, em, reference_box)
        } else if let Some(([x, y, z], _)) = self.scaling() {
            Matrix3D::scaling(x, y, z)
        } else if let Some(turn) = self.turn() {
            let [x, y, z] = turn.axis;
            Matrix3D::rotation(x, y, z, turn.degrees.to_radians()).unwrap_or(Matrix3D::IDENTITY)
        } else {
            match *self {
                Self::Skew(x, y) => skewing(x, y.unwrap_or(LEVEL)),
                Self::SkewX(x) => skewing(x, LEVEL),
                Self::SkewY(y) => skewing(LEVEL, y),
                Self::Perspective(depth) => depth.map_or(Matrix3D::IDENTITY, |depth| {
                    Matrix3D::perspective(depth.to_px(em, 16.0, 0.0).max(1.0))
                        .unwrap_or(Matrix3D::IDENTITY)
                }),
                Self::Matrix(matrix) => matrix.into(),
                Self::Matrix3D(matrix) => matrix,
                Self::Mix(ref mix) => mix.matrix(em, reference_box)?,
                _ => return None,
            }
        };
        matrix.is_finite().then_some(matrix)
    }

    fn translation(&self) -> Option<([LengthPercentage; 3], bool)> {
        Some(match *self {
            Self::Translate(x, y) => ([x, y.unwrap_or(STILL), STILL], false),
            Self::TranslateX(x) => ([x, STILL, STILL], false),
            Self::TranslateY(y) => ([STILL, y, STILL], false),
            Self::TranslateZ(z) => ([STILL, STILL, z], true),
            Self::Translate3D(x, y, z) => ([x, y, z], true),
            _ => return None,
        })
    }

    fn scaling(&self) -> Option<([f32; 3], bool)> {
        let (factors, solid) = match *self {
            Self::Scale(x, y) => ([x, y.unwrap_or(x), ONE], false),
            Self::ScaleX(x) => ([x, ONE, ONE], false),
            Self::ScaleY(y) => ([ONE, y, ONE], false),
            Self::ScaleZ(z) => ([ONE, ONE, z], true),
            Self::Scale3D(x, y, z) => ([x, y, z], true),
            _ => return None,
        };
        Some((factors.map(Numeric::value), solid))
    }

    fn matrix(&self) -> Option<Matrix3D> {
        match *self {
            Self::Matrix(matrix) => Some(matrix.into()),
            Self::Matrix3D(matrix) => Some(matrix),
            _ => None,
        }
    }

    fn turn(&self) -> Option<Turn> {
        let (axis, angle) = match *self {
            Self::Rotate(angle) | Self::RotateZ(angle) => ([0.0, 0.0, 1.0], angle),
            Self::RotateX(angle) => ([1.0, 0.0, 0.0], angle),
            Self::RotateY(angle) => ([0.0, 1.0, 0.0], angle),
            Self::Rotate3D(axis, angle) => (axis, angle),
            _ => return None,
        };
        Some(Turn {
            axis,
            degrees: angle.value(),
        })
    }

    pub(super) fn identity(&self) -> Self {
        match *self {
            Self::Translate(_, y) => Self::Translate(STILL, y.map(|_| STILL)),
            Self::TranslateX(_) => Self::TranslateX(STILL),
            Self::TranslateY(_) => Self::TranslateY(STILL),
            Self::TranslateZ(_) => Self::TranslateZ(STILL),
            Self::Translate3D(..) => Self::Translate3D(STILL, STILL, STILL),
            Self::Scale(_, y) => Self::Scale(ONE, y.map(|_| ONE)),
            Self::ScaleX(_) => Self::ScaleX(ONE),
            Self::ScaleY(_) => Self::ScaleY(ONE),
            Self::ScaleZ(_) => Self::ScaleZ(ONE),
            Self::Scale3D(..) => Self::Scale3D(ONE, ONE, ONE),
            Self::Rotate(_) => Self::Rotate(LEVEL),
            Self::RotateX(_) => Self::RotateX(LEVEL),
            Self::RotateY(_) => Self::RotateY(LEVEL),
            Self::RotateZ(_) => Self::RotateZ(LEVEL),
            Self::Rotate3D(axis, _) => Self::Rotate3D(axis, LEVEL),
            Self::Skew(_, y) => Self::Skew(LEVEL, y.map(|_| LEVEL)),
            Self::SkewX(_) => Self::SkewX(LEVEL),
            Self::SkewY(_) => Self::SkewY(LEVEL),
            Self::Perspective(_) => Self::Perspective(None),
            Self::Matrix(_) | Self::Mix(_) => Self::Matrix(Matrix2D::IDENTITY),
            Self::Matrix3D(_) => Self::Matrix3D(Matrix3D::IDENTITY),
        }
    }

    pub(super) fn towards(self, to: Self, progress: f64) -> Option<Self> {
        let length = |from: LengthPercentage, to| from.between(&to, progress);
        let factor = |from: Numeric, to: Numeric| {
            Numeric::number(weighted(from.value(), to.value(), progress))
        };
        let angle = |from: Numeric, to: Numeric| {
            Numeric::degrees(weighted(from.value(), to.value(), progress))
        };
        Some(match (self, to) {
            (Self::Translate(from, None), Self::Translate(to, None)) => {
                Self::Translate(length(from, to)?, None)
            },
            (Self::Scale(from, None), Self::Scale(to, None)) => Self::Scale(factor(from, to), None),
            (Self::Skew(from, None), Self::Skew(to, None)) => Self::Skew(angle(from, to), None),
            (Self::TranslateX(from), Self::TranslateX(to)) => Self::TranslateX(length(from, to)?),
            (Self::TranslateY(from), Self::TranslateY(to)) => Self::TranslateY(length(from, to)?),
            (Self::TranslateZ(from), Self::TranslateZ(to)) => Self::TranslateZ(length(from, to)?),
            (Self::ScaleX(from), Self::ScaleX(to)) => Self::ScaleX(factor(from, to)),
            (Self::ScaleY(from), Self::ScaleY(to)) => Self::ScaleY(factor(from, to)),
            (Self::ScaleZ(from), Self::ScaleZ(to)) => Self::ScaleZ(factor(from, to)),
            (Self::Rotate(from), Self::Rotate(to)) => Self::Rotate(angle(from, to)),
            (Self::RotateX(from), Self::RotateX(to)) => Self::RotateX(angle(from, to)),
            (Self::RotateY(from), Self::RotateY(to)) => Self::RotateY(angle(from, to)),
            (Self::RotateZ(from), Self::RotateZ(to)) => Self::RotateZ(angle(from, to)),
            (Self::SkewX(from), Self::SkewX(to)) => Self::SkewX(angle(from, to)),
            (Self::SkewY(from), Self::SkewY(to)) => Self::SkewY(angle(from, to)),
            (Self::Skew(fx, fy), Self::Skew(tx, ty)) => Self::Skew(
                angle(fx, tx),
                Some(angle(fy.unwrap_or(LEVEL), ty.unwrap_or(LEVEL))),
            ),
            (Self::Perspective(from), Self::Perspective(to)) => {
                Self::Perspective(depth_between(from, to, progress)?)
            },
            (from, to) => from.towards_relative(to, progress)?,
        })
    }

    fn towards_relative(self, to: Self, progress: f64) -> Option<Self> {
        if let Some((from, to)) = self.matrix().zip(to.matrix()) {
            return from.interpolate(&to, progress).map(Self::from);
        }
        if let Some(((from, solid), (to, solid_too))) = self.translation().zip(to.translation()) {
            let axis = |axis: usize| from[axis].between(&to[axis], progress);
            let [x, y, z] = [axis(0)?, axis(1)?, axis(2)?];
            return Some(if solid || solid_too {
                Self::Translate3D(x, y, z)
            } else {
                Self::Translate(x, Some(y))
            });
        }
        if let Some(((from, solid), (to, solid_too))) = self.scaling().zip(to.scaling()) {
            let [x, y, z] = std::array::from_fn(|axis| {
                Numeric::number(weighted(from[axis], to[axis], progress))
            });
            return Some(if solid || solid_too {
                Self::Scale3D(x, y, z)
            } else {
                Self::Scale(x, Some(y))
            });
        }
        let (from, to) = self.turn().zip(to.turn())?;
        let turn = from.towards(to, progress);
        Some(Self::Rotate3D(turn.axis, Numeric::degrees(turn.degrees)))
    }
}

impl From<Matrix3D> for TransformFunction {
    fn from(matrix: Matrix3D) -> Self {
        matrix
            .to_matrix_2d()
            .map_or(Self::Matrix3D(matrix), Self::Matrix)
    }
}

fn skewing(x: Numeric, y: Numeric) -> Matrix3D {
    Matrix2D::new(1.0, y.radians().tan(), x.radians().tan(), 1.0, 0.0, 0.0).into()
}

fn depth_between(
    from: Option<LengthPercentage>,
    to: Option<LengthPercentage>,
    progress: f64,
) -> Option<Option<LengthPercentage>> {
    let pull = |depth: Option<LengthPercentage>| match depth {
        None => Some(0.0),
        Some(depth) => depth
            .absolute_px()
            .map(|depth| 1.0 / f64::from(depth.max(1.0))),
    };
    let (from, to) = (pull(from)?, pull(to)?);
    let pull = from + (to - from) * progress;
    Some((pull > 0.0).then(|| LengthPercentage::Length(Length::px((1.0 / pull) as f32))))
}

impl fmt::Display for TransformFunction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn pair<T: fmt::Display>(
            formatter: &mut fmt::Formatter<'_>,
            name: &str,
            first: T,
            second: Option<T>,
        ) -> fmt::Result {
            match second {
                Some(second) => write!(formatter, "{name}({first}, {second})"),
                None => write!(formatter, "{name}({first})"),
            }
        }
        match self {
            Self::Translate(x, y) => pair(formatter, "translate", x, y.as_ref()),
            Self::TranslateX(x) => write!(formatter, "translateX({x})"),
            Self::TranslateY(y) => write!(formatter, "translateY({y})"),
            Self::TranslateZ(z) => write!(formatter, "translateZ({z})"),
            Self::Translate3D(x, y, z) => write!(formatter, "translate3d({x}, {y}, {z})"),
            Self::Scale(x, y) => pair(formatter, "scale", x, y.as_ref()),
            Self::ScaleX(x) => write!(formatter, "scaleX({x})"),
            Self::ScaleY(y) => write!(formatter, "scaleY({y})"),
            Self::ScaleZ(z) => write!(formatter, "scaleZ({z})"),
            Self::Scale3D(x, y, z) => write!(formatter, "scale3d({x}, {y}, {z})"),
            Self::Rotate(angle) => write!(formatter, "rotate({angle})"),
            Self::RotateX(angle) => write!(formatter, "rotateX({angle})"),
            Self::RotateY(angle) => write!(formatter, "rotateY({angle})"),
            Self::RotateZ(angle) => write!(formatter, "rotateZ({angle})"),
            Self::Rotate3D([x, y, z], angle) => write!(
                formatter,
                "rotate3d({}, {}, {}, {angle})",
                format_number(*x),
                format_number(*y),
                format_number(*z)
            ),
            Self::Skew(x, y) => pair(formatter, "skew", x, y.as_ref()),
            Self::SkewX(x) => write!(formatter, "skewX({x})"),
            Self::SkewY(y) => write!(formatter, "skewY({y})"),
            Self::Perspective(None) => formatter.write_str("perspective(none)"),
            Self::Perspective(Some(depth)) => write!(formatter, "perspective({depth})"),
            Self::Matrix(matrix) => matrix.fmt(formatter),
            Self::Matrix3D(matrix) => matrix.write_3d(formatter),
            Self::Mix(mix) => mix.fmt(formatter),
        }
    }
}
