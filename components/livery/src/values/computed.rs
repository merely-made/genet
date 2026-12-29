use super::*;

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
    AlignContent,
    AlignItems,
    AlignSelf,
    JustifyContent,
    JustifyItems,
    JustifySelf,
    BackdropFilter,
    Filter,
    BackfaceVisibility,
    TransformBox,
    TransformStyle,
    AnimationDirection,
    AnimationFillMode,
    AnimationName,
    AnimationPlayState,
    AspectRatio,
    BackgroundAttachment,
    BackgroundBox,
    BackgroundClip,
    BackgroundRepeat,
    BaselineSource,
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
    ContentVisibility,
    ComputedColor,
    BreakAfter,
    BreakBefore,
    BreakInside,
    BoxDecorationBreak,
    Direction,
    Display,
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
    Quotes,
    CounterIncrement,
    CounterSet,
    Order,
    Overflow,
    OverflowWrap,
    Appearance,
    PointerEvents,
    Position,
    ShapeOutside,
    TableLayout,
    TextAlign,
    TextAlignLast,
    TextDecorationLine,
    TextJustify,
    TextOverflow,
    TextTransform,
    TextWrapMode,
    TouchAction,
    TransitionBehavior,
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
            Self::Length(length) => {
                Self::Length(length.resolve_relative(environment).not_negative())
            },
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

impl ResolveViewport for BackgroundSize {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        self.resolve_relative(environment)
    }
}

impl ResolveViewport for ContainIntrinsicLength {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        self.length().map_or(Self::None, |length| {
            Self::Length(length.resolve_relative(environment).not_negative())
        })
    }
}

impl ResolveViewport for ContainIntrinsicSize {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::None => Self::None,
            Self::Lengths { width, height } => Self::Lengths {
                width: width.resolve_relative(environment).not_negative(),
                height: height.resolve_relative(environment).not_negative(),
            },
        }
    }
}

impl ResolveViewport for BorderWidth {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::Length(length) => {
                Self::Length(length.resolve_relative(environment).not_negative())
            },
            Self::Calc(value) => match value.resolve_relative(environment).not_negative() {
                LengthPercentage::Length(length) => Self::Length(length),
                value => Self::Calc(value),
            },
            value => value,
        }
    }
}

impl ResolveViewport for FontSize {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::Value(value) => Self::Value(value.resolve_relative(environment).not_negative()),
            value => value,
        }
    }
}

impl ResolveViewport for Gap {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match *self {
            Self::Normal => Self::Normal,
            Self::Length(value) => Self::Length(value.resolve_relative(environment).not_negative()),
        }
    }
}

impl ResolveViewport for TableBorderSpacing {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        Self {
            horizontal: self.horizontal.resolve_relative(environment).not_negative(),
            vertical: self.vertical.resolve_relative(environment).not_negative(),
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
            Self::Value(value) => Self::Value(value.resolve_relative(environment).not_negative()),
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
        Self(self.0.resolve_relative(environment).not_negative())
    }
}

impl ResolveViewport for Radius {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        let along = |edge: LengthPercentage| edge.resolve_relative(environment).not_negative();
        Self {
            horizontal: along(self.horizontal),
            vertical: along(self.vertical),
        }
    }
}

impl ResolveViewport for Size {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        self.resolve_relative(environment)
    }
}

impl ResolveViewport for FlexBasis {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::Width(size) => Self::Width(size.resolve_relative(environment)),
            Self::Content => Self::Content,
        }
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
            Self::Length(length) => {
                Self::Length(length.resolve_relative(environment).not_negative())
            },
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
        match self {
            Self::Length(shift) => Self::shifted(shift.resolve_relative(environment)),
            keyword => *keyword,
        }
    }
}
