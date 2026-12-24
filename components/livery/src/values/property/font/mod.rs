use std::ops::RangeInclusive;

use cssparser::Parser;

use super::*;
use crate::values::read::{attempt, keyword, named, whole};
use crate::values::{Interpolate, Numeric, NumericKind};

mod family;
mod settings;
mod shorthand;
mod size;
mod style;
mod switches;
mod variants;
mod weight;
mod width;

pub use family::FontFamily;
pub(crate) use family::{serialized_family_name, single_family_name};
pub use settings::{
    FontFeatureSetting, FontFeatureSettings, FontLanguageOverride, FontVariationSetting,
    FontVariationSettings,
};
pub use shorthand::{FontParts, FontSynthesisParts, FontVariantParts};
pub use size::FontSize;
pub use style::FontStyle;
pub use switches::{FontKerning, FontOpticalSizing, FontSynthesis, FontSynthesisStyle};
pub use variants::{
    FontVariantAlternates, FontVariantCaps, FontVariantEastAsian, FontVariantLigatures,
    FontVariantNumeric, FontVariantPosition,
};
pub use weight::FontWeight;
pub use width::{FontWidth, FontWidthKeyword};

fn between(from: f32, to: f32, progress: f32) -> f32 {
    from + (to - from) * progress
}
