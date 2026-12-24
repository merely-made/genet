use super::*;

const WIDTHS: RangeInclusive<f32> = 0.0..=f32::MAX;

keyword_value! {
    pub enum FontWidthKeyword {
        UltraCondensed => "ultra-condensed",
        ExtraCondensed => "extra-condensed",
        Condensed => "condensed",
        SemiCondensed => "semi-condensed",
        Normal => "normal",
        SemiExpanded => "semi-expanded",
        Expanded => "expanded",
        ExtraExpanded => "extra-expanded",
        UltraExpanded => "ultra-expanded",
    }
}

impl FontWidthKeyword {
    const ALL: [Self; 9] = [
        Self::UltraCondensed,
        Self::ExtraCondensed,
        Self::Condensed,
        Self::SemiCondensed,
        Self::Normal,
        Self::SemiExpanded,
        Self::Expanded,
        Self::ExtraExpanded,
        Self::UltraExpanded,
    ];

    const fn percent(self) -> f32 {
        match self {
            Self::UltraCondensed => 50.0,
            Self::ExtraCondensed => 62.5,
            Self::Condensed => 75.0,
            Self::SemiCondensed => 87.5,
            Self::Normal => 100.0,
            Self::SemiExpanded => 112.5,
            Self::Expanded => 125.0,
            Self::ExtraExpanded => 150.0,
            Self::UltraExpanded => 200.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FontWidth {
    Keyword(FontWidthKeyword),
    Percentage(Numeric),
}

impl FontWidth {
    pub const NORMAL: Self = Self::Keyword(FontWidthKeyword::Normal);

    pub(crate) fn read(parser: &mut Parser<'_>) -> Option<Self> {
        keyword(parser).map(Self::Keyword).or_else(|| {
            Numeric::read(parser, NumericKind::Percentage, &WIDTHS).map(Self::Percentage)
        })
    }

    fn percent(self) -> f32 {
        match self {
            Self::Keyword(keyword) => keyword.percent(),
            Self::Percentage(width) => width.computed(&WIDTHS).amount(),
        }
    }

    pub fn fraction(self) -> f32 {
        self.percent() / 100.0
    }

    pub fn keyword(self) -> Option<FontWidthKeyword> {
        FontWidthKeyword::ALL
            .into_iter()
            .find(|keyword| keyword.percent() == self.percent())
    }

    pub fn computed(self) -> Self {
        Self::Percentage(Numeric::percent(self.percent()))
    }
}

impl FromStr for FontWidth {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read)
            .ok_or_else(|| ParseError::expected("a font width keyword or percentage"))
    }
}

impl fmt::Display for FontWidth {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Keyword(keyword) => keyword.fmt(formatter),
            Self::Percentage(width) => width.fmt(formatter),
        }
    }
}

impl Interpolate for FontWidth {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        let percent = between(self.percent(), other.percent(), progress);
        Self::Percentage(Numeric::percent(percent.max(0.0)))
    }
}
