use std::sync::Arc;
use std::{fmt, str::FromStr};

use cssparser::Parser;

use super::read::{attempt, take, whole};
use super::{
    ComputedColor, Gradient, GradientColor, Numeric, NumericKind, ParseError,
    RelativeLengthEnvironment, ResolveViewport,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Image<C = ComputedColor> {
    None,
    Url(Box<str>),
    Gradient(Arc<Gradient<C>>),
    Set(Arc<[ImageOption<C>]>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImageOption<C = ComputedColor> {
    pub image: Image<C>,
    pub resolution: Numeric,
    pub kind: Option<Box<str>>,
}

const DECODED_TYPES: [&str; 10] = [
    "image/apng",
    "image/bmp",
    "image/gif",
    "image/jpeg",
    "image/jpg",
    "image/png",
    "image/vnd.microsoft.icon",
    "image/webp",
    "image/x-icon",
    "image/x-png",
];

impl<C> ImageOption<C> {
    fn is_usable(&self) -> bool {
        self.resolution.value() > 0.0
            && self.kind.as_deref().is_none_or(|kind| {
                let kind = kind.split(';').next().unwrap_or_default().trim();
                DECODED_TYPES
                    .iter()
                    .any(|decoded| decoded.eq_ignore_ascii_case(kind))
            })
    }
}

impl<C> Image<C> {
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    pub fn chosen(&self, dots_per_pixel: f32) -> (&Self, f32) {
        let Self::Set(options) = self else {
            return (self, 1.0);
        };
        let mut best: Option<(&Self, f32)> = None;
        for option in options.iter().filter(|option| option.is_usable()) {
            let offered = option.resolution.value();
            let better = best.is_none_or(|(_, held)| {
                if held < dots_per_pixel {
                    offered > held
                } else {
                    offered >= dots_per_pixel && offered < held
                }
            });
            if better {
                best = Some((&option.image, offered));
            }
        }
        best.unwrap_or((&Self::None, 1.0))
    }

    pub fn urls(&self) -> Box<dyn Iterator<Item = &str> + '_> {
        match self {
            Self::None | Self::Gradient(_) => Box::new(std::iter::empty()),
            Self::Url(url) => Box::new(std::iter::once(url.as_ref())),
            Self::Set(options) => Box::new(options.iter().flat_map(|option| option.image.urls())),
        }
    }

    pub fn colors(&self) -> Box<dyn Iterator<Item = &C> + '_> {
        match self {
            Self::None | Self::Url(_) => Box::new(std::iter::empty()),
            Self::Gradient(gradient) => Box::new(gradient.colors()),
            Self::Set(options) => Box::new(options.iter().flat_map(|option| option.image.colors())),
        }
    }
}

impl<C: Clone> Image<C> {
    pub fn change_colors(&mut self, change: &mut dyn FnMut(&mut C)) {
        match self {
            Self::None | Self::Url(_) => {},
            Self::Gradient(gradient) => {
                Arc::make_mut(gradient).colors_mut().for_each(change);
            },
            Self::Set(options) => {
                for option in Arc::make_mut(options) {
                    option.image.change_colors(change);
                }
            },
        }
    }

    pub fn map_urls(&mut self, map: &dyn Fn(&str) -> String) {
        match self {
            Self::Url(url) if !url.is_empty() => *url = map(url).into_boxed_str(),
            Self::Set(options) => {
                for option in Arc::make_mut(options) {
                    option.image.map_urls(map);
                }
            },
            Self::None | Self::Url(_) | Self::Gradient(_) => {},
        }
    }
}

fn read_url(parser: &mut Parser<'_>) -> Option<Box<str>> {
    Some(parser.expect_url().ok()?.trim().into())
}

impl<C: GradientColor> Image<C> {
    pub(crate) fn read(parser: &mut Parser<'_>) -> Option<Self> {
        if let Some(url) = attempt(parser, read_url) {
            return Some(Self::Url(url));
        }
        if let Some(gradient) = attempt(parser, Gradient::read) {
            return Some(Self::Gradient(Arc::new(gradient)));
        }
        let name = parser.expect_function().ok()?;
        if !["image-set", "-webkit-image-set"]
            .iter()
            .any(|known| known.eq_ignore_ascii_case(name))
        {
            return None;
        }
        parser
            .parse_nested_block(|block| {
                block.parse_comma_separated(|option| {
                    ImageOption::read(option).ok_or_else(|| cssparser::ParseError::<()>::custom(()))
                })
            })
            .ok()
            .map(|options| Self::Set(options.into()))
    }

    pub(crate) fn read_layer(parser: &mut Parser<'_>) -> Option<Self> {
        attempt(parser, |parser| parser.expect_ident_matching("none").ok())
            .map(|()| Self::None)
            .or_else(|| Self::read(parser))
    }
}

impl<C: GradientColor> ImageOption<C> {
    fn read(parser: &mut Parser<'_>) -> Option<Self> {
        let named = attempt(parser, |parser| {
            Some(parser.expect_string().ok()?.as_ref().into())
        });
        let image = match named {
            Some(url) => Image::Url(url),
            None => Image::read(parser).filter(|image| !matches!(image, Image::Set(_)))?,
        };
        let (mut resolution, mut kind) = (None, None);
        let density = |parser: &mut Parser<'_>| {
            Numeric::read(parser, NumericKind::Resolution, &(0.0..=f32::INFINITY))
        };
        let told = |parser: &mut Parser<'_>| {
            parser.expect_function_matching("type").ok()?;
            parser
                .parse_nested_block(|block| {
                    let kind = block.expect_string()?.as_ref().into();
                    block.expect_exhausted()?;
                    Ok::<Box<str>, cssparser::ParseError<()>>(kind)
                })
                .ok()
        };
        while take(&mut resolution, parser, density) || take(&mut kind, parser, told) {}
        Some(Self {
            image,
            resolution: resolution.unwrap_or(Numeric::times(1.0)),
            kind,
        })
    }
}

impl<C: GradientColor> FromStr for Image<C> {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, Self::read_layer)
            .ok_or_else(|| ParseError::expected("none, url(), a gradient or image-set()"))
    }
}

fn write_string(formatter: &mut fmt::Formatter<'_>, text: &str) -> fmt::Result {
    cssparser::serialize_string(text, formatter)
}

impl<C: fmt::Display> fmt::Display for Image<C> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::Url(url) => {
                formatter.write_str("url(")?;
                write_string(formatter, url)?;
                formatter.write_str(")")
            },
            Self::Gradient(gradient) => gradient.fmt(formatter),
            Self::Set(options) => {
                formatter.write_str("image-set(")?;
                for (index, option) in options.iter().enumerate() {
                    if index > 0 {
                        formatter.write_str(", ")?;
                    }
                    write!(formatter, "{} {}", option.image, option.resolution)?;
                    if let Some(kind) = &option.kind {
                        formatter.write_str(" type(")?;
                        write_string(formatter, kind)?;
                        formatter.write_str(")")?;
                    }
                }
                formatter.write_str(")")
            },
        }
    }
}

impl<C: Clone> ResolveViewport for Image<C> {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        match self {
            Self::Gradient(gradient) => {
                Self::Gradient(Arc::new(gradient.resolve_relative_lengths(environment)))
            },
            Self::Set(options) => Self::Set(
                options
                    .iter()
                    .map(|option| ImageOption {
                        image: option.image.resolve_relative_lengths(environment),
                        resolution: option.resolution.computed(&(0.0..=f32::INFINITY)),
                        kind: option.kind.clone(),
                    })
                    .collect(),
            ),
            held => held.clone(),
        }
    }
}
