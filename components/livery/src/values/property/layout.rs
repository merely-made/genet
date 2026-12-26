use super::*;
use crate::values::{Integer, NumericKind};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GridAutoFlow {
    Row,
    Column,
    RowDense,
    ColumnDense,
}

impl FromStr for GridAutoFlow {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let (mut column, mut axis, mut dense) = (false, false, false);
        for word in input.split_ascii_whitespace() {
            let word = word.to_ascii_lowercase();
            match word.as_str() {
                "row" | "column" if !axis => (axis, column) = (true, word == "column"),
                "dense" if !dense => dense = true,
                _ => return Err(ParseError::expected("grid-auto-flow keywords")),
            }
        }
        match (axis || dense, column, dense) {
            (false, ..) => Err(ParseError::expected("grid-auto-flow keywords")),
            (true, false, false) => Ok(Self::Row),
            (true, true, false) => Ok(Self::Column),
            (true, false, true) => Ok(Self::RowDense),
            (true, true, true) => Ok(Self::ColumnDense),
        }
    }
}

impl fmt::Display for GridAutoFlow {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Row => "row",
            Self::Column => "column",
            Self::RowDense => "dense",
            Self::ColumnDense => "column dense",
        })
    }
}

keyword_value! {
    pub enum ListStylePosition {
        Inside => "inside",
        Outside => "outside",
    }
}

keyword_value! {
    pub enum Overflow {
        Visible => "visible",
        Hidden => "hidden",
        Clip => "clip",
        Scroll => "scroll",
        Auto => "auto",
    }
}

impl Overflow {
    pub(crate) fn computed_pair(axes: [Self; 2]) -> [Self; 2] {
        if !axes.into_iter().any(Self::scrolls) {
            return axes;
        }
        axes.map(|axis| match axis {
            Self::Visible => Self::Auto,
            axis => axis,
        })
    }

    pub fn scrolls(self) -> bool {
        !matches!(self, Self::Visible | Self::Clip)
    }
}

keyword_value! {
    pub enum Position {
        Static => "static",
        Relative => "relative",
        Absolute => "absolute",
        Sticky => "sticky",
        Fixed => "fixed",
    }
}

keyword_value! {
    pub enum TextWrapMode {
        Wrap => "wrap",
        Nowrap => "nowrap",
    }
}

keyword_value! {
    pub enum WhiteSpaceCollapse {
        Collapse => "collapse",
        Discard => "discard",
        Preserve => "preserve",
        PreserveBreaks => "preserve-breaks",
        PreserveSpaces => "preserve-spaces",
        BreakSpaces => "break-spaces",
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BorderWidth {
    Thin,
    Medium,
    Thick,
    Length(Length),
    Calc(LengthPercentage),
}

impl BorderWidth {
    pub(crate) fn length(self) -> Length {
        match self {
            Self::Thin => Length::px(1.0),
            Self::Medium => Length::px(3.0),
            Self::Thick => Length::px(5.0),
            Self::Length(length) => length,
            Self::Calc(value) => Length::px(value.to_px(16.0, 16.0, 0.0).max(0.0)),
        }
    }
}

impl FromStr for BorderWidth {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        match input.trim().to_ascii_lowercase().as_str() {
            "thin" => Ok(Self::Thin),
            "medium" => Ok(Self::Medium),
            "thick" => Ok(Self::Thick),
            _ => match input.parse::<LengthPercentage>()? {
                LengthPercentage::Zero => Ok(Self::Length(Length::ZERO)),
                LengthPercentage::Length(length) if length.value >= 0.0 => Ok(Self::Length(length)),
                value @ (LengthPercentage::Calc(_) | LengthPercentage::Math(_))
                    if !value.has_percentage() =>
                {
                    Ok(Self::Calc(value))
                },
                _ => Err(ParseError::expected("a width that is not negative")),
            },
        }
    }
}

impl fmt::Display for BorderWidth {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Thin => formatter.write_str("thin"),
            Self::Medium => formatter.write_str("medium"),
            Self::Thick => formatter.write_str("thick"),
            Self::Length(length) => length.fmt(formatter),
            Self::Calc(value) => value.fmt(formatter),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    Auto,
    None,
    MinContent,
    MaxContent,
    FitContent(LengthPercentage),
    Value(LengthPercentage),
}

fn not_negative(input: &str) -> Result<LengthPercentage, ParseError> {
    let value = input.parse::<LengthPercentage>()?;
    if value.is_negative() {
        return Err(ParseError::expected("a non-negative length or percentage"));
    }
    Ok(value)
}

impl FromStr for Size {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.trim();
        if input.eq_ignore_ascii_case("auto") {
            return Ok(Self::Auto);
        }
        if input.eq_ignore_ascii_case("none") {
            return Ok(Self::None);
        }
        if input.eq_ignore_ascii_case("min-content") {
            return Ok(Self::MinContent);
        }
        if input.eq_ignore_ascii_case("max-content") {
            return Ok(Self::MaxContent);
        }
        if input.len() > 13
            && input[..12].eq_ignore_ascii_case("fit-content(")
            && input.ends_with(')')
        {
            return not_negative(&input[12..input.len() - 1]).map(Self::FitContent);
        }
        not_negative(input).map(Self::Value)
    }
}

impl fmt::Display for Size {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::None => formatter.write_str("none"),
            Self::MinContent => formatter.write_str("min-content"),
            Self::MaxContent => formatter.write_str("max-content"),
            Self::FitContent(value) => write!(formatter, "fit-content({value})"),
            Self::Value(value) => value.fmt(formatter),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FlexBasis {
    Auto,
    Content,
    MinContent,
    MaxContent,
    FitContent,
    Value(LengthPercentage),
}

impl FlexBasis {
    pub fn resolve_font_relative(self, em: f32, rem: f32) -> Self {
        match self {
            Self::Value(value) => {
                Self::Value(value.resolve_font_relative(em, rem).not_negative())
            },
            keyword => keyword,
        }
    }

    pub fn resolve_relative(self, environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::Value(value) => Self::Value(value.resolve_relative(environment).not_negative()),
            keyword => keyword,
        }
    }

    pub fn computed_value(self) -> Self {
        let Self::Value(LengthPercentage::Calc(calc)) = self else {
            return self;
        };
        if calc.px == 0.0
            && calc.em == 0.0
            && calc.rem == 0.0
            && calc.to_string() == format!("calc({}%)", format_number(calc.percentage * 100.0))
        {
            return Self::Value(LengthPercentage::Percentage(calc.percentage));
        }
        self
    }
}

impl FromStr for FlexBasis {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.trim();
        let keyword = if input.eq_ignore_ascii_case("auto") {
            Some(Self::Auto)
        } else if input.eq_ignore_ascii_case("content") {
            Some(Self::Content)
        } else if input.eq_ignore_ascii_case("min-content") {
            Some(Self::MinContent)
        } else if input.eq_ignore_ascii_case("max-content") {
            Some(Self::MaxContent)
        } else if input.eq_ignore_ascii_case("fit-content") {
            Some(Self::FitContent)
        } else {
            None
        };
        if let Some(keyword) = keyword {
            return Ok(keyword);
        }

        let value = input.parse::<LengthPercentage>()?;
        if value.is_negative() {
            return Err(ParseError::expected("a non-negative flex basis"));
        }
        Ok(Self::Value(value))
    }
}

impl fmt::Display for FlexBasis {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::Content => formatter.write_str("content"),
            Self::MinContent => formatter.write_str("min-content"),
            Self::MaxContent => formatter.write_str("max-content"),
            Self::FitContent => formatter.write_str("fit-content"),
            Self::Value(value) => value.fmt(formatter),
        }
    }
}

macro_rules! auto_length_percentage {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub enum $name {
            Auto,
            Value(LengthPercentage),
        }

        impl FromStr for $name {
            type Err = ParseError;

            fn from_str(input: &str) -> Result<Self, Self::Err> {
                if input.trim().eq_ignore_ascii_case("auto") {
                    Ok(Self::Auto)
                } else {
                    input.parse::<LengthPercentage>().map(Self::Value)
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                match self {
                    Self::Auto => formatter.write_str("auto"),
                    Self::Value(value) => value.fmt(formatter),
                }
            }
        }
    };
}

auto_length_percentage!(Inset);
auto_length_percentage!(Margin);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radius(pub LengthPercentage);

impl Radius {
    pub const ZERO: Self = Self(LengthPercentage::ZERO);
}

impl FromStr for Radius {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let value = input.parse::<LengthPercentage>()?;
        if value.is_negative() {
            return Err(ParseError::expected("a non-negative border radius"));
        }
        Ok(Self(value))
    }
}

impl fmt::Display for Radius {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gap {
    Normal,
    Length(LengthPercentage),
}

impl Gap {
    pub const ZERO: Self = Self::Length(LengthPercentage::ZERO);
}

impl FromStr for Gap {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if input.trim().eq_ignore_ascii_case("normal") {
            return Ok(Self::Normal);
        }
        let value = input.parse::<LengthPercentage>()?;
        if value.is_negative() {
            return Err(ParseError::expected("a non-negative gap"));
        }
        Ok(Self::Length(value))
    }
}

impl fmt::Display for Gap {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Normal => formatter.write_str("normal"),
            Self::Length(value) => value.fmt(formatter),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableBorderSpacing {
    pub horizontal: Length,
    pub vertical: Length,
}

impl TableBorderSpacing {
    pub const ZERO: Self = Self {
        horizontal: Length::ZERO,
        vertical: Length::ZERO,
    };
}

impl FromStr for TableBorderSpacing {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let values = input.split_ascii_whitespace().collect::<Vec<_>>();
        let (horizontal, vertical) = match values.as_slice() {
            [horizontal] => {
                let horizontal = horizontal.parse::<Length>()?;
                (horizontal, horizontal)
            },
            [horizontal, vertical] => (horizontal.parse::<Length>()?, vertical.parse::<Length>()?),
            _ => return Err(ParseError::expected("one or two non-negative lengths")),
        };
        if horizontal.value < 0.0 || vertical.value < 0.0 {
            return Err(ParseError::expected("one or two non-negative lengths"));
        }
        Ok(Self {
            horizontal,
            vertical,
        })
    }
}

impl fmt::Display for TableBorderSpacing {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.horizontal.fmt(formatter)?;
        if self.vertical != self.horizontal {
            write!(formatter, " {}", self.vertical)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlexFactor(f32);

impl FlexFactor {
    pub const ZERO: Self = Self(0.0);
    pub const ONE: Self = Self(1.0);

    pub(crate) fn new(value: f32) -> Self {
        Self(value.max(0.0))
    }

    pub const fn value(self) -> f32 {
        self.0
    }
}

impl FromStr for FlexFactor {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        input
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite() && *value >= 0.0)
            .map(Self)
            .ok_or_else(|| ParseError::expected("a non-negative flex factor"))
    }
}

impl fmt::Display for FlexFactor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&format_number(self.0))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Order(i32);

impl Order {
    pub const ZERO: Self = Self(0);

    pub(crate) const fn new(value: i32) -> Self {
        Self(value)
    }

    pub const fn value(self) -> i32 {
        self.0
    }
}

impl FromStr for Order {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        input
            .trim()
            .parse::<i32>()
            .map(Self)
            .map_err(|_| ParseError::expected("an integer order"))
    }
}

impl fmt::Display for Order {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spacing {
    Normal,
    Length(LengthPercentage),
}

impl Spacing {
    pub(crate) fn amount(self) -> LengthPercentage {
        match self {
            Self::Normal => LengthPercentage::ZERO,
            Self::Length(amount) => amount,
        }
    }

    pub fn is_zero(self) -> bool {
        self.amount().is_zero_length()
    }
}

impl FromStr for Spacing {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if input.trim().eq_ignore_ascii_case("normal") {
            Ok(Self::Normal)
        } else {
            input
                .parse::<LengthPercentage>()
                .map(Self::Length)
                .map_err(|_| ParseError::expected("normal or a length"))
        }
    }
}

impl fmt::Display for Spacing {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Normal => formatter.write_str("normal"),
            Self::Length(length) => length.fmt(formatter),
        }
    }
}

pub type TextDecorationColor = crate::values::Color;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Padding(pub LengthPercentage);

impl Padding {
    pub const ZERO: Self = Self(LengthPercentage::ZERO);
}

impl FromStr for Padding {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let value = input.parse::<LengthPercentage>()?;
        if value.is_negative() {
            return Err(ParseError::expected("a non-negative padding"));
        }
        Ok(Self(value))
    }
}

impl fmt::Display for Padding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TextDecorationLine(u8);

impl TextDecorationLine {
    pub const NONE: Self = Self(0);
    const UNDERLINE: u8 = 1 << 0;
    const OVERLINE: u8 = 1 << 1;
    const LINE_THROUGH: u8 = 1 << 2;
    const BLINK: u8 = 1 << 3;

    pub const fn contains_underline(self) -> bool {
        self.0 & Self::UNDERLINE != 0
    }
}

impl FromStr for TextDecorationLine {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.trim();
        if input.eq_ignore_ascii_case("none") {
            return Ok(Self::NONE);
        }
        let mut flags = 0;
        for keyword in input.split_ascii_whitespace() {
            let flag = match keyword.to_ascii_lowercase().as_str() {
                "underline" => Self::UNDERLINE,
                "overline" => Self::OVERLINE,
                "line-through" => Self::LINE_THROUGH,
                "blink" => Self::BLINK,
                _ => return Err(ParseError::expected("text-decoration-line keywords")),
            };
            if flags & flag != 0 {
                return Err(ParseError::expected("unique text-decoration-line keywords"));
            }
            flags |= flag;
        }
        if flags == 0 {
            return Err(ParseError::expected("text-decoration-line keywords"));
        }
        Ok(Self(flags))
    }
}

impl fmt::Display for TextDecorationLine {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if *self == Self::NONE {
            return formatter.write_str("none");
        }
        let mut first = true;
        for (flag, name) in [
            (Self::UNDERLINE, "underline"),
            (Self::OVERLINE, "overline"),
            (Self::LINE_THROUGH, "line-through"),
            (Self::BLINK, "blink"),
        ] {
            if self.0 & flag == 0 {
                continue;
            }
            if !first {
                formatter.write_str(" ")?;
            }
            formatter.write_str(name)?;
            first = false;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ZIndex {
    Auto,
    Integer(i32),
    Deferred(MathLengthPercentage),
}

impl ZIndex {
    pub(in crate::values) fn resolve_math(self, environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::Deferred(math) => {
                let resolved = math.resolve_relative(environment);
                resolved.absolute().map_or(Self::Deferred(resolved), |value| {
                    Self::Integer(Integer::Math(value).value())
                })
            },
            value => value,
        }
    }
}

impl FromStr for ZIndex {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if input.trim().eq_ignore_ascii_case("auto") {
            return Ok(Self::Auto);
        }
        if let Some(integer) = input.trim().parse::<i32>().ok().or_else(|| {
            input
                .contains('(')
                .then(|| crate::values::calc::used_constant(input, NumericKind::Number))
                .flatten()
                .map(|value| Integer::Math(value).value())
        }) {
            return Ok(Self::Integer(integer));
        }
        input
            .contains('(')
            .then(|| crate::values::calc::parse_number_math(input).ok())
            .flatten()
            .map(Self::Deferred)
            .ok_or_else(|| ParseError::expected("auto or an integer"))
    }
}

impl fmt::Display for ZIndex {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::Integer(value) => value.fmt(formatter),
            Self::Deferred(math) => math.fmt(formatter),
        }
    }
}
