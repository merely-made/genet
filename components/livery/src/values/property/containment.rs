use cssparser::Parser;

use super::*;
use crate::values::read::{is_custom_ident, whole};

keyword_value! {
    pub enum ContentVisibility {
        Visible => "visible",
        Hidden => "hidden",
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Contain(u8);

impl Contain {
    const SIZE: u8 = 1 << 0;
    const INLINE_SIZE: u8 = 1 << 1;
    const LAYOUT: u8 = 1 << 2;
    const STYLE: u8 = 1 << 3;
    const PAINT: u8 = 1 << 4;

    pub const NONE: Self = Self(0);
    pub const CONTENT: Self = Self(Self::LAYOUT | Self::STYLE | Self::PAINT);
    pub const STRICT: Self = Self(Self::SIZE | Self::LAYOUT | Self::STYLE | Self::PAINT);

    pub const fn is_active(self) -> bool {
        self.0 != 0
    }

    pub const fn has_size(self) -> bool {
        self.0 & Self::SIZE != 0
    }

    pub const fn has_inline_size(self) -> bool {
        self.0 & Self::INLINE_SIZE != 0
    }

    pub const fn has_layout(self) -> bool {
        self.0 & Self::LAYOUT != 0
    }

    pub const fn has_style(self) -> bool {
        self.0 & Self::STYLE != 0
    }

    pub const fn has_paint(self) -> bool {
        self.0 & Self::PAINT != 0
    }
}

impl FromStr for Contain {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.trim();
        if input.eq_ignore_ascii_case("none") {
            return Ok(Self::NONE);
        }
        if input.eq_ignore_ascii_case("strict") {
            return Ok(Self::STRICT);
        }
        if input.eq_ignore_ascii_case("content") {
            return Ok(Self::CONTENT);
        }

        let mut flags = 0_u8;
        for keyword in input.split_ascii_whitespace() {
            let bit = if keyword.eq_ignore_ascii_case("size") {
                if flags & Self::INLINE_SIZE != 0 {
                    return Err(ParseError::expected("at most one of size and inline-size"));
                }
                Self::SIZE
            } else if keyword.eq_ignore_ascii_case("inline-size") {
                if flags & Self::SIZE != 0 {
                    return Err(ParseError::expected("at most one of size and inline-size"));
                }
                Self::INLINE_SIZE
            } else if keyword.eq_ignore_ascii_case("layout") {
                Self::LAYOUT
            } else if keyword.eq_ignore_ascii_case("style") {
                Self::STYLE
            } else if keyword.eq_ignore_ascii_case("paint") {
                Self::PAINT
            } else {
                return Err(ParseError::expected(
                    "none, strict, content, or containment keywords",
                ));
            };
            if flags & bit != 0 {
                return Err(ParseError::expected(
                    "each containment keyword at most once",
                ));
            }
            flags |= bit;
        }

        (flags != 0)
            .then_some(Self(flags))
            .ok_or_else(|| ParseError::expected("a contain value"))
    }
}

impl fmt::Display for Contain {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.is_active() {
            return formatter.write_str("none");
        }

        let mut first = true;
        for (bit, keyword) in [
            (Self::SIZE, "size"),
            (Self::INLINE_SIZE, "inline-size"),
            (Self::LAYOUT, "layout"),
            (Self::STYLE, "style"),
            (Self::PAINT, "paint"),
        ] {
            if self.0 & bit == 0 {
                continue;
            }
            if !first {
                formatter.write_str(" ")?;
            }
            formatter.write_str(keyword)?;
            first = false;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ContainIntrinsicLength {
    None,
    Length(Length),
}

impl ContainIntrinsicLength {
    pub const fn length(self) -> Option<Length> {
        match self {
            Self::None => None,
            Self::Length(length) => Some(length),
        }
    }
}

impl FromStr for ContainIntrinsicLength {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.trim();
        if input.eq_ignore_ascii_case("none") {
            return Ok(Self::None);
        }
        let length = input.parse::<Length>()?;
        (length.value >= 0.0)
            .then_some(Self::Length(length))
            .ok_or_else(|| ParseError::expected("a non-negative length"))
    }
}

impl fmt::Display for ContainIntrinsicLength {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::Length(length) => length.fmt(formatter),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ContainIntrinsicSize {
    None,
    Lengths { width: Length, height: Length },
}

impl ContainIntrinsicSize {
    pub const NONE: Self = Self::None;

    pub const fn physical_lengths(self) -> Option<(Length, Length)> {
        match self {
            Self::None => None,
            Self::Lengths { width, height } => Some((width, height)),
        }
    }
}

impl FromStr for ContainIntrinsicSize {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.trim();
        if input.eq_ignore_ascii_case("none") {
            return Ok(Self::None);
        }
        let values = input.split_ascii_whitespace().collect::<Vec<_>>();
        let (width, height) = match values.as_slice() {
            [width] => {
                let width = width.parse::<Length>()?;
                (width, width)
            },
            [width, height] => (width.parse::<Length>()?, height.parse::<Length>()?),
            _ => {
                return Err(ParseError::expected(
                    "none or one or two non-negative lengths",
                ));
            },
        };
        if width.value < 0.0 || height.value < 0.0 {
            return Err(ParseError::expected(
                "none or one or two non-negative lengths",
            ));
        }
        Ok(Self::Lengths { width, height })
    }
}

impl fmt::Display for ContainIntrinsicSize {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::Lengths { width, height } => {
                width.fmt(formatter)?;
                if height != width {
                    write!(formatter, " {height}")?;
                }
                Ok(())
            },
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ContainerName {
    None,
    Names(Vec<String>),
}

impl ContainerName {
    pub fn contains(&self, name: &str) -> bool {
        match self {
            Self::None => false,
            Self::Names(names) => names.iter().any(|candidate| candidate == name),
        }
    }

    pub fn names(&self) -> &[String] {
        match self {
            Self::None => &[],
            Self::Names(names) => names,
        }
    }

    pub(crate) fn read_name(parser: &mut Parser<'_>) -> Option<String> {
        let name = parser.expect_ident().ok()?;
        is_custom_ident(name, &["none", "and", "or", "not"]).then(|| name.to_string())
    }
}

impl FromStr for ContainerName {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.trim();
        if input.eq_ignore_ascii_case("none") {
            return Ok(Self::None);
        }
        let names = whole(input, |parser| {
            let mut names = Vec::new();
            while !parser.is_exhausted() {
                names.push(Self::read_name(parser)?);
            }
            Some(names)
        })
        .unwrap_or_default();
        (!names.is_empty())
            .then_some(Self::Names(names))
            .ok_or_else(|| ParseError::expected("none or one or more custom identifiers"))
    }
}

impl fmt::Display for ContainerName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::Names(names) => {
                for (index, name) in names.iter().enumerate() {
                    if index > 0 {
                        formatter.write_str(" ")?;
                    }
                    cssparser::serialize_identifier(name, formatter)?;
                }
                Ok(())
            },
        }
    }
}

keyword_value! {
    pub enum Direction {
        Ltr => "ltr",
        Rtl => "rtl",
    }
}

keyword_value! {
    pub enum WritingMode {
        HorizontalTb => "horizontal-tb",
        VerticalRl => "vertical-rl",
        VerticalLr => "vertical-lr",
        SidewaysRl => "sideways-rl",
        SidewaysLr => "sideways-lr",
    }
}

impl WritingMode {
    pub const fn is_vertical(self) -> bool {
        !matches!(self, Self::HorizontalTb)
    }
}

keyword_value! {
    /// Every keyword but `none` lets a form control look as it does by itself.
    pub enum Appearance {
        None => "none",
        Auto => "auto",
        SearchField => "searchfield",
        TextArea => "textarea",
        CheckBox => "checkbox",
        Radio => "radio",
        MenuList => "menulist",
        ListBox => "listbox",
        Meter => "meter",
        ProgressBar => "progress-bar",
        Button => "button",
        TextField => "textfield",
        MenuListButton => "menulist-button",
    }
}

keyword_value! {
    pub enum PointerEvents {
        Auto => "auto",
        None => "none",
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TouchAction(u8);

impl TouchAction {
    const AUTO_BIT: u8 = 1 << 0;
    const PAN_LEFT_BIT: u8 = 1 << 1;
    const PAN_RIGHT_BIT: u8 = 1 << 2;
    const PAN_UP_BIT: u8 = 1 << 3;
    const PAN_DOWN_BIT: u8 = 1 << 4;
    const PINCH_ZOOM_BIT: u8 = 1 << 5;
    const MANIPULATION_BIT: u8 = 1 << 6;

    pub const NONE: Self = Self(0);
    pub const AUTO: Self = Self(Self::AUTO_BIT);
    pub const MANIPULATION: Self = Self(Self::MANIPULATION_BIT);
    pub const PAN_X: Self = Self(Self::PAN_LEFT_BIT | Self::PAN_RIGHT_BIT);
    pub const PAN_Y: Self = Self(Self::PAN_UP_BIT | Self::PAN_DOWN_BIT);
    pub const PAN_LEFT: Self = Self(Self::PAN_LEFT_BIT);
    pub const PAN_RIGHT: Self = Self(Self::PAN_RIGHT_BIT);
    pub const PAN_UP: Self = Self(Self::PAN_UP_BIT);
    pub const PAN_DOWN: Self = Self(Self::PAN_DOWN_BIT);
    pub const PINCH_ZOOM: Self = Self(Self::PINCH_ZOOM_BIT);

    pub const fn allows_pan_left(self) -> bool {
        self.0 & (Self::AUTO_BIT | Self::MANIPULATION_BIT | Self::PAN_LEFT_BIT) != 0
    }

    pub const fn allows_pan_right(self) -> bool {
        self.0 & (Self::AUTO_BIT | Self::MANIPULATION_BIT | Self::PAN_RIGHT_BIT) != 0
    }

    pub const fn allows_pan_up(self) -> bool {
        self.0 & (Self::AUTO_BIT | Self::MANIPULATION_BIT | Self::PAN_UP_BIT) != 0
    }

    pub const fn allows_pan_down(self) -> bool {
        self.0 & (Self::AUTO_BIT | Self::MANIPULATION_BIT | Self::PAN_DOWN_BIT) != 0
    }

    pub const fn allows_pinch_zoom(self) -> bool {
        self.0 & (Self::AUTO_BIT | Self::MANIPULATION_BIT | Self::PINCH_ZOOM_BIT) != 0
    }
}

impl FromStr for TouchAction {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.trim();
        if input.eq_ignore_ascii_case("auto") {
            return Ok(Self::AUTO);
        }
        if input.eq_ignore_ascii_case("none") {
            return Ok(Self::NONE);
        }
        if input.eq_ignore_ascii_case("manipulation") {
            return Ok(Self::MANIPULATION);
        }

        let mut flags = 0_u8;
        let mut saw_x = false;
        let mut saw_y = false;
        let mut saw_pinch = false;
        for keyword in input.split_ascii_whitespace() {
            if keyword.eq_ignore_ascii_case("pan-x") {
                if saw_x {
                    return Err(ParseError::expected("at most one horizontal pan keyword"));
                }
                saw_x = true;
                flags |= Self::PAN_LEFT_BIT | Self::PAN_RIGHT_BIT;
            } else if keyword.eq_ignore_ascii_case("pan-left") {
                if saw_x {
                    return Err(ParseError::expected("at most one horizontal pan keyword"));
                }
                saw_x = true;
                flags |= Self::PAN_LEFT_BIT;
            } else if keyword.eq_ignore_ascii_case("pan-right") {
                if saw_x {
                    return Err(ParseError::expected("at most one horizontal pan keyword"));
                }
                saw_x = true;
                flags |= Self::PAN_RIGHT_BIT;
            } else if keyword.eq_ignore_ascii_case("pan-y") {
                if saw_y {
                    return Err(ParseError::expected("at most one vertical pan keyword"));
                }
                saw_y = true;
                flags |= Self::PAN_UP_BIT | Self::PAN_DOWN_BIT;
            } else if keyword.eq_ignore_ascii_case("pan-up") {
                if saw_y {
                    return Err(ParseError::expected("at most one vertical pan keyword"));
                }
                saw_y = true;
                flags |= Self::PAN_UP_BIT;
            } else if keyword.eq_ignore_ascii_case("pan-down") {
                if saw_y {
                    return Err(ParseError::expected("at most one vertical pan keyword"));
                }
                saw_y = true;
                flags |= Self::PAN_DOWN_BIT;
            } else if keyword.eq_ignore_ascii_case("pinch-zoom") {
                if saw_pinch {
                    return Err(ParseError::expected("pinch-zoom at most once"));
                }
                saw_pinch = true;
                flags |= Self::PINCH_ZOOM_BIT;
            } else {
                return Err(ParseError::expected(
                    "auto, none, manipulation, or pan/pinch-zoom touch-action keywords",
                ));
            }
        }

        (flags != 0)
            .then_some(Self(flags))
            .ok_or_else(|| ParseError::expected("a touch-action value"))
    }
}

impl fmt::Display for TouchAction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if *self == Self::NONE {
            return formatter.write_str("none");
        }
        if *self == Self::AUTO {
            return formatter.write_str("auto");
        }
        if *self == Self::MANIPULATION {
            return formatter.write_str("manipulation");
        }

        let mut first = true;
        let x_bits = self.0 & (Self::PAN_LEFT_BIT | Self::PAN_RIGHT_BIT);
        if x_bits != 0 {
            let token = match x_bits {
                b if b == (Self::PAN_LEFT_BIT | Self::PAN_RIGHT_BIT) => "pan-x",
                Self::PAN_LEFT_BIT => "pan-left",
                _ => "pan-right",
            };
            formatter.write_str(token)?;
            first = false;
        }
        let y_bits = self.0 & (Self::PAN_UP_BIT | Self::PAN_DOWN_BIT);
        if y_bits != 0 {
            if !first {
                formatter.write_str(" ")?;
            }
            let token = match y_bits {
                b if b == (Self::PAN_UP_BIT | Self::PAN_DOWN_BIT) => "pan-y",
                Self::PAN_UP_BIT => "pan-up",
                _ => "pan-down",
            };
            formatter.write_str(token)?;
            first = false;
        }
        if self.0 & Self::PINCH_ZOOM_BIT != 0 {
            if !first {
                formatter.write_str(" ")?;
            }
            formatter.write_str("pinch-zoom")?;
        }
        Ok(())
    }
}

keyword_value! {
    pub enum Visibility {
        Visible => "visible",
        Hidden => "hidden",
        Collapse => "collapse",
    }
}

keyword_value! {
    pub enum TextAlign {
        Start => "start",
        End => "end",
        Left => "left",
        Right => "right",
        Center => "center",
        Justify => "justify",
        JustifyAll => "justify-all",
    }
}

keyword_value! {
    pub enum TextAlignLast {
        Auto => "auto",
        Start => "start",
        End => "end",
        Left => "left",
        Right => "right",
        Center => "center",
        Justify => "justify",
    }
}

keyword_value! {
    pub enum TextJustify {
        Auto => "auto",
        None => "none",
        InterWord => "inter-word",
        InterCharacter => "inter-character",
        Distribute => "distribute",
    }
}

keyword_value! {
    pub enum OverflowWrap {
        Normal => "normal",
        BreakWord => "break-word",
        Anywhere => "anywhere",
    }
}

keyword_value! {
    pub enum WordBreak {
        Normal => "normal",
        KeepAll => "keep-all",
        KeepHangul => "keep-hangul",
        BreakAll => "break-all",
        BreakWord => "break-word",
        Manual => "manual",
        AutoPhrase => "auto-phrase",
    }
}

keyword_value! {
    pub enum LineBreak {
        Auto => "auto",
        Loose => "loose",
        Normal => "normal",
        Strict => "strict",
        Anywhere => "anywhere",
    }
}

keyword_value! {
    pub enum Hyphens {
        None => "none",
        Manual => "manual",
        Auto => "auto",
    }
}

keyword_value! {
    pub enum TextTransformCase {
        None => "none",
        Capitalize => "capitalize",
        Uppercase => "uppercase",
        Lowercase => "lowercase",
        MathAuto => "math-auto",
    }
}
