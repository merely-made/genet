use cssparser::Parser;

use super::*;
use crate::values::edge_position::{HORIZONTAL, VERTICAL};
use crate::values::read::{attempt, keyword, named, value, whole};
use crate::values::{CommaList, EdgeOffset, EdgePosition, Image, Interpolate, ResolveViewport};
use crate::{ComputedValues, PropertyId, PropertyValue};

mod layers;

pub use layers::BackgroundParts;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxisPosition<const VERTICAL_AXIS: bool> {
    pub offset: EdgeOffset,
    pub follows_writing: bool,
}

pub type PositionX = AxisPosition<false>;
pub type PositionY = AxisPosition<true>;

impl<const VERTICAL_AXIS: bool> AxisPosition<VERTICAL_AXIS> {
    pub const START: Self = Self::plain(EdgeOffset::Offset(LengthPercentage::Percentage(0.0)));
    const SIDES: [&'static str; 2] = if VERTICAL_AXIS { VERTICAL } else { HORIZONTAL };
    const WRITTEN_SIDES: [&'static str; 2] = if VERTICAL_AXIS {
        ["y-start", "y-end"]
    } else {
        ["x-start", "x-end"]
    };

    pub const fn plain(offset: EdgeOffset) -> Self {
        Self {
            offset,
            follows_writing: false,
        }
    }

    pub fn to_px(self, em: f32, extent: f32, mirrored: bool) -> f32 {
        let offset = match self.offset {
            offset if !(self.follows_writing && mirrored) => offset,
            EdgeOffset::Start => EdgeOffset::End,
            EdgeOffset::End => EdgeOffset::Start,
            EdgeOffset::FromStart(offset) => EdgeOffset::FromEnd(offset),
            EdgeOffset::FromEnd(offset) => EdgeOffset::FromStart(offset),
            offset => offset,
        };
        offset.to_px(em, extent)
    }

    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        let [start, end] = Self::SIDES;
        let [written_start, written_end] = Self::WRITTEN_SIDES;
        let sides = [
            (start, (EdgeOffset::Start, false)),
            (end, (EdgeOffset::End, false)),
            (written_start, (EdgeOffset::Start, true)),
            (written_end, (EdgeOffset::End, true)),
            ("center", (EdgeOffset::Center, false)),
        ];
        let Some((side, follows_writing)) = named(parser, &sides) else {
            return value(parser).map(EdgeOffset::Offset).map(Self::plain);
        };
        let offset = match side {
            EdgeOffset::Start => value(parser).map(EdgeOffset::FromStart),
            EdgeOffset::End => value(parser).map(EdgeOffset::FromEnd),
            _ => None,
        }
        .unwrap_or(side);
        Some(Self {
            offset,
            follows_writing,
        })
    }
}

impl<const VERTICAL_AXIS: bool> FromStr for AxisPosition<VERTICAL_AXIS> {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read).ok_or(ParseError::expected("a position along one axis"))
    }
}

impl<const VERTICAL_AXIS: bool> fmt::Display for AxisPosition<VERTICAL_AXIS> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sides = if self.follows_writing {
            Self::WRITTEN_SIDES
        } else {
            Self::SIDES
        };
        self.offset.write(formatter, sides)
    }
}

impl<const VERTICAL_AXIS: bool> ResolveViewport for AxisPosition<VERTICAL_AXIS> {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        let resolved = |offset: LengthPercentage| offset.resolve_relative(environment);
        let offset = match self.offset {
            offset if !self.follows_writing => offset.computed(environment),
            EdgeOffset::FromStart(offset) => EdgeOffset::FromStart(resolved(offset)),
            EdgeOffset::FromEnd(offset) => EdgeOffset::FromEnd(resolved(offset)),
            side => side,
        };
        Self {
            offset,
            follows_writing: self.follows_writing,
        }
    }
}

impl<const VERTICAL_AXIS: bool> Interpolate for AxisPosition<VERTICAL_AXIS> {
    const REPEATS_IN_LISTS: bool = true;

    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        (self.follows_writing == to.follows_writing).then_some(())?;
        let (from, to) = (self.offset, to.offset);
        let moved = from
            .length_percentage()
            .between(&to.length_percentage(), progress)?;
        Some(Self {
            offset: if self.follows_writing {
                EdgeOffset::FromStart(moved)
            } else {
                EdgeOffset::Offset(moved)
            },
            follows_writing: self.follows_writing,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BackgroundPositions {
    pub x: CommaList<PositionX>,
    pub y: CommaList<PositionY>,
}

fn write_place(x: PositionX, y: PositionY) -> Option<String> {
    if x.follows_writing || y.follows_writing {
        return None;
    }
    let from_side =
        |offset: EdgeOffset| matches!(offset, EdgeOffset::FromStart(_) | EdgeOffset::FromEnd(_));
    let beside = |offset: EdgeOffset, other: EdgeOffset| match offset {
        EdgeOffset::Offset(offset) if from_side(other) => EdgeOffset::FromStart(offset),
        offset => offset,
    };
    Some(
        EdgePosition {
            x: beside(x.offset, y.offset),
            y: beside(y.offset, x.offset),
        }
        .to_string(),
    )
}

fn read_place(parser: &mut Parser<'_>) -> Option<(PositionX, PositionY)> {
    EdgePosition::read_with_three(parser)
        .map(|place| (PositionX::plain(place.x), PositionY::plain(place.y)))
}

impl FromStr for BackgroundPositions {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        const EXPECTED: ParseError = ParseError::expected("a list of background positions");
        let (x, y) = split_top_level_commas(input)
            .into_iter()
            .map(|place| whole(place, read_place))
            .collect::<Option<(Vec<_>, Vec<_>)>>()
            .ok_or(EXPECTED)?;
        Ok(Self {
            x: CommaList::of(x).ok_or(EXPECTED)?,
            y: CommaList::of(y).ok_or(EXPECTED)?,
        })
    }
}

impl BackgroundPositions {
    pub fn serialize(&self) -> Option<String> {
        let (x, y) = (self.x.items(), self.y.items());
        (x.len() == y.len()).then_some(())?;
        let places = x.iter().zip(y).map(|(x, y)| write_place(*x, *y));
        places
            .collect::<Option<Vec<_>>>()
            .map(|places| places.join(", "))
    }
}

keyword_value! {
    pub enum RepeatStyle {
        Repeat => "repeat",
        NoRepeat => "no-repeat",
        Space => "space",
        Round => "round",
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct BackgroundRepeat {
    pub x: RepeatStyle,
    pub y: RepeatStyle,
}

impl BackgroundRepeat {
    pub const REPEAT: Self = Self::new(RepeatStyle::Repeat, RepeatStyle::Repeat);
    pub const NO_REPEAT: Self = Self::new(RepeatStyle::NoRepeat, RepeatStyle::NoRepeat);

    pub const fn new(x: RepeatStyle, y: RepeatStyle) -> Self {
        Self { x, y }
    }

    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        const ALONG_ONE_AXIS: [(&str, BackgroundRepeat); 2] = [
            (
                "repeat-x",
                BackgroundRepeat::new(RepeatStyle::Repeat, RepeatStyle::NoRepeat),
            ),
            (
                "repeat-y",
                BackgroundRepeat::new(RepeatStyle::NoRepeat, RepeatStyle::Repeat),
            ),
        ];
        named(parser, &ALONG_ONE_AXIS).or_else(|| {
            let x = keyword(parser)?;
            Some(Self::new(x, keyword(parser).unwrap_or(x)))
        })
    }
}

impl FromStr for BackgroundRepeat {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read).ok_or(ParseError::expected(
            "one or two background-repeat keywords",
        ))
    }
}

impl fmt::Display for BackgroundRepeat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.x, self.y) {
            (RepeatStyle::Repeat, RepeatStyle::NoRepeat) => formatter.write_str("repeat-x"),
            (RepeatStyle::NoRepeat, RepeatStyle::Repeat) => formatter.write_str("repeat-y"),
            (x, y) if x == y => x.fmt(formatter),
            (x, y) => write!(formatter, "{x} {y}"),
        }
    }
}

keyword_value! {
    pub enum BackgroundBox {
        BorderBox => "border-box",
        PaddingBox => "padding-box",
        ContentBox => "content-box",
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum BackgroundClip {
    Box(BackgroundBox),
    BorderArea,
    Text,
    BorderAreaAndText,
}

impl BackgroundClip {
    pub const BORDER_BOX: Self = Self::Box(BackgroundBox::BorderBox);

    pub const fn shows_text(self) -> bool {
        matches!(self, Self::Text | Self::BorderAreaAndText)
    }

    pub const fn shows_border_area(self) -> bool {
        matches!(self, Self::BorderArea | Self::BorderAreaAndText)
    }

    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        Self::read_area(parser).or_else(|| keyword(parser).map(Self::Box))
    }

    fn read_area(parser: &mut Parser<'_>) -> Option<Self> {
        const AREAS: [(&str, BackgroundClip); 2] = [
            ("border-area", BackgroundClip::BorderArea),
            ("text", BackgroundClip::Text),
        ];
        let first = named(parser, &AREAS)?;
        let second = attempt(parser, |parser| {
            named(parser, &AREAS).filter(|second| *second != first)
        });
        Some(second.map_or(first, |_| Self::BorderAreaAndText))
    }
}

impl FromStr for BackgroundClip {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read).ok_or(ParseError::expected("a box, border-area or text"))
    }
}

impl fmt::Display for BackgroundClip {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Box(edge) => edge.fmt(formatter),
            Self::BorderArea => formatter.write_str("border-area"),
            Self::Text => formatter.write_str("text"),
            Self::BorderAreaAndText => formatter.write_str("border-area text"),
        }
    }
}

keyword_value! {
    pub enum BackgroundAttachment {
        Scroll => "scroll",
        Fixed => "fixed",
        Local => "local",
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BackgroundSizeComponent {
    Auto,
    Value(LengthPercentage),
}

impl BackgroundSizeComponent {
    fn resolve_relative(self, environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::Auto => Self::Auto,
            Self::Value(value) => Self::Value(value.resolve_relative(environment).not_negative()),
        }
    }

    pub fn used(self, em: f32, extent: f32) -> Option<f32> {
        match self {
            Self::Auto => None,
            Self::Value(value) => Some(value.to_px(em, 16.0, extent).max(0.0)),
        }
    }

    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        named(parser, &[("auto", Self::Auto)]).or_else(|| {
            value(parser)
                .filter(|size: &LengthPercentage| !size.is_negative())
                .map(Self::Value)
        })
    }
}

impl fmt::Display for BackgroundSizeComponent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::Value(value) => value.fmt(formatter),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BackgroundSize {
    Cover,
    Contain,
    Explicit {
        width: BackgroundSizeComponent,
        height: BackgroundSizeComponent,
    },
}

impl BackgroundSize {
    pub const AUTO: Self = Self::Explicit {
        width: BackgroundSizeComponent::Auto,
        height: BackgroundSizeComponent::Auto,
    };

    pub fn resolve_relative(self, environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::Explicit { width, height } => Self::Explicit {
                width: width.resolve_relative(environment),
                height: height.resolve_relative(environment),
            },
            keyword => keyword,
        }
    }

    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        named(
            parser,
            &[("cover", Self::Cover), ("contain", Self::Contain)],
        )
        .or_else(|| {
            let width = BackgroundSizeComponent::read(parser)?;
            let height = attempt(parser, BackgroundSizeComponent::read);
            Some(Self::Explicit {
                width,
                height: height.unwrap_or(BackgroundSizeComponent::Auto),
            })
        })
    }
}

impl FromStr for BackgroundSize {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read).ok_or(ParseError::expected(
            "cover, contain, or one or two background-size values",
        ))
    }
}

impl fmt::Display for BackgroundSize {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cover => formatter.write_str("cover"),
            Self::Contain => formatter.write_str("contain"),
            size if *size == Self::AUTO => formatter.write_str("auto"),
            Self::Explicit { width, height } => write!(formatter, "{width} {height}"),
        }
    }
}

impl CommaList<Image> {
    pub fn change_colors(&mut self, change: &mut dyn FnMut(&mut ComputedColor)) {
        let depends_on_context = self
            .items()
            .iter()
            .flat_map(Image::colors)
            .any(|color| !matches!(color, ComputedColor::Absolute(_)));
        if depends_on_context {
            self.change(|image| image.change_colors(change));
        }
    }

    pub fn map_urls(&mut self, map: &dyn Fn(&str) -> String) {
        if self.items().iter().flat_map(Image::urls).next().is_some() {
            self.change(|image| image.map_urls(map));
        }
    }
}

impl ComputedValues {
    pub fn get_layered(&self, property: PropertyId) -> PropertyValue {
        let layers = self.background_image.items().len();
        let mut value = self.get(property);
        match &mut value {
            PropertyValue::PositionXList(places) => places.fit(layers),
            PropertyValue::PositionYList(places) => places.fit(layers),
            PropertyValue::BackgroundSizeList(sizes) => sizes.fit(layers),
            PropertyValue::BackgroundRepeatList(repeats) => repeats.fit(layers),
            PropertyValue::BackgroundAttachmentList(attachments) => attachments.fit(layers),
            PropertyValue::BackgroundBoxList(boxes) => boxes.fit(layers),
            PropertyValue::BackgroundClipList(clips) => clips.fit(layers),
            _ => {},
        }
        value
    }
}

pub(crate) fn split_top_level_commas(input: &str) -> Vec<&str> {
    crate::css_source::split_top_level(input, ',')
}
