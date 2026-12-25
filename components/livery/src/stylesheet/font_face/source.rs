use std::fmt;

use cssparser::{ParseError, Parser, Token, serialize_string};

use crate::css_source::split_top_level;
use crate::values::single_family_name;

const FORMATS: [&str; 5] = ["collection", "opentype", "truetype", "woff", "woff2"];

const VARIATION_FORMATS: [&str; 4] = [
    "opentype-variations",
    "truetype-variations",
    "woff-variations",
    "woff2-variations",
];

const TECHNOLOGIES: [&str; 8] = [
    "color-cbdt",
    "color-colrv0",
    "color-colrv1",
    "color-sbix",
    "features-aat",
    "features-opentype",
    "palettes",
    "variations",
];

pub(crate) fn is_font_format(name: &str) -> bool {
    FORMATS.iter().any(|format| name.eq_ignore_ascii_case(format))
}

pub(crate) fn is_font_technology(name: &str) -> bool {
    TECHNOLOGIES
        .iter()
        .any(|technology| name.eq_ignore_ascii_case(technology))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FaceSource {
    Local(Box<str>),
    Url {
        url: Box<str>,
        hints: FaceSourceHints,
    },
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FaceSourceHints {
    format: Option<Box<str>>,
    technologies: Box<[&'static str]>,
}

impl FaceSource {
    pub fn url(&self) -> Option<&str> {
        match self {
            Self::Url { url, .. } => Some(url.trim()).filter(|url| !url.is_empty()),
            Self::Local(_) => None,
        }
    }

    pub(super) fn remapped(&self, remap: &mut impl FnMut(&str) -> String) -> Self {
        match self {
            Self::Local(_) => self.clone(),
            Self::Url { url, hints } => Self::Url {
                url: if url.trim().is_empty() {
                    url.clone()
                } else {
                    remap(url.trim()).into_boxed_str()
                },
                hints: hints.clone(),
            },
        }
    }

    fn parse(component: &str) -> Option<Self> {
        let mut parser = Parser::new(component);
        let source = if opens(&mut parser, "local") {
            let name = parser
                .parse_nested_block(|arguments| {
                    let start = arguments.position();
                    while arguments.next().is_ok() {}
                    single_family_name(arguments.slice_from(start))
                        .ok_or_else(ParseError::<()>::unexpected_token)
                })
                .ok()?;
            Self::Local(name.into_boxed_str())
        } else {
            Self::Url {
                url: (&*parser.expect_url().ok()?).into(),
                hints: FaceSourceHints {
                    format: opens(&mut parser, "format")
                        .then(|| format(&mut parser))
                        .map_or(Some(None), |format| format.map(Some))?,
                    technologies: opens(&mut parser, "tech")
                        .then(|| technologies(&mut parser))
                        .map_or(Some(Box::default()), |technologies| technologies)?,
                },
            }
        };
        parser.is_exhausted().then_some(source)
    }
}

impl fmt::Display for FaceSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (function, name) = match self {
            Self::Local(name) => ("local", name),
            Self::Url { url, .. } => ("url", url),
        };
        write!(formatter, "{function}(")?;
        serialize_string(name, formatter)?;
        formatter.write_str(")")?;
        let Self::Url { hints, .. } = self else {
            return Ok(());
        };
        if let Some(format) = &hints.format {
            write!(formatter, " format(\"{format}\")")?;
        }
        if !hints.technologies.is_empty() {
            write!(formatter, " tech({})", hints.technologies.join(", "))?;
        }
        Ok(())
    }
}

pub(super) fn sources(input: &str) -> Option<(Box<[FaceSource]>, String)> {
    let sources = split_top_level(input, ',')
        .into_iter()
        .filter_map(FaceSource::parse)
        .collect::<Box<[_]>>();
    let text = sources
        .iter()
        .map(FaceSource::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    (!sources.is_empty()).then_some((sources, text))
}

fn opens(parser: &mut Parser<'_>, function: &str) -> bool {
    parser
        .try_parse(|parser| parser.expect_function_matching(function))
        .is_ok()
}

fn format(parser: &mut Parser<'_>) -> Option<Box<str>> {
    parser
        .parse_nested_block(|arguments| {
            let (name, quoted) = match arguments.next()? {
                Token::QuotedString(name) => (name.to_ascii_lowercase(), true),
                Token::Ident(name) => (name.to_ascii_lowercase(), false),
                _ => return Err(ParseError::<()>::unexpected_token()),
            };
            let known =
                FORMATS.contains(&&*name) || (quoted && VARIATION_FORMATS.contains(&&*name));
            known
                .then(|| name.into())
                .ok_or_else(ParseError::unexpected_token)
        })
        .ok()
}

fn technologies(parser: &mut Parser<'_>) -> Option<Box<[&'static str]>> {
    parser
        .parse_nested_block(|arguments| {
            arguments.parse_comma_separated(|arguments| {
                let name = arguments.expect_ident()?;
                TECHNOLOGIES
                    .iter()
                    .find(|technology| technology.eq_ignore_ascii_case(name))
                    .copied()
                    .ok_or_else(ParseError::<()>::unexpected_token)
            })
        })
        .ok()
        .map(Vec::into_boxed_slice)
}
