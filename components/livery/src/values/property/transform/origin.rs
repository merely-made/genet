use super::*;
use crate::values::edge_position::{EdgeOffset, EdgePosition, HORIZONTAL, Part, VERTICAL};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransformOrigin {
    pub x: EdgeOffset,
    pub y: EdgeOffset,
    pub z: LengthPercentage,
}

impl TransformOrigin {
    pub const CENTER: Self = Self {
        x: EdgeOffset::MIDDLE,
        y: EdgeOffset::MIDDLE,
        z: LengthPercentage::ZERO,
    };

    pub fn used(self, em: f32, width: f32, height: f32) -> (f32, f32, f32) {
        (
            self.x.to_px(em, width),
            self.y.to_px(em, height),
            self.z.to_px(em, 16.0, 0.0),
        )
    }

    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        let first = Part::read(parser)?;
        let Some(second) = Part::read(parser) else {
            return Some(Self::on_plane(EdgePosition::of_one(first)));
        };
        let plane = EdgePosition::of_two(first, second)?;
        Some(Self {
            z: read_length(parser).unwrap_or(LengthPercentage::ZERO),
            ..Self::on_plane(plane)
        })
    }

    const fn on_plane(EdgePosition { x, y }: EdgePosition) -> Self {
        Self {
            x,
            y,
            z: LengthPercentage::ZERO,
        }
    }
}

impl FromStr for TransformOrigin {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read).ok_or_else(|| {
            ParseError::expected("one or two transform-origin positions and an optional Z length")
        })
    }
}

impl fmt::Display for TransformOrigin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.x.write(formatter, HORIZONTAL)?;
        formatter.write_str(" ")?;
        self.y.write(formatter, VERTICAL)?;
        if !self.z.is_zero_length() {
            write!(formatter, " {}", self.z)?;
        }
        Ok(())
    }
}

impl ResolveViewport for TransformOrigin {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        Self {
            x: self.x.computed(environment),
            y: self.y.computed(environment),
            z: self.z.resolve_relative(environment),
        }
    }
}

impl Interpolate for TransformOrigin {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        Self {
            x: self.x.between(other.x, progress),
            y: self.y.between(other.y, progress),
            z: self.z.between(other.z, progress),
        }
    }
}
