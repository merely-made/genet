use std::ops::RangeInclusive;

use cssparser::Parser;

use super::*;
use crate::values::read::{Arguments, attempt, named, value, whole};
use crate::values::{
    Interpolate, Matrix2D, Matrix3D, Numeric, NumericKind, RelativeLengthEnvironment,
    ResolveViewport,
};

mod function;
mod keywords;
mod list;
mod origin;
mod perspective;
mod rotate;
mod scale;
mod translate;

pub use function::TransformFunction;
pub use keywords::{BackfaceVisibility, TransformBox, TransformStyle};
pub use list::Transform;
pub use origin::TransformOrigin;
pub use perspective::Perspective;
pub use rotate::Rotate;
pub use scale::Scale;
pub use translate::Translate;

const ANY: RangeInclusive<f32> = f32::NEG_INFINITY..=f32::INFINITY;

fn between(from: f32, to: f32, progress: f32) -> f32 {
    from + (to - from) * progress
}

fn read_angle(parser: &mut Parser<'_>) -> Option<Numeric> {
    Numeric::read(parser, NumericKind::Angle, &ANY)
}

fn read_angle_or_zero(parser: &mut Parser<'_>) -> Option<Numeric> {
    attempt(parser, read_angle)
        .or_else(|| (parser.expect_number().ok()? == 0.0).then_some(Numeric::degrees(0.0)))
}

fn read_factor(parser: &mut Parser<'_>) -> Option<Numeric> {
    Numeric::read_factor(parser)
}

fn computed_factor(factor: Numeric) -> Numeric {
    Numeric::number(factor.computed(&ANY).value())
}

fn number(parser: &mut Parser<'_>) -> Option<f32> {
    Some(
        Numeric::read(parser, NumericKind::Number, &ANY)?
            .computed(&(f32::MIN..=f32::MAX))
            .value(),
    )
}

fn read_length(parser: &mut Parser<'_>) -> Option<LengthPercentage> {
    attempt(parser, |parser| {
        value::<LengthPercentage>(parser).filter(|length| !length.has_percentage())
    })
}

fn read_positive_length(parser: &mut Parser<'_>) -> Option<LengthPercentage> {
    read_length(parser).filter(|length| match length {
        LengthPercentage::Length(length) => length.value >= 0.0,
        _ => true,
    })
}
