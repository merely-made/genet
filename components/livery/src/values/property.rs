use std::{fmt, str::FromStr};

use super::{
    Color, ComputedColor, Length, LengthPercentage, MathLengthPercentage, ParseError,
    RelativeLengthEnvironment, format_number, keyword_value, weighted,
};

mod alignment;
mod animation;
mod animation_list;
mod aspect_ratio;
mod auto_color;
mod backgrounds;
mod clip;
mod columns;
mod containment;
mod display;
mod easing;
mod effects;
mod font;
mod grid;
mod layout;
mod outline;
mod shadows;
mod text_decoration;
mod text_overflow;
mod time;
mod transform;
mod transition;
mod typography;
mod white_space;
mod writing;

pub use alignment::*;
pub use animation::*;
pub use animation_list::*;
pub use aspect_ratio::*;
pub use auto_color::*;
pub use backgrounds::*;
pub use clip::*;
pub use columns::*;
pub use containment::*;
pub use display::*;
pub use easing::*;
pub use effects::*;
pub use font::*;
pub(crate) use font::{serialized_family_name, single_family_name};
pub use grid::*;
pub use layout::*;
pub use outline::*;
pub use shadows::*;
pub use text_decoration::*;
pub use text_overflow::*;
pub use time::*;
pub use transform::*;
pub use transition::*;
pub use typography::*;
pub use white_space::*;
pub use writing::*;
