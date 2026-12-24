use std::{error::Error, fmt, str::FromStr};

mod calc;
mod color;
mod color_scheme;
mod content;
mod counter_style;
mod counters;
pub(crate) mod edge_position;
mod environment;
mod length;
mod length_unit;
mod logical;
mod numeric;
mod property;
pub(crate) mod read;
mod transform_matrix;

pub use color::{
    Color, ColorSpace, ComputedColor, HueInterpolation, SpecifiedColor, SystemColor,
    UsedColorContext,
};
pub use color_scheme::{ColorScheme, ColorSchemeList, NormalScheme};
pub use content::{Content, ContentItem};
pub use counter_style::{
    AnonymousCounterStyle, CounterStyleDescriptor, CounterStyleName, CounterStyleReference,
    CounterStyleRule, CounterStyles, ListStyleType,
};
pub use counters::{CounterIncrement, CounterInstance, CounterOperation, CounterReset, CounterSet, CounterStart};
pub use edge_position::{EdgeOffset, EdgePosition};
pub use environment::{
    ContainerAxisSize, FontLength, FontLengths, MissingLengths, RelativeLengthEnvironment,
    TreeCounts,
};
pub use length::{CalcLengthPercentage, Length, LengthPercentage, MathLengthPercentage};
pub use length_unit::LengthUnit;
pub use logical::{LogicalAxis, LogicalSide, PhysicalAxis, PhysicalSide};
pub use numeric::Numeric;
pub(crate) use numeric::NumericKind;
pub use property::BackdropFilter;
pub(crate) use property::{serialized_family_name, single_family_name};
pub use property::{
    Alignment, AnimationDelay, AnimationName, AnimationPlayState, AspectRatio, BackfaceVisibility,
    BackgroundAttachment, BackgroundBox, BackgroundImage, BackgroundPosition, BackgroundRepeat,
    BackgroundSize, BackgroundSizeComponent, BorderCollapse, BorderStyle, BorderWidth,
    BoxDecorationBreak, BoxShadow, BoxShadowValue, BoxSizing, BreakAfter, BreakBefore, BreakInside,
    CaptionSide, Clear, Clip, ClipEdge, ClipPath, ColumnCount, ColumnFill, ColumnSpan, ColumnWidth,
    Contain, ContainIntrinsicSize, ContainerName, ContainerType, Direction, Display, Duration,
    EmptyCells, Filter, FilterFunction, FlexBasis, FlexDirection, FlexFactor, FlexWrap, Float,
    FontFamily, FontFeatureSetting, FontFeatureSettings, FontKerning, FontLanguageOverride,
    FontOpticalSizing, FontParts, FontSize, FontStyle, FontSynthesis, FontSynthesisParts,
    FontSynthesisStyle, FontVariantAlternates, FontVariantCaps, FontVariantEastAsian,
    FontVariantLigatures, FontVariantNumeric, FontVariantParts, FontVariantPosition,
    FontVariationSetting, FontVariationSettings, FontWeight, FontWidth, FontWidthKeyword, Gap,
    GridAreas, GridAutoFlow, GridAutoTracks, GridLine, GridParts, GridTemplate,
    GridTemplateAreas, GridTemplateParts, HangingPunctuation, Hyphens, Inset, LineBreak, LineHeight,
    LineNameListEntry, ListStylePosition, Margin, NamedArea, Opacity, Order, Orphans, Overflow,
    OverflowWrap, Padding, Perspective, PointerEvents, Position, Radius,
    RepeatCount, RepeatStyle, Rotate, Scale, ShapeOutside, Size, Spacing, StepPosition, TabSize,
    TableBorderSpacing, TableLayout, TextAlign, TextAlignLast, TextCombineUpright,
    TextDecorationColor, TextDecorationLine, TextIndent, TextJustify, TextOrientation,
    TextTransform, TextTransformCase, TextWrapMode, TimingFunction, TrackBreadth, TrackListEntry,
    TrackSize, Transform, TransformBox, TransformFunction, TransformOrigin, TransformStyle,
    TransitionProperty,
    Translate, VerticalAlign, Visibility, WhiteSpaceCollapse, Widows, WordBreak, WritingMode,
    ZIndex, computed_grid_shorthand, parse_placement, serialize_placement,
};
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

pub trait ResolveViewport: Clone {
    fn resolve_viewport(&self, viewport_width: f32, viewport_height: f32) -> Self {
        self.resolve_relative_lengths(RelativeLengthEnvironment::uniform_viewport(
            viewport_width,
            viewport_height,
        ))
    }

    fn resolve_relative_lengths(&self, _environment: RelativeLengthEnvironment) -> Self {
        self.clone()
    }

    const RESOLVES_RELATIVE: bool = false;
}

macro_rules! unchanged_viewport_resolution {
    ($($name:ident),+ $(,)?) => {
        $(
            impl ResolveViewport for $name {}
        )+
    };
}

unchanged_viewport_resolution!(
    Alignment,
    BackdropFilter,
    Filter,
    BackfaceVisibility,
    TransformBox,
    TransformStyle,
    AnimationDelay,
    AnimationName,
    AnimationPlayState,
    AspectRatio,
    BackgroundAttachment,
    BackgroundBox,
    BackgroundImage,
    BackgroundRepeat,
    BorderCollapse,
    BorderStyle,
    BoxSizing,
    CaptionSide,
    Clear,
    ColorSchemeList,
    ColumnCount,
    ColumnFill,
    ColumnSpan,
    Contain,
    ContainerName,
    ContainerType,
    ComputedColor,
    BreakAfter,
    BreakBefore,
    BreakInside,
    BoxDecorationBreak,
    Direction,
    Display,
    Duration,
    EmptyCells,
    FlexDirection,
    FlexFactor,
    FlexWrap,
    Float,
    FontFamily,
    FontFeatureSettings,
    FontKerning,
    FontLanguageOverride,
    FontOpticalSizing,
    FontStyle,
    FontSynthesis,
    FontSynthesisStyle,
    FontVariantAlternates,
    FontVariantCaps,
    FontVariantEastAsian,
    FontVariantLigatures,
    FontVariantNumeric,
    FontVariantPosition,
    FontVariationSettings,
    FontWeight,
    FontWidth,
    GridAutoFlow,
    GridLine,
    GridTemplateAreas,
    HangingPunctuation,
    Hyphens,
    Orphans,
    LineBreak,
    ListStylePosition,
    ListStyleType,
    Content,
    CounterReset,
    CounterIncrement,
    CounterSet,
    Order,
    Overflow,
    OverflowWrap,
    PointerEvents,
    Position,
    ShapeOutside,
    TableLayout,
    TextAlign,
    TextAlignLast,
    TextDecorationLine,
    TextJustify,
    TextTransform,
    TextWrapMode,
    TimingFunction,
    TransitionProperty,
    Visibility,
    WhiteSpaceCollapse,
    WordBreak,
    WritingMode,
    TextCombineUpright,
    TextOrientation,
    Widows,
);

impl ResolveViewport for ColumnWidth {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::Length(length) => Self::Length(length.resolve_relative(environment)),
            Self::Auto => Self::Auto,
        }
    }
}

impl ResolveViewport for ClipPath {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::None => Self::None,
            Self::Polygon(points) => Self::Polygon(
                points
                    .iter()
                    .map(|(x, y)| {
                        (
                            x.resolve_relative(environment),
                            y.resolve_relative(environment),
                        )
                    })
                    .collect(),
            ),
        }
    }
}

impl ResolveViewport for ZIndex {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        self.resolve_math(environment)
    }
}

impl ResolveViewport for GridTemplate {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        self.map_tracks(|track| track.resolve_relative(environment))
    }
}

impl ResolveViewport for GridAutoTracks {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        Self(
            self.0
                .iter()
                .map(|track| track.resolve_relative(environment))
                .collect(),
        )
    }
}

impl ResolveViewport for BackgroundPosition {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        Self {
            x: self.x.resolve_relative(environment),
            y: self.y.resolve_relative(environment),
        }
    }
}

impl ResolveViewport for BackgroundSize {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        self.resolve_relative(environment)
    }
}

impl ResolveViewport for ContainIntrinsicSize {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::None => Self::None,
            Self::Lengths { width, height } => Self::Lengths {
                width: width.resolve_relative(environment),
                height: height.resolve_relative(environment),
            },
        }
    }
}

impl ResolveViewport for BorderWidth {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::Length(length) => Self::Length(length.resolve_relative(environment)),
            value => value,
        }
    }
}

impl ResolveViewport for BoxShadow {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::None => Self::None,
            Self::Value(value) => Self::Value(BoxShadowValue {
                offset_x: value.offset_x.resolve_relative(environment),
                offset_y: value.offset_y.resolve_relative(environment),
                blur_radius: value.blur_radius.resolve_relative(environment),
                spread_radius: value.spread_radius.resolve_relative(environment),
                color: value.color.clone(),
                inset: value.inset,
            }),
        }
    }
}

impl ResolveViewport for FontSize {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::Value(value) => Self::Value(value.resolve_relative(environment)),
            value => value,
        }
    }
}

impl ResolveViewport for Gap {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::Normal => Self::Normal,
            Self::Length(value) => Self::Length(value.resolve_relative(environment)),
        }
    }
}

impl ResolveViewport for TableBorderSpacing {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        Self {
            horizontal: self.horizontal.resolve_relative(environment),
            vertical: self.vertical.resolve_relative(environment),
        }
    }
}

impl ResolveViewport for Inset {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::Value(value) => Self::Value(value.resolve_relative(environment)),
            value => value,
        }
    }
}

impl ResolveViewport for LineHeight {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::Value(value) => Self::Value(value.resolve_relative(environment)),
            value => value,
        }
    }
}

impl ResolveViewport for Margin {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::Value(value) => Self::Value(value.resolve_relative(environment)),
            value => value,
        }
    }
}

impl ResolveViewport for Padding {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        Self(self.0.resolve_relative(environment))
    }
}

impl ResolveViewport for Radius {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        Self(self.0.resolve_relative(environment))
    }
}

impl ResolveViewport for Size {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::FitContent(value) => Self::FitContent(value.resolve_relative(environment)),
            Self::Value(value) => Self::Value(value.resolve_relative(environment)),
            value => value,
        }
    }
}

impl ResolveViewport for FlexBasis {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        self.resolve_relative(environment)
    }
}

impl ResolveViewport for TextIndent {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        Self {
            length: self.length.resolve_relative(environment),
            ..*self
        }
    }
}

impl ResolveViewport for TabSize {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::Length(length) => Self::Length(length.resolve_relative(environment)),
            value => value,
        }
    }
}

impl ResolveViewport for Spacing {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::Length(value) => Self::Length(value.resolve_relative(environment)),
            value => value,
        }
    }
}

impl ResolveViewport for VerticalAlign {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::Length(value) => Self::Length(value.resolve_relative(environment)),
            value => value,
        }
    }
}

pub trait Interpolate: Clone {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        if progress < 0.5 {
            self.clone()
        } else {
            other.clone()
        }
    }
}

macro_rules! discrete_interpolation {
    ($($name:ident),+ $(,)?) => {
        $(impl Interpolate for $name {})+
    };
}

discrete_interpolation!(
    BackdropFilter,
    Filter,
    BackfaceVisibility,
    TransformBox,
    TransformStyle,
    Alignment,
    AnimationDelay,
    AnimationName,
    AnimationPlayState,
    AspectRatio,
    BreakAfter,
    BreakBefore,
    BreakInside,
    BackgroundAttachment,
    BackgroundBox,
    BorderCollapse,
    BoxSizing,
    BoxDecorationBreak,
    CaptionSide,
    ClipPath,
    Clear,
    ColorSchemeList,
    ColumnCount,
    ColumnFill,
    ColumnSpan,
    ColumnWidth,
    Contain,
    ContainIntrinsicSize,
    ContainerName,
    ContainerType,
    Direction,
    Display,
    Duration,
    EmptyCells,
    FlexDirection,
    FlexFactor,
    FlexWrap,
    Float,
    FontFamily,
    FontFeatureSettings,
    FontKerning,
    FontLanguageOverride,
    FontOpticalSizing,
    FontSynthesis,
    FontSynthesisStyle,
    FontVariantAlternates,
    FontVariantCaps,
    FontVariantEastAsian,
    FontVariantLigatures,
    FontVariantNumeric,
    FontVariantPosition,
    Gap,
    GridAutoFlow,
    GridAutoTracks,
    GridLine,
    GridTemplate,
    GridTemplateAreas,
    HangingPunctuation,
    Hyphens,
    Orphans,
    Inset,
    LineBreak,
    ListStylePosition,
    ListStyleType,
    Content,
    CounterReset,
    CounterIncrement,
    CounterSet,
    Margin,
    Order,
    Overflow,
    OverflowWrap,
    Padding,
    PointerEvents,
    Position,
    ShapeOutside,
    Size,
    Spacing,
    TabSize,
    TableBorderSpacing,
    TableLayout,
    TextAlign,
    TextAlignLast,
    TextDecorationLine,
    TextIndent,
    TextJustify,
    TextTransform,
    TextWrapMode,
    TimingFunction,
    TransitionProperty,
    VerticalAlign,
    Visibility,
    WhiteSpaceCollapse,
    WordBreak,
    WritingMode,
    TextCombineUpright,
    TextOrientation,
    Widows,
    ZIndex,
);

impl Interpolate for FlexBasis {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        (*self).interpolate(*other, progress)
    }
}

impl Interpolate for Color {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        Self::interpolate(*self, *other, progress)
    }
}

impl Interpolate for BackgroundImage {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        self.interpolate(other, progress)
    }
}

impl Interpolate for BackgroundPosition {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        Self::interpolate(*self, *other, progress)
    }
}

impl Interpolate for BackgroundRepeat {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        Self::interpolate(*self, *other, progress)
    }
}

impl Interpolate for BackgroundSize {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        Self::interpolate(*self, *other, progress)
    }
}

impl Interpolate for BorderStyle {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        Self::interpolate(*self, *other, progress)
    }
}

impl Interpolate for BorderWidth {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        Self::interpolate(*self, *other, progress)
    }
}

impl Interpolate for Radius {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        Self::interpolate(*self, *other, progress)
    }
}

impl Interpolate for BoxShadow {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        self.interpolate(other, progress)
    }
}

impl Interpolate for ComputedColor {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        self.interpolate(other, progress)
    }
}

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
