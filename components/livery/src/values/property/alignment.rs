use cssparser::Parser;

use super::*;
use crate::values::read::{attempt, keyword, named, whole};

keyword_value! {
    pub enum OverflowPosition {
        Safe => "safe",
        Unsafe => "unsafe",
    }
}

keyword_value! {
    pub enum SelfPosition {
        Auto => "auto",
        Normal => "normal",
        Stretch => "stretch",
        Baseline => "baseline",
        LastBaseline => "last baseline",
        Center => "center",
        Start => "start",
        End => "end",
        SelfStart => "self-start",
        SelfEnd => "self-end",
        FlowStart => "flow-start",
        FlowEnd => "flow-end",
        FlexStart => "flex-start",
        FlexEnd => "flex-end",
        Left => "left",
        Right => "right",
        AnchorCenter => "anchor-center",
    }
}

keyword_value! {
    pub enum ContentPosition {
        Normal => "normal",
        Stretch => "stretch",
        Baseline => "baseline",
        LastBaseline => "last baseline",
        SpaceBetween => "space-between",
        SpaceAround => "space-around",
        SpaceEvenly => "space-evenly",
        Center => "center",
        Start => "start",
        End => "end",
        FlowStart => "flow-start",
        FlowEnd => "flow-end",
        FlexStart => "flex-start",
        FlexEnd => "flex-end",
        Left => "left",
        Right => "right",
    }
}

fn baseline(parser: &mut Parser<'_>) -> Option<bool> {
    attempt(parser, |parser| {
        let last = named(parser, &[("first", false), ("last", true)]);
        parser.expect_ident_matching("baseline").ok()?;
        Some(last.unwrap_or(false))
    })
}

macro_rules! alignment {
    ($name:ident of $position:ident, without overflow: $($alone:ident)|+) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub struct $name {
            pub overflow: Option<OverflowPosition>,
            pub position: $position,
        }

        impl $name {
            pub const NORMAL: Self = Self::of($position::Normal);

            pub const fn of(position: $position) -> Self {
                Self {
                    overflow: None,
                    position,
                }
            }

            fn read_baseline(parser: &mut Parser<'_>) -> Option<Self> {
                baseline(parser).map(|last| {
                    Self::of(if last {
                        $position::LastBaseline
                    } else {
                        $position::Baseline
                    })
                })
            }

            fn read_position(
                parser: &mut Parser<'_>,
                refused: impl Fn($position) -> bool,
            ) -> Option<Self> {
                attempt(parser, |parser| {
                    let overflow = keyword::<OverflowPosition>(parser);
                    let position = keyword::<$position>(parser)?;
                    let known = !matches!(position, $position::Baseline | $position::LastBaseline);
                    let alone = matches!(position, $($position::$alone)|+);
                    (known && !refused(position) && !(alone && overflow.is_some()))
                        .then_some(Self { overflow, position })
                })
            }

            fn computed(self) -> Self {
                Self {
                    position: match self.position {
                        $position::FlexStart => $position::FlowStart,
                        $position::FlexEnd => $position::FlowEnd,
                        position => position,
                    },
                    ..self
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                match self.overflow {
                    Some(overflow) => write!(formatter, "{overflow} {}", self.position),
                    None => self.position.fmt(formatter),
                }
            }
        }
    };
}

alignment!(SelfAlignment of SelfPosition, without overflow: Auto | Stretch);
alignment!(
    ContentAlignment of ContentPosition,
    without overflow: Normal | Stretch | SpaceBetween | SpaceAround | SpaceEvenly
);

macro_rules! alignment_property {
    ($name:ident($value:ident), $expected:literal, |$parser:ident| $read:expr) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub struct $name(pub $value);

        impl $name {
            pub(crate) fn read($parser: &mut Parser<'_>) -> Option<Self> {
                $read.map(Self)
            }

            pub fn computed(self) -> Self {
                Self(self.0.computed())
            }
        }

        impl FromStr for $name {
            type Err = ParseError;

            fn from_str(input: &str) -> Result<Self, Self::Err> {
                whole(input, Self::read).ok_or(ParseError::expected($expected))
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(formatter)
            }
        }
    };
}

alignment_property!(AlignSelf(SelfAlignment), "a block-axis self-alignment", |parser| {
    SelfAlignment::read_baseline(parser).or_else(|| {
        SelfAlignment::read_position(parser, |position| {
            matches!(position, SelfPosition::Left | SelfPosition::Right)
        })
    })
});

alignment_property!(JustifySelf(SelfAlignment), "an inline-axis self-alignment", |parser| {
    SelfAlignment::read_baseline(parser)
        .or_else(|| SelfAlignment::read_position(parser, |_| false))
});

alignment_property!(AlignItems(SelfAlignment), "a block-axis default alignment", |parser| {
    SelfAlignment::read_baseline(parser).or_else(|| {
        SelfAlignment::read_position(parser, |position| {
            matches!(
                position,
                SelfPosition::Auto
                    | SelfPosition::AnchorCenter
                    | SelfPosition::Left
                    | SelfPosition::Right
            )
        })
    })
});

alignment_property!(AlignContent(ContentAlignment), "a block-axis content alignment", |parser| {
    ContentAlignment::read_baseline(parser).or_else(|| {
        ContentAlignment::read_position(parser, |position| {
            matches!(position, ContentPosition::Left | ContentPosition::Right)
        })
    })
});

alignment_property!(
    JustifyContent(ContentAlignment),
    "an inline-axis content alignment",
    |parser| ContentAlignment::read_position(parser, |_| false)
);

impl SelfAlignment {
    pub const AUTO: Self = Self::of(SelfPosition::Auto);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JustifyItems {
    Legacy(Option<SelfPosition>),
    Alignment(SelfAlignment),
}

impl JustifyItems {
    pub const LEGACY: Self = Self::Legacy(None);

    pub fn alignment(self) -> SelfAlignment {
        match self {
            Self::Legacy(position) => SelfAlignment::of(position.unwrap_or(SelfPosition::Normal)),
            Self::Alignment(alignment) => alignment,
        }
    }

    pub(crate) fn read(parser: &mut Parser<'_>) -> Option<Self> {
        if let Some(legacy) = attempt(parser, Self::read_legacy) {
            return Some(legacy);
        }
        SelfAlignment::read_baseline(parser)
            .or_else(|| {
                SelfAlignment::read_position(parser, |position| {
                    matches!(position, SelfPosition::Auto | SelfPosition::AnchorCenter)
                })
            })
            .map(Self::Alignment)
    }

    fn read_legacy(parser: &mut Parser<'_>) -> Option<Self> {
        const POSITIONS: [(&str, SelfPosition); 3] = [
            ("left", SelfPosition::Left),
            ("right", SelfPosition::Right),
            ("center", SelfPosition::Center),
        ];
        let before = named(parser, &POSITIONS);
        parser.expect_ident_matching("legacy").ok()?;
        Some(Self::Legacy(before.or_else(|| named(parser, &POSITIONS))))
    }

    pub fn computed(self, inherited: Option<Self>) -> Self {
        match (self, inherited) {
            (Self::Legacy(None), Some(inherited @ Self::Legacy(Some(_)))) => inherited,
            (Self::Legacy(None), _) => Self::Alignment(SelfAlignment::NORMAL),
            (Self::Legacy(Some(_)), _) => self,
            (Self::Alignment(alignment), _) => Self::Alignment(alignment.computed()),
        }
    }
}

impl FromStr for JustifyItems {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read).ok_or(ParseError::expected("an inline-axis default alignment"))
    }
}

impl fmt::Display for JustifyItems {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Legacy(None) => formatter.write_str("legacy"),
            Self::Legacy(Some(position)) => write!(formatter, "legacy {position}"),
            Self::Alignment(alignment) => alignment.fmt(formatter),
        }
    }
}
