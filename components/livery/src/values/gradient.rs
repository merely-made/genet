use std::sync::Arc;
use std::{fmt, str::FromStr};

use super::{
    Color, ColorSpace, ComputedColor, EdgeOffset, EdgePosition, HueInterpolation, LengthPercentage,
    Numeric, ParseError, RelativeLengthEnvironment, ResolveViewport, SpecifiedColor,
};

mod drawn;
mod read;
mod write;

pub use drawn::{DrawnGradient, GradientRay, RampStop};

pub trait GradientColor: Clone + PartialEq + fmt::Display + FromStr<Err = ParseError> {
    fn is_legacy(&self) -> bool;
}

impl GradientColor for ComputedColor {
    fn is_legacy(&self) -> bool {
        match self {
            Self::Absolute(color) => color.is_legacy(),
            Self::CurrentColor | Self::System(_) => true,
            Self::Expression(_) => false,
        }
    }
}

impl GradientColor for SpecifiedColor {
    fn is_legacy(&self) -> bool {
        match self {
            Self::Keyword(_) => true,
            Self::Absolute(color) => color.is_legacy() || color.is_unresolved(),
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gradient<C = ComputedColor> {
    pub shape: GradientShape,
    pub repeating: bool,
    pub interpolation: Option<ColorInterpolation>,
    pub stops: Arc<[GradientStop<C>]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradientShape {
    Line(LineDirection),
    Ring {
        ending: RingEnding,
        center: EdgePosition,
    },
    Turn {
        from: Numeric,
        center: EdgePosition,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineDirection {
    Angle(Numeric),
    Toward { x: i8, y: i8 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RingEnding {
    Reach { circle: bool, reach: RingReach },
    Circle(LengthPercentage),
    Ellipse(LengthPercentage, LengthPercentage),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RingReach {
    ClosestSide,
    FarthestSide,
    ClosestCorner,
    FarthestCorner,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ColorInterpolation {
    pub space: ColorSpace,
    pub hue: HueInterpolation,
}

impl ColorInterpolation {
    fn assumed<C: GradientColor>(stops: &[GradientStop<C>]) -> Self {
        let legacy = stops.iter().all(|stop| match stop {
            GradientStop::Color { color, .. } => color.is_legacy(),
            GradientStop::Hint(_) => true,
        });
        Self {
            space: if legacy {
                ColorSpace::Srgb
            } else {
                ColorSpace::Oklab
            },
            hue: HueInterpolation::Shorter,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum GradientStop<C = ComputedColor> {
    Color {
        color: C,
        at: [Option<StopPosition>; 2],
    },
    Hint(StopPosition),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StopPosition {
    Length(LengthPercentage),
    Angle(Numeric),
    DegreesAsPixels(LengthPercentage),
}

impl StopPosition {
    fn along(self, em: f32, extent: f32) -> f32 {
        match self {
            Self::Length(length) | Self::DegreesAsPixels(length) => length.to_px(em, 16.0, extent),
            Self::Angle(share) if share.is_percentage() => share.value() * extent,
            Self::Angle(angle) => angle.value(),
        }
    }

    fn computed(self, environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::Length(length) => Self::Length(length.resolve_relative(environment)),
            Self::Angle(angle) => Self::Angle(angle.computed(&read::ANY)),
            mixed => mixed,
        }
    }
}

impl<C> Gradient<C> {
    pub fn colors(&self) -> impl Iterator<Item = &C> {
        self.stops.iter().filter_map(|stop| match stop {
            GradientStop::Color { color, .. } => Some(color),
            GradientStop::Hint(_) => None,
        })
    }
}

impl<C: Clone> Gradient<C> {
    pub fn colors_mut(&mut self) -> impl Iterator<Item = &mut C> {
        Arc::make_mut(&mut self.stops)
            .iter_mut()
            .filter_map(|stop| match stop {
                GradientStop::Color { color, .. } => Some(color),
                GradientStop::Hint(_) => None,
            })
    }
}

impl<C: Clone> ResolveViewport for Gradient<C> {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        let radius = |radius: LengthPercentage| radius.resolve_relative(environment).not_negative();
        let place = |center: EdgePosition| center.resolve_relative_lengths(environment);
        let shape = match self.shape {
            GradientShape::Line(LineDirection::Angle(angle)) => {
                GradientShape::Line(LineDirection::Angle(angle.computed(&read::ANY)))
            },
            GradientShape::Line(toward) => GradientShape::Line(toward),
            GradientShape::Ring { ending, center } => GradientShape::Ring {
                ending: match ending {
                    RingEnding::Circle(length) => RingEnding::Circle(radius(length)),
                    RingEnding::Ellipse(x, y) => RingEnding::Ellipse(radius(x), radius(y)),
                    reach => reach,
                },
                center: place(center),
            },
            GradientShape::Turn { from, center } => GradientShape::Turn {
                from: from.computed(&read::ANY),
                center: place(center),
            },
        };
        let stops = self.stops.iter().map(|stop| match stop {
            GradientStop::Color { color, at } => GradientStop::Color {
                color: color.clone(),
                at: at.map(|position| position.map(|at| at.computed(environment))),
            },
            GradientStop::Hint(at) => GradientStop::Hint(at.computed(environment)),
        });
        Self {
            shape,
            repeating: self.repeating,
            interpolation: self.interpolation,
            stops: stops.collect(),
        }
    }
}

impl EdgePosition {
    fn is_center(self) -> bool {
        let middle = |offset: EdgeOffset| {
            offset.length_percentage() == EdgeOffset::MIDDLE.length_percentage()
        };
        middle(self.x) && middle(self.y)
    }
}

fn to_absolute(color: &ComputedColor) -> Option<Color> {
    match color {
        ComputedColor::Absolute(color) => Some(*color),
        _ => None,
    }
}
