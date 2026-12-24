use super::*;
use crate::values::LengthUnit;
use crate::values::property::grid::is_negative;

const STEP: f32 = 1.2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FontSize {
    XXSmall,
    XSmall,
    Small,
    Medium,
    Large,
    XLarge,
    XXLarge,
    XXXLarge,
    Larger,
    Smaller,
    Value(LengthPercentage),
}

impl FontSize {
    const KEYWORDS: [(&'static str, Self); 10] = [
        ("xx-small", Self::XXSmall),
        ("x-small", Self::XSmall),
        ("small", Self::Small),
        ("medium", Self::Medium),
        ("large", Self::Large),
        ("x-large", Self::XLarge),
        ("xx-large", Self::XXLarge),
        ("xxx-large", Self::XXXLarge),
        ("larger", Self::Larger),
        ("smaller", Self::Smaller),
    ];

    pub const fn px(value: f32) -> Self {
        Self::Value(LengthPercentage::Length(Length::px(value)))
    }

    pub const fn absolute_px(self) -> Option<f32> {
        match self {
            Self::XXSmall => Some(9.6),
            Self::XSmall => Some(12.0),
            Self::Small => Some(13.333_333),
            Self::Medium => Some(16.0),
            Self::Large => Some(18.0),
            Self::XLarge => Some(24.0),
            Self::XXLarge => Some(32.0),
            Self::XXXLarge => Some(48.0),
            Self::Larger | Self::Smaller | Self::Value(_) => None,
        }
    }

    pub fn used_px(self, inherited: f32, root: f32) -> f32 {
        let size = match self {
            Self::Larger => inherited * STEP,
            Self::Smaller => inherited / STEP,
            Self::Value(value) => value.to_px(inherited, root, inherited),
            keyword => keyword.absolute_px().unwrap_or(inherited),
        };
        if size.is_nan() { 0.0 } else { size.max(0.0) }
    }

    fn resolved_px(self) -> Option<f32> {
        match self {
            Self::Value(LengthPercentage::Length(Length {
                value,
                unit: LengthUnit::Px,
            })) => Some(value),
            keyword => keyword.absolute_px(),
        }
    }
}

impl FromStr for FontSize {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if let Some(size) = whole(input, |parser| named(parser, &Self::KEYWORDS)) {
            return Ok(size);
        }
        let value = input.trim().parse::<LengthPercentage>()?;
        if is_negative(value) {
            Err(ParseError::expected("a non-negative font size"))
        } else {
            Ok(Self::Value(value))
        }
    }
}

impl fmt::Display for FontSize {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Self::Value(value) = self {
            return value.fmt(formatter);
        }
        let keyword = Self::KEYWORDS.iter().find(|(_, size)| size == self);
        formatter.write_str(keyword.map_or("medium", |(name, _)| name))
    }
}

impl Interpolate for FontSize {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        match (self.resolved_px(), other.resolved_px()) {
            (Some(from), Some(to)) => Self::px(between(from, to, progress).max(0.0)),
            _ if progress < 0.5 => *self,
            _ => *other,
        }
    }
}
