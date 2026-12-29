use super::*;

pub trait Interpolate: Clone {
    const REPEATS_IN_LISTS: bool = false;

    fn between(&self, _to: &Self, _progress: f64) -> Option<Self> {
        None
    }

    fn interpolate(&self, to: &Self, progress: f64) -> Self {
        self.between(to, progress)
            .unwrap_or_else(|| if progress < 0.5 { self } else { to }.clone())
    }
}

pub(crate) fn weighted(from: f32, to: f32, progress: f64) -> f32 {
    let [from, to] = [from, to].map(f64::from);
    (from + (to - from) * progress).clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32
}

fn weighted_integer(from: i32, to: i32, progress: f64) -> i32 {
    let [from, to] = [from, to].map(f64::from);
    (from + (to - from) * progress + 0.5).floor() as i32
}

fn weighted_count(from: u32, to: u32, progress: f64) -> u32 {
    let signed = |count| i32::try_from(count).unwrap_or(i32::MAX);
    weighted_integer(signed(from), signed(to), progress)
        .max(1)
        .unsigned_abs()
}

macro_rules! discrete_interpolation {
    ($($name:ident),+ $(,)?) => {
        $(impl Interpolate for $name {})+
    };
}

discrete_interpolation!(
    AlignContent,
    AlignItems,
    AlignSelf,
    JustifyContent,
    JustifyItems,
    JustifySelf,
    AnimationDirection,
    AnimationFillMode,
    AnimationName,
    AnimationPlayState,
    AnimationDuration,
    AnimationIterationCount,
    BackdropFilter,
    BackfaceVisibility,
    BackgroundAttachment,
    BackgroundBox,
    BackgroundClip,
    BackgroundRepeat,
    BaselineSource,
    BorderCollapse,
    BorderStyle,
    BoxDecorationBreak,
    BoxSizing,
    BreakAfter,
    BreakBefore,
    BreakInside,
    CaptionSide,
    Clear,
    ColorSchemeList,
    ColumnFill,
    ColumnSpan,
    Contain,
    ContainerName,
    ContainerType,
    Content,
    ContentVisibility,
    CounterIncrement,
    CounterReset,
    Quotes,
    CounterSet,
    Direction,
    Delay,
    Duration,
    EmptyCells,
    Filter,
    FlexDirection,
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
    GridAutoFlow,
    GridLine,
    GridTemplateAreas,
    HangingPunctuation,
    Hyphens,
    Image,
    LineBreak,
    ListStylePosition,
    ListStyleType,
    Overflow,
    OverflowWrap,
    Appearance,
    PointerEvents,
    Position,
    ShapeOutside,
    TableLayout,
    TextAlign,
    TextAlignLast,
    TextCombineUpright,
    TextDecorationLine,
    TextDecorationSkipInk,
    TextJustify,
    TextOrientation,
    TextOverflow,
    TextTransform,
    TextUnderlinePosition,
    TextWrapMode,
    TimingFunction,
    TouchAction,
    TransformBox,
    TransformStyle,
    TransitionBehavior,
    TransitionProperty,
    WhiteSpaceCollapse,
    WordBreak,
    WritingMode,
);

macro_rules! interpolates_inside {
    ($($name:ident { $($variant:ident $($clamp:ident)?),+ })+) => {
        $(impl Interpolate for $name {
            fn between(&self, to: &Self, progress: f64) -> Option<Self> {
                match (self, to) {
                    $((Self::$variant(from), Self::$variant(to)) => {
                        from.between(to, progress).map(|value| Self::$variant(value$(.$clamp())?))
                    },)+
                    _ => None,
                }
            }
        })+
    };
}

interpolates_inside! {
    BackgroundSizeComponent { Value not_negative }
    ColumnWidth { Length not_negative }
    ComputedColor { Absolute }
    FlexBasis { Width }
    Gap { Length not_negative }
    Inset { Value }
    Margin { Value }
    Size { Value not_negative, FitContentWithin not_negative }
    TextDecorationThickness { Length }
    TextUnderlineOffset { Length }
}

macro_rules! interpolates_length {
    ($($name:ident),+) => {
        $(impl Interpolate for $name {
            fn between(&self, to: &Self, progress: f64) -> Option<Self> {
                self.0
                    .between(&to.0, progress)
                    .map(|value| Self(value.not_negative()))
            }
        })+
    };
}

interpolates_length!(Padding);

impl Interpolate for Radius {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        let along = |from: LengthPercentage, to| {
            from.between(&to, progress)
                .map(LengthPercentage::not_negative)
        };
        Some(Self {
            horizontal: along(self.horizontal, to.horizontal)?,
            vertical: along(self.vertical, to.vertical)?,
        })
    }
}

impl Interpolate for BackgroundSize {
    const REPEATS_IN_LISTS: bool = true;

    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        let axis = |from: BackgroundSizeComponent, to| {
            if from == to {
                Some(from)
            } else {
                from.between(&to, progress)
            }
        };
        match (*self, *to) {
            (
                Self::Explicit { width, height },
                Self::Explicit {
                    width: next_width,
                    height: next_height,
                },
            ) => Some(Self::Explicit {
                width: axis(width, next_width)?,
                height: axis(height, next_height)?,
            }),
            (from, to) => (from == to).then_some(from),
        }
    }
}

impl Interpolate for BorderWidth {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        self.length()
            .between(&to.length(), progress)
            .map(|length| Self::Length(length.not_negative()))
    }
}

impl Interpolate for Spacing {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        self.amount()
            .between(&to.amount(), progress)
            .map(Self::Length)
    }
}

impl Interpolate for VerticalAlign {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        self.shift()?
            .between(&to.shift()?, progress)
            .map(Self::shifted)
    }
}

impl Interpolate for TabSize {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        match (*self, *to) {
            (Self::Number(from), Self::Number(to)) => {
                Some(Self::Number(weighted(from, to, progress).max(0.0)))
            },
            (Self::Length(from), Self::Length(to)) => from
                .between(&to, progress)
                .map(|length| Self::Length(length.not_negative())),
            _ => None,
        }
    }
}

impl Interpolate for TableBorderSpacing {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        let axis = |from: Length, to| from.between(&to, progress).map(Length::not_negative);
        Some(Self {
            horizontal: axis(self.horizontal, to.horizontal)?,
            vertical: axis(self.vertical, to.vertical)?,
        })
    }
}

impl Interpolate for ContainIntrinsicLength {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        let (from, to) = self.length().zip(to.length())?;
        Some(Self::Length(from.between(&to, progress)?.not_negative()))
    }
}

impl Interpolate for ContainIntrinsicSize {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        let axis = |from: Length, to| from.between(&to, progress).map(Length::not_negative);
        let ((width, height), (next_width, next_height)) =
            self.physical_lengths().zip(to.physical_lengths())?;
        Some(Self::Lengths {
            width: axis(width, next_width)?,
            height: axis(height, next_height)?,
        })
    }
}

impl Interpolate for TextDecorationInset {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        let (Self::Ends { start, end }, Self::Ends { start: s, end: e }) = (self, to) else {
            return None;
        };
        Some(Self::Ends {
            start: start.between(s, progress)?,
            end: end.between(e, progress)?,
        })
    }
}

impl Interpolate for TextIndent {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        ((self.hanging, self.each_line) == (to.hanging, to.each_line)).then_some(())?;
        Some(Self {
            length: self.length.between(&to.length, progress)?,
            ..*self
        })
    }
}

impl Interpolate for FlexFactor {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        Some(Self::new(weighted(self.value(), to.value(), progress)))
    }
}

impl Interpolate for Order {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        Some(Self::new(weighted_integer(
            self.value(),
            to.value(),
            progress,
        )))
    }
}

impl Interpolate for ZIndex {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        match (*self, *to) {
            (Self::Integer(from), Self::Integer(to)) => {
                Some(Self::Integer(weighted_integer(from, to, progress)))
            },
            _ => None,
        }
    }
}

impl Interpolate for ColumnCount {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        match (*self, *to) {
            (Self::Count(from), Self::Count(to)) => {
                Some(Self::Count(weighted_count(from, to, progress)))
            },
            _ => None,
        }
    }
}

macro_rules! interpolates_count {
    ($($name:ident),+) => {
        $(impl Interpolate for $name {
            fn between(&self, to: &Self, progress: f64) -> Option<Self> {
                Some(Self::new(weighted_count(self.value(), to.value(), progress)))
            }
        })+
    };
}

interpolates_count!(Orphans, Widows);

impl Interpolate for AspectRatio {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        let width = || {
            let [from, to] = [self, to].map(|ratio| ratio.preferred_ratio());
            let (from, to) = (f64::from(from?).ln(), f64::from(to?).ln());
            Some((from + (to - from) * progress).exp() as f32)
        };
        match (self, to) {
            (Self::Ratio { .. }, Self::Ratio { .. }) => Some(Self::Ratio {
                width: width()?,
                height: 1.0,
            }),
            (Self::AutoRatio { .. }, Self::AutoRatio { .. }) => Some(Self::AutoRatio {
                width: width()?,
                height: 1.0,
            }),
            _ => None,
        }
    }
}

impl Interpolate for Display {
    fn interpolate(&self, to: &Self, progress: f64) -> Self {
        match (self, to) {
            (Self::None, shown) if progress > 0.0 => *shown,
            (shown, Self::None) if progress < 1.0 => *shown,
            _ if progress < 0.5 => *self,
            _ => *to,
        }
    }
}

impl Interpolate for Visibility {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        match (*self, *to) {
            (from, to) if from != Self::Visible && to != Self::Visible => None,
            (from, _) if progress <= 0.0 => Some(from),
            (_, to) if progress >= 1.0 => Some(to),
            _ => Some(Self::Visible),
        }
    }
}

impl Interpolate for ClipPath {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        match (self, to) {
            (Self::Polygon(from), Self::Polygon(to)) if from.len() == to.len() => from
                .iter()
                .zip(to)
                .map(|((x, y), (next_x, next_y))| {
                    Some((x.between(next_x, progress)?, y.between(next_y, progress)?))
                })
                .collect::<Option<_>>()
                .map(Self::Polygon),
            _ => None,
        }
    }
}
