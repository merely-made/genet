use cssparser::serialize_string;

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FontFeatureSetting {
    pub tag: [u8; 4],
    pub value: u16,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FontFeatureSettings {
    Normal,
    Settings(Box<[FontFeatureSetting]>),
}

impl FontFeatureSettings {
    pub fn settings(&self) -> &[FontFeatureSetting] {
        match self {
            Self::Normal => &[],
            Self::Settings(settings) => settings,
        }
    }

    pub fn computed(self) -> Self {
        match self {
            Self::Normal => Self::Normal,
            Self::Settings(settings) => {
                Self::Settings(last_of_each_tag(&settings, |setting| setting.tag))
            },
        }
    }
}

impl FromStr for FontFeatureSettings {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        Ok(
            tagged_list(input, feature_value)?.map_or(Self::Normal, |settings| {
                Self::Settings(
                    settings
                        .into_iter()
                        .map(|(tag, value)| FontFeatureSetting { tag, value })
                        .collect(),
                )
            }),
        )
    }
}

impl fmt::Display for FontFeatureSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_tagged(
            self.settings().iter().map(|setting| {
                let value = (setting.value != 1).then(|| setting.value.to_string());
                (setting.tag, value)
            }),
            formatter,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontVariationSetting {
    pub tag: [u8; 4],
    pub value: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FontVariationSettings {
    Normal,
    Settings(Box<[FontVariationSetting]>),
}

impl FontVariationSettings {
    pub fn settings(&self) -> &[FontVariationSetting] {
        match self {
            Self::Normal => &[],
            Self::Settings(settings) => settings,
        }
    }

    pub fn computed(self) -> Self {
        match self {
            Self::Normal => Self::Normal,
            Self::Settings(settings) => {
                Self::Settings(last_of_each_tag(&settings, |setting| setting.tag))
            },
        }
    }
}

impl Interpolate for FontVariationSettings {
    fn interpolate_value(&self, other: &Self, progress: f32) -> Self {
        let (from, to) = (self.clone().computed(), other.clone().computed());
        let same_axes = from.settings().len() == to.settings().len()
            && from
                .settings()
                .iter()
                .zip(to.settings())
                .all(|(from, to)| from.tag == to.tag);
        if !same_axes {
            return if progress < 0.5 { from } else { to };
        }
        if from == Self::Normal {
            return from;
        }
        Self::Settings(
            from.settings()
                .iter()
                .zip(to.settings())
                .map(|(from, to)| FontVariationSetting {
                    tag: from.tag,
                    value: between(from.value, to.value, progress),
                })
                .collect(),
        )
    }
}

impl FromStr for FontVariationSettings {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        Ok(
            tagged_list(input, axis_value)?.map_or(Self::Normal, |settings| {
                Self::Settings(
                    settings
                        .into_iter()
                        .map(|(tag, value)| FontVariationSetting { tag, value })
                        .collect(),
                )
            }),
        )
    }
}

impl fmt::Display for FontVariationSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_tagged(
            self.settings()
                .iter()
                .map(|setting| (setting.tag, Some(format_number(setting.value)))),
            formatter,
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FontLanguageOverride {
    Normal,
    System(Box<str>),
}

impl FontLanguageOverride {
    pub fn system(&self) -> Option<&str> {
        match self {
            Self::Normal => None,
            Self::System(tag) => Some(tag),
        }
    }
}

impl FromStr for FontLanguageOverride {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        const EXPECTED: ParseError =
            ParseError::expected("normal or an OpenType language system tag");
        let mut parser = Parser::new(input);
        if is_normal(&mut parser) {
            return Ok(Self::Normal);
        }
        let tag = parser.expect_string_cloned().map_err(|_| EXPECTED)?;
        let padded = (1..=4).contains(&tag.len()) && tag.bytes().all(is_tag_byte);
        let tag = tag.trim_end_matches(' ');
        if padded && !tag.is_empty() && parser.is_exhausted() {
            Ok(Self::System(tag.into()))
        } else {
            Err(EXPECTED)
        }
    }
}

impl fmt::Display for FontLanguageOverride {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Normal => formatter.write_str("normal"),
            Self::System(tag) => serialize_string(tag, formatter),
        }
    }
}

fn is_normal(parser: &mut Parser<'_>) -> bool {
    parser
        .try_parse(|parser| {
            parser.expect_ident_matching("normal")?;
            parser.expect_exhausted()
        })
        .is_ok()
}

fn is_tag_byte(byte: u8) -> bool {
    (b' '..=b'~').contains(&byte)
}

fn tagged_list<T>(
    input: &str,
    read: impl Fn(&mut Parser<'_>) -> Option<T>,
) -> Result<Option<Vec<([u8; 4], T)>>, ParseError> {
    let mut parser = Parser::new(input);
    if is_normal(&mut parser) {
        return Ok(None);
    }
    parser
        .parse_comma_separated(|parser| {
            let tag = <[u8; 4]>::try_from(parser.expect_string()?.as_bytes())
                .ok()
                .filter(|tag| tag.iter().copied().all(is_tag_byte));
            tag.and_then(|tag| Some((tag, read(parser)?)))
                .ok_or_else(cssparser::ParseError::<()>::unexpected_token)
        })
        .map(Some)
        .map_err(|_| ParseError::expected("normal or a list of four-character tags with values"))
}

fn feature_value(parser: &mut Parser<'_>) -> Option<u16> {
    const LARGEST: f32 = u16::MAX as f32;
    if parser.is_exhausted() {
        return Some(1);
    }
    for (keyword, value) in [("on", 1), ("off", 0)] {
        if parser
            .try_parse(|parser| parser.expect_ident_matching(keyword))
            .is_ok()
        {
            return Some(value);
        }
    }
    if let Ok(value) = parser.try_parse(|parser| parser.expect_integer()) {
        return u32::try_from(value)
            .ok()
            .map(|value| u16::try_from(value).unwrap_or(u16::MAX));
    }
    parser.skip_whitespace();
    let start = parser.state();
    parser.expect_function().ok()?;
    parser.reset(&start);
    let value = Numeric::read(parser, NumericKind::Number, &(0.0..=LARGEST))?.value();
    Some(value.round().clamp(0.0, LARGEST) as u16)
}

fn axis_value(parser: &mut Parser<'_>) -> Option<f32> {
    let value = Numeric::read(parser, NumericKind::Number, &(f32::MIN..=f32::MAX))?.value();
    Some(if value.is_finite() { value } else { 0.0 })
}

fn last_of_each_tag<T: Copy>(settings: &[T], tag: impl Fn(&T) -> [u8; 4]) -> Box<[T]> {
    let mut kept = settings
        .iter()
        .enumerate()
        .filter(|(index, setting)| {
            !settings[index + 1..]
                .iter()
                .any(|later| tag(later) == tag(setting))
        })
        .map(|(_, setting)| *setting)
        .collect::<Box<[_]>>();
    kept.sort_by_key(tag);
    kept
}

fn write_tagged(
    settings: impl Iterator<Item = ([u8; 4], Option<String>)>,
    formatter: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    let mut written = false;
    for (tag, value) in settings {
        if written {
            formatter.write_str(", ")?;
        }
        written = true;
        serialize_string(str::from_utf8(&tag).unwrap_or_default(), formatter)?;
        if let Some(value) = value {
            write!(formatter, " {value}")?;
        }
    }
    if written {
        Ok(())
    } else {
        formatter.write_str("normal")
    }
}
