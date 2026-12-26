mod marks;

use std::{fmt, str::FromStr};

use cssparser::{Parser, ToCss, Token};

use super::ParseError;
use marks::BY_LANGUAGE;

const ENGLISH: [&str; 4] = ["\u{201c}", "\u{201d}", "\u{2018}", "\u{2019}"];

/// A quotation mark that `content` asks for, or a step of the depth without one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Quote {
    Open,
    Close,
    NoOpen,
    NoClose,
}

impl Quote {
    pub(super) fn parse(keyword: &str) -> Option<Self> {
        [Self::Open, Self::Close, Self::NoOpen, Self::NoClose]
            .into_iter()
            .find(|quote| keyword.eq_ignore_ascii_case(quote.keyword()))
    }

    pub(super) const fn keyword(self) -> &'static str {
        match self {
            Self::Open => "open-quote",
            Self::Close => "close-quote",
            Self::NoOpen => "no-open-quote",
            Self::NoClose => "no-close-quote",
        }
    }

    /// Steps `depth`, and gives the mark for it. A closing mark that nothing opened isn't shown.
    pub fn step<'a>(
        self,
        depth: &mut usize,
        quotes: &'a Quotes,
        language: impl FnOnce() -> &'a str,
    ) -> &'a str {
        let closes = matches!(self, Self::Close | Self::NoClose);
        let level = if closes {
            let Some(outer) = depth.checked_sub(1) else {
                return "";
            };
            *depth = outer;
            outer
        } else {
            *depth += 1;
            *depth - 1
        };
        match self {
            Self::Open | Self::Close => quotes.mark(level, closes, language),
            Self::NoOpen | Self::NoClose => "",
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum Quotes {
    #[default]
    Auto,
    None,
    Pairs(Vec<(String, String)>),
}

impl Quotes {
    fn mark<'a>(
        &'a self,
        level: usize,
        closes: bool,
        language: impl FnOnce() -> &'a str,
    ) -> &'a str {
        match self {
            Self::Auto => marks_of(language())[2 * level.min(1) + usize::from(closes)],
            Self::None => "",
            Self::Pairs(pairs) => pairs
                .get(level)
                .or(pairs.last())
                .map(|(open, close)| if closes { close } else { open })
                .map_or("", String::as_str),
        }
    }
}

/// The marks of a language, or of the most general part of its tag that has marks of its own.
fn marks_of(language: &str) -> [&'static str; 4] {
    let mut tag = language;
    while !tag.is_empty() {
        let known = BY_LANGUAGE
            .iter()
            .find(|(_, tags)| tags.split(' ').any(|known| known.eq_ignore_ascii_case(tag)));
        if let Some((marks, _)) = known {
            return *marks;
        }
        tag = tag.rsplit_once('-').map_or("", |(general, _)| general);
    }
    ENGLISH
}

impl FromStr for Quotes {
    type Err = ParseError;

    fn from_str(source: &str) -> Result<Self, Self::Err> {
        let bad = || ParseError::expected("auto, none or pairs of strings");
        let mut parser = Parser::new(source);
        let keyword = parser.try_parse(|parser| parser.expect_ident_cloned());
        let quotes = match keyword {
            Ok(keyword) if keyword.eq_ignore_ascii_case("auto") => Self::Auto,
            Ok(keyword) if keyword.eq_ignore_ascii_case("none") => Self::None,
            Ok(_) => return Err(bad()),
            Err(_) => {
                let mut pairs = Vec::new();
                while pairs.is_empty() || !parser.is_exhausted() {
                    let mut mark = || {
                        let mark = parser.expect_string_cloned().map_err(|_| bad())?;
                        Ok(mark.to_string())
                    };
                    pairs.push((mark()?, mark()?));
                }
                Self::Pairs(pairs)
            },
        };
        parser.expect_exhausted().map_err(|_| bad())?;
        Ok(quotes)
    }
}

impl fmt::Display for Quotes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => f.write_str("auto"),
            Self::None => f.write_str("none"),
            Self::Pairs(pairs) => {
                for (index, (open, close)) in pairs.iter().enumerate() {
                    if index != 0 {
                        f.write_str(" ")?;
                    }
                    Token::QuotedString(open.as_str().into()).to_css(f)?;
                    f.write_str(" ")?;
                    Token::QuotedString(close.as_str().into()).to_css(f)?;
                }
                Ok(())
            },
        }
    }
}
