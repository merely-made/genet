use cssparser::Token;

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct FontParts {
    pub style: FontStyle,
    pub caps: FontVariantCaps,
    pub weight: FontWeight,
    pub width: FontWidth,
    pub size: FontSize,
    pub line_height: LineHeight,
    pub family: FontFamily,
}

keyword_value! {
    pub enum SystemFont {
        Caption => "caption",
        Icon => "icon",
        Menu => "menu",
        MessageBox => "message-box",
        SmallCaption => "small-caption",
        StatusBar => "status-bar",
    }
}

impl FontParts {
    fn system(font: SystemFont) -> Self {
        Self {
            style: FontStyle::Normal,
            caps: FontVariantCaps::Normal,
            weight: FontWeight::Normal,
            width: FontWidth::NORMAL,
            size: match font {
                SystemFont::SmallCaption => FontSize::XSmall,
                _ => FontSize::Small,
            },
            line_height: LineHeight::Normal,
            family: FontFamily::SystemUi,
        }
    }

    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        let (mut style, mut caps, mut weight, mut width) = (None, None, None, None);
        for _ in 0..4 {
            let taken = named(parser, &[("normal", ())]).is_some()
                || take(&mut style, parser, FontStyle::read)
                || take(&mut caps, parser, |parser| {
                    named(parser, &[("small-caps", FontVariantCaps::SmallCaps)])
                })
                || take(&mut weight, parser, FontWeight::read)
                || take(&mut width, parser, |parser| {
                    keyword(parser).map(FontWidth::Keyword)
                });
            if !taken {
                break;
            }
        }
        let size = component(parser)?.parse().ok()?;
        let line_height = if parser.try_parse(|parser| parser.expect_delim('/')).is_ok() {
            component(parser)?.parse().ok()?
        } else {
            LineHeight::Normal
        };
        parser.skip_whitespace();
        let family = parser.position();
        while parser.next().is_ok() {}
        Some(Self {
            style: style.unwrap_or(FontStyle::Normal),
            caps: caps.unwrap_or(FontVariantCaps::Normal),
            weight: weight.unwrap_or(FontWeight::Normal),
            width: width.unwrap_or(FontWidth::NORMAL),
            size,
            line_height,
            family: parser.slice_from(family).parse().ok()?,
        })
    }

    pub fn serialize(&self) -> Option<String> {
        if !matches!(
            self.caps,
            FontVariantCaps::Normal | FontVariantCaps::SmallCaps
        ) {
            return None;
        }
        let mut words = [
            self.style.to_string(),
            self.caps.to_string(),
            self.weight.to_string(),
            self.width.keyword()?.to_string(),
        ]
        .into_iter()
        .filter(|word| word != "normal")
        .collect::<Vec<_>>();
        words.push(self.size.to_string());
        if self.line_height != LineHeight::Normal {
            words.push(format!("/ {}", self.line_height));
        }
        words.push(self.family.to_string());
        Some(words.join(" "))
    }
}

impl FromStr for FontParts {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, keyword)
            .map(Self::system)
            .or_else(|| whole(input, Self::read))
            .ok_or_else(|| ParseError::expected("a font size and family, or a system font"))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FontVariantParts {
    pub ligatures: FontVariantLigatures,
    pub caps: FontVariantCaps,
    pub alternates: FontVariantAlternates,
    pub numeric: FontVariantNumeric,
    pub east_asian: FontVariantEastAsian,
    pub position: FontVariantPosition,
}

impl FontVariantParts {
    pub const NORMAL: Self = Self {
        ligatures: FontVariantLigatures::NORMAL,
        caps: FontVariantCaps::Normal,
        alternates: FontVariantAlternates::Normal,
        numeric: FontVariantNumeric::NORMAL,
        east_asian: FontVariantEastAsian::NORMAL,
        position: FontVariantPosition::Normal,
    };
    const NONE: Self = Self {
        ligatures: FontVariantLigatures::None,
        ..Self::NORMAL
    };

    fn accept(&mut self, keyword: &str) -> bool {
        self.ligatures.accept(keyword)
            || accept(&mut self.caps, FontVariantCaps::Normal, keyword)
            || accept(&mut self.alternates, FontVariantAlternates::Normal, keyword)
            || self.numeric.accept(keyword)
            || self.east_asian.accept(keyword)
            || accept(&mut self.position, FontVariantPosition::Normal, keyword)
    }

    pub fn features(self) -> impl Iterator<Item = FontFeatureSetting> {
        self.ligatures
            .features()
            .chain(self.caps.features())
            .chain(self.alternates.features())
            .chain(self.numeric.features())
            .chain(self.east_asian.features())
            .chain(self.position.features())
    }

    pub fn serialize(&self) -> Option<String> {
        if self.ligatures == FontVariantLigatures::None {
            return (*self == Self::NONE).then(|| "none".to_owned());
        }
        Some(spelled(
            [
                self.ligatures.to_string(),
                self.caps.to_string(),
                self.alternates.to_string(),
                self.numeric.to_string(),
                self.east_asian.to_string(),
                self.position.to_string(),
            ],
            "normal",
        ))
    }
}

impl FromStr for FontVariantParts {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let alone = [("normal", Self::NORMAL), ("none", Self::NONE)];
        whole(input, |parser| {
            named(parser, &alone).or_else(|| {
                let mut parts = Self::NORMAL;
                while !parser.is_exhausted() {
                    let keyword = parser.expect_ident().ok()?;
                    parts.accept(keyword).then_some(())?;
                }
                (parts != Self::NORMAL).then_some(parts)
            })
        })
        .ok_or_else(|| ParseError::expected("normal, none, or one variant keyword of each kind"))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FontSynthesisParts {
    pub weight: FontSynthesis,
    pub style: FontSynthesisStyle,
    pub small_caps: FontSynthesis,
    pub position: FontSynthesis,
}

impl FontSynthesisParts {
    const NONE: Self = Self {
        weight: FontSynthesis::None,
        style: FontSynthesisStyle::None,
        small_caps: FontSynthesis::None,
        position: FontSynthesis::None,
    };

    fn accept(&mut self, keyword: &str) -> bool {
        fn allow<T: Copy + PartialEq>(slot: &mut T, none: T, value: T) -> bool {
            let first = *slot == none;
            *slot = value;
            first
        }
        const STYLE: FontSynthesisStyle = FontSynthesisStyle::None;
        const NONE: FontSynthesis = FontSynthesis::None;
        const AUTO: FontSynthesis = FontSynthesis::Auto;
        match keyword.to_ascii_lowercase().as_str() {
            "weight" => allow(&mut self.weight, NONE, AUTO),
            "style" => allow(&mut self.style, STYLE, FontSynthesisStyle::Auto),
            "oblique-only" => allow(&mut self.style, STYLE, FontSynthesisStyle::ObliqueOnly),
            "small-caps" => allow(&mut self.small_caps, NONE, AUTO),
            "position" => allow(&mut self.position, NONE, AUTO),
            _ => false,
        }
    }

    pub fn serialize(&self) -> String {
        let when = |allowed: FontSynthesis, name: &str| match allowed {
            FontSynthesis::Auto => name.to_owned(),
            FontSynthesis::None => "none".to_owned(),
        };
        let style = match self.style {
            FontSynthesisStyle::Auto => "style".to_owned(),
            style => style.to_string(),
        };
        spelled(
            [
                when(self.weight, "weight"),
                style,
                when(self.small_caps, "small-caps"),
                when(self.position, "position"),
            ],
            "none",
        )
    }
}

impl FromStr for FontSynthesisParts {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, |parser| {
            let mut parts = Self::NONE;
            if named(parser, &[("none", ())]).is_none() {
                while !parser.is_exhausted() {
                    let keyword = parser.expect_ident().ok()?;
                    parts.accept(keyword).then_some(())?;
                }
                (parts != Self::NONE).then_some(())?;
            }
            Some(parts)
        })
        .ok_or_else(|| ParseError::expected("none, or what a font may be synthesized for"))
    }
}

fn take<T>(
    slot: &mut Option<T>,
    parser: &mut Parser<'_>,
    read: impl FnOnce(&mut Parser<'_>) -> Option<T>,
) -> bool {
    if slot.is_some() {
        return false;
    }
    *slot = attempt(parser, read);
    slot.is_some()
}

fn accept<T: Copy + FromStr + PartialEq>(slot: &mut T, normal: T, keyword: &str) -> bool {
    match keyword.parse() {
        Ok(value) if *slot == normal && value != normal => {
            *slot = value;
            true
        },
        _ => false,
    }
}

fn component<'i>(parser: &mut Parser<'i>) -> Option<&'i str> {
    parser.skip_whitespace();
    let start = parser.position();
    let token = parser.next().ok()?.clone();
    if matches!(token, Token::Function(_)) {
        parser
            .parse_nested_block(|arguments| {
                while arguments.next().is_ok() {}
                Ok::<_, cssparser::ParseError<()>>(())
            })
            .ok()?;
    }
    Some(parser.slice_from(start))
}

fn spelled<const N: usize>(words: [String; N], initial: &str) -> String {
    let words = words
        .into_iter()
        .filter(|word| word != initial)
        .collect::<Vec<_>>();
    if words.is_empty() {
        initial.to_owned()
    } else {
        words.join(" ")
    }
}
