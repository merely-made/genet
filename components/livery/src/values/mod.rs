use std::{error::Error, fmt, str::FromStr};

mod calc;
mod color;
mod color_scheme;
mod computed;
mod content;
mod counter_style;
mod counters;
pub(crate) mod edge_position;
mod environment;
mod gradient;
mod image;
mod integer;
mod interpolate;
mod length;
mod length_unit;
mod list;
mod logical;
mod matrix_interpolation;
mod numeric;
mod property;
mod quotes;
pub(crate) mod read;
mod transform_matrix;

pub use color::{
    Color, ColorSpace, ComputedColor, HueInterpolation, SpecifiedColor, SystemColor,
    UsedColorContext,
};
pub use color_scheme::{ColorScheme, ColorSchemeList, NormalScheme};
pub use computed::ResolveViewport;
pub use content::{Content, ContentItem};
pub use counter_style::{
    AnonymousCounterStyle, CounterStyleDescriptor, CounterStyleName, CounterStyleReference,
    CounterStyleRule, CounterStyles, ListStyleType,
};
pub use counters::{
    CounterIncrement, CounterInstance, CounterOperation, CounterReset, CounterSet, CounterStart,
};
pub use edge_position::{EdgeOffset, EdgePosition};
pub use environment::{
    ContainerAxisSize, FontLength, FontLengths, MissingLengths, RelativeLengthEnvironment,
    TreeCounts,
};
pub use gradient::{
    ColorInterpolation, DrawnGradient, Gradient, GradientColor, GradientRay, GradientShape,
    GradientStop, LineDirection, RampStop, RingEnding, RingReach, StopPosition,
};
pub use image::{Image, ImageOption};
pub use integer::Integer;
pub use interpolate::Interpolate;
pub(crate) use interpolate::weighted;
pub use length::{
    CalcLengthPercentage, Length, LengthPercentage, LinearLength, MathLengthPercentage,
};
pub use length_unit::LengthUnit;
pub use list::CommaList;
pub use logical::{
    LogicalAxis, LogicalCorner, LogicalSide, PhysicalAxis, PhysicalCorner, PhysicalSide,
};
pub(crate) use matrix_interpolation::Quaternion;
pub use numeric::Numeric;
pub(crate) use numeric::NumericKind;
pub use property::BackdropFilter;
pub use property::{
    AlignContent, AlignItems, AlignSelf, AnimationDirection, AnimationDuration, AnimationFillMode,
    AnimationIterationCount, AnimationName, AnimationParts, AnimationPlayState, Appearance,
    AspectRatio, AxisPosition, BackfaceVisibility, BackgroundAttachment, BackgroundBox,
    BackgroundClip, BackgroundParts, BackgroundPositions, BackgroundRepeat, BackgroundSize,
    BackgroundSizeComponent, BaselineSource, BorderCollapse, BorderStyle, BorderWidth,
    BoxDecorationBreak, BoxShadow, BoxSizing, BreakAfter, BreakBefore, BreakInside, CaptionSide,
    Clear, Clip, ClipEdge, ClipPath, ColumnCount, ColumnFill, ColumnSpan, ColumnWidth, Contain,
    ContainIntrinsicLength, ContainIntrinsicSize, ContainerName, ContainerType, ContentAlignment,
    ContentPosition, ContentVisibility, ControlPoint, Delay, Direction, Display, DisplayInside,
    DisplayOutside, Duration, EmptyCells, Filter, FilterFunction, FlexBasis, FlexDirection,
    FlexFactor, FlexWrap, Float, FontFamily, FontFeatureSetting, FontFeatureSettings, FontKerning,
    FontLanguageOverride, FontOpticalSizing, FontParts, FontSize, FontStyle, FontSynthesis,
    FontSynthesisParts, FontSynthesisStyle, FontVariantAlternates, FontVariantCaps,
    FontVariantEastAsian, FontVariantLigatures, FontVariantNumeric, FontVariantParts,
    FontVariantPosition, FontVariationSetting, FontVariationSettings, FontWeight, FontWidth,
    FontWidthKeyword, Gap, GridAreas, GridAutoFlow, GridAutoTracks, GridLine, GridParts,
    GridTemplate, GridTemplateAreas, GridTemplateParts, HangingPunctuation, Hyphens, Inset,
    JustifyContent, JustifyItems, JustifySelf, LineBreak, LineHeight, LineNameListEntry,
    ListStylePosition, Margin, NamedArea, Opacity, Order, Orphans, Overflow, OverflowPosition,
    OverflowWrap, Padding, Perspective, PointerEvents, Position, PositionX, PositionY, Radius,
    RepeatCount, RepeatStyle, Rotate, Scale, SelfAlignment, SelfPosition, Shadow, Shadows,
    ShapeOutside, Size, Spacing, StepPosition, TabSize, TableBorderSpacing, TableLayout, TablePart,
    TextAlign, TextAlignLast, TextCombineUpright, TextDecorationColor, TextDecorationInset,
    TextDecorationLine, TextDecorationSkipInk, TextDecorationStyle, TextDecorationThickness,
    TextIndent, TextJustify, TextOrientation, TextOverflow, TextOverflowMark, TextShadow,
    TextTransform, TextTransformCase, TextUnderlineOffset, TextUnderlinePosition, TextWrapMode,
    TimingFunction, TouchAction, TrackBreadth, TrackListEntry, TrackSize, Transform, TransformBox,
    TransformFunction, TransformMix, TransformOrigin, TransformStyle, TransitionBehavior,
    TransitionParts, TransitionProperty, TransitionTarget, Translate, UnderlineHeight,
    UnderlineSide, VerticalAlign, Visibility, WhiteSpaceCollapse, WhiteSpaceParts, Widows,
    WordBreak, WritingMode, ZIndex, computed_grid_shorthand, parse_placement, serialize_placement,
};
pub use property::{AutoColor, OutlineOffset, OutlineStyle};
pub(crate) use property::{serialized_family_name, single_family_name, specified_shadows};
pub use quotes::{Quote, Quotes};
pub use transform_matrix::{Matrix2D, Matrix3D};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParseError {
    expected: &'static str,
}

impl ParseError {
    pub(crate) const fn expected(expected: &'static str) -> Self {
        Self { expected }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "expected {}", self.expected)
    }
}

impl Error for ParseError {}

pub trait CssValue: Sized + fmt::Display + FromStr<Err = ParseError> {
    fn parse_css(input: &str) -> Result<Self, ParseError> {
        input.parse()
    }

    fn to_css_string(&self) -> String {
        self.to_string()
    }
}

impl<T> CssValue for T where T: Sized + fmt::Display + FromStr<Err = ParseError> {}

pub(crate) fn percentage_number(fraction: f32) -> f32 {
    let value = f64::from(fraction) * 100.0;
    if value == 0.0 || !value.is_finite() {
        return value as f32;
    }
    let magnitude = value.abs().log10().floor() as i32;
    (1..=9)
        .map(|digits| {
            let scale = 10f64.powi(digits - 1 - magnitude);
            ((value * scale).round() / scale) as f32
        })
        .find(|candidate| candidate / 100.0 == fraction)
        .unwrap_or(fraction * 100.0)
}

pub(crate) const fn representable(value: f32) -> f32 {
    value.clamp(f32::MIN, f32::MAX)
}

pub(crate) fn format_term(value: f32, unit: &str) -> String {
    let degenerate = if value.is_nan() {
        "NaN"
    } else if value == f32::INFINITY {
        "infinity"
    } else if value == f32::NEG_INFINITY {
        "-infinity"
    } else {
        return format_number(value) + unit;
    };
    if unit.is_empty() {
        degenerate.to_owned()
    } else {
        format!("{degenerate} * 1{unit}")
    }
}

pub(crate) fn format_number(value: f32) -> String {
    const DECIMALS: usize = 6;
    if value == 0.0 {
        return "0".to_owned();
    }
    let shortest = value.to_string();
    let decimals = shortest.split_once('.').map_or(0, |(_, part)| part.len());
    if decimals <= DECIMALS {
        return shortest;
    }
    let rounded = format!("{value:.DECIMALS$}");
    match rounded.trim_end_matches('0').trim_end_matches('.') {
        "0" | "-0" => "0".to_owned(),
        rounded => rounded.to_owned(),
    }
}

macro_rules! keyword_value {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $($variant:ident => $css:literal),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub enum $name {
            $($variant),+
        }

        impl std::str::FromStr for $name {
            type Err = $crate::values::ParseError;

            fn from_str(input: &str) -> Result<Self, Self::Err> {
                match input.trim().to_ascii_lowercase().as_str() {
                    $($css => Ok(Self::$variant),)+
                    _ => Err($crate::values::ParseError::expected(stringify!($name))),
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(match self {
                    $(Self::$variant => $css,)+
                })
            }
        }
    };
}

pub(crate) use keyword_value;
