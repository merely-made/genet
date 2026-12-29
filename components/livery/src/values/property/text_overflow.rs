use std::sync::Arc;

use cssparser::{Parser, serialize_string};

use super::*;
use crate::values::read::{attempt, whole};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TextOverflowMark {
    Clip,
    Ellipsis,
    Text(Arc<str>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TextOverflow {
    End(TextOverflowMark),
    Edges(TextOverflowMark, TextOverflowMark),
}

impl TextOverflow {
    pub const CLIP: Self = Self::End(TextOverflowMark::Clip);

    pub fn markers(&self, starts_at_right: bool) -> [Option<&str>; 2] {
        match self {
            Self::End(mark) if starts_at_right => [mark.text(), None],
            Self::End(mark) => [None, mark.text()],
            Self::Edges(left, right) => [left.text(), right.text()],
        }
    }

    pub fn is_clip(&self) -> bool {
        matches!(
            self,
            Self::End(TextOverflowMark::Clip)
                | Self::Edges(TextOverflowMark::Clip, TextOverflowMark::Clip)
        )
    }
}

impl TextOverflowMark {
    fn text(&self) -> Option<&str> {
        match self {
            Self::Clip => None,
            Self::Ellipsis => Some("…"),
            Self::Text(text) => Some(text),
        }
    }

    fn parse(input: &mut Parser<'_>) -> Option<Self> {
        attempt(input, |input| {
            let name = input.expect_ident().ok()?;
            if name.eq_ignore_ascii_case("clip") {
                Some(Self::Clip)
            } else if name.eq_ignore_ascii_case("ellipsis") {
                Some(Self::Ellipsis)
            } else {
                None
            }
        })
        .or_else(|| {
            input
                .expect_string()
                .ok()
                .map(|text| Self::Text(Arc::from(text.as_ref())))
        })
    }
}

impl fmt::Display for TextOverflowMark {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Clip => formatter.write_str("clip"),
            Self::Ellipsis => formatter.write_str("ellipsis"),
            Self::Text(text) => serialize_string(text, formatter),
        }
    }
}

impl std::str::FromStr for TextOverflow {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, |parser| {
            let first = TextOverflowMark::parse(parser)?;
            if parser.is_exhausted() {
                return Some(Self::End(first));
            }
            Some(Self::Edges(first, TextOverflowMark::parse(parser)?))
        })
        .ok_or_else(|| ParseError::expected("text-overflow"))
    }
}

impl fmt::Display for TextOverflow {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::End(mark) => mark.fmt(formatter),
            Self::Edges(left, right) => write!(formatter, "{left} {right}"),
        }
    }
}
