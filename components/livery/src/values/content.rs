use std::{fmt, str::FromStr};

use super::{CounterStyleReference, ParseError, Quote};
use cssparser::{Parser, ToCss, Token};

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Normal,
    None,
    Items {
        shown: Vec<ContentItem>,
        /// What to say in place of what is shown.
        spoken: Option<Vec<ContentItem>>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ContentItem {
    Text(String),
    Attribute(String),
    Counter {
        name: String,
        separator: Option<String>,
        style: CounterStyleReference,
    },
    Quote(Quote),
    Image(String),
}

fn text_of(
    items: &[ContentItem],
    mut attribute: impl FnMut(&str) -> Option<String>,
    mut place: impl FnMut(&ContentItem) -> String,
) -> String {
    items
        .iter()
        .map(|item| match item {
            ContentItem::Text(text) => text.clone(),
            ContentItem::Attribute(name) => attribute(name).unwrap_or_default(),
            ContentItem::Counter { .. } | ContentItem::Quote(_) => place(item),
            ContentItem::Image(_) => String::new(),
        })
        .collect()
}

impl Content {
    pub fn resolve(&self, attribute: impl FnMut(&str) -> Option<String>) -> Option<String> {
        self.resolve_in_place(attribute, |item| match item {
            ContentItem::Counter { .. } => "0".into(),
            _ => String::new(),
        })
    }

    pub fn single_image(&self) -> Option<&str> {
        match self {
            Self::Items { shown, .. } => match shown.as_slice() {
                [ContentItem::Image(url)] => Some(url),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn map_image_urls(&mut self, mut resolve: impl FnMut(&str) -> String) {
        if let Self::Items { shown, .. } = self {
            for item in shown {
                if let ContentItem::Image(url) = item {
                    *url = resolve(url);
                }
            }
        }
    }

    pub fn shown(&self) -> &[ContentItem] {
        match self {
            Self::Items { shown, .. } => shown,
            _ => &[],
        }
    }

    /// Whether the text depends on what comes before it in the document.
    pub fn depends_on_place(&self) -> bool {
        self.shown()
            .iter()
            .any(|item| matches!(item, ContentItem::Counter { .. } | ContentItem::Quote(_)))
    }

    /// The text that is shown. `place` gives that of counters and quotation marks.
    pub fn resolve_in_place(
        &self,
        attribute: impl FnMut(&str) -> Option<String>,
        place: impl FnMut(&ContentItem) -> String,
    ) -> Option<String> {
        match self {
            Self::Items { shown, .. } => Some(text_of(shown, attribute, place)),
            _ => None,
        }
    }

    /// The text to say in place of the one that is shown, if the page gives one that doesn't
    /// count anything.
    pub fn spoken(&self, attribute: impl FnMut(&str) -> Option<String>) -> Option<String> {
        let Self::Items { spoken, .. } = self else {
            return None;
        };
        let spoken = spoken.as_ref()?;
        let counts = |item: &ContentItem| matches!(item, ContentItem::Counter { .. });
        (!spoken.iter().any(counts)).then(|| text_of(spoken, attribute, |_| String::new()))
    }
}

impl FromStr for Content {
    type Err = ParseError;
    fn from_str(source: &str) -> Result<Self, Self::Err> {
        let mut parser = Parser::new(source);
        for (keyword, value) in [("normal", Self::Normal), ("none", Self::None)] {
            if parser
                .try_parse(|p| p.expect_ident_matching(keyword))
                .is_ok()
            {
                return parser
                    .expect_exhausted()
                    .map(|()| value)
                    .map_err(|_| ParseError::expected("content"));
            }
        }
        let mut items = Vec::new();
        let mut shown = None;
        while !parser.is_exhausted() {
            match parser
                .next()
                .map_err(|_| ParseError::expected("content"))?
                .clone()
            {
                Token::QuotedString(text) => items.push(ContentItem::Text(text.to_string())),
                Token::Delim('/') if shown.is_none() && !items.is_empty() => {
                    shown = Some(std::mem::take(&mut items));
                },
                Token::Ident(keyword) if shown.is_none() => {
                    let quote = Quote::parse(&keyword)
                        .ok_or_else(|| ParseError::expected("a quotation mark"))?;
                    items.push(ContentItem::Quote(quote));
                },
                Token::UnquotedUrl(url) if shown.is_none() => {
                    items.push(ContentItem::Image(url.to_string()))
                },
                Token::Function(name) if shown.is_none() && name.eq_ignore_ascii_case("url") => {
                    let url = parser
                        .parse_nested_block(|p| {
                            let url = p.expect_string_cloned()?;
                            p.expect_exhausted()?;
                            Ok::<_, cssparser::ParseError<()>>(url.to_string())
                        })
                        .map_err(|_| ParseError::expected("url(string)"))?;
                    items.push(ContentItem::Image(url));
                },
                Token::Function(name) if name.eq_ignore_ascii_case("attr") => {
                    let name = parser
                        .parse_nested_block(|p| {
                            let name = p.expect_ident_cloned()?;
                            p.expect_exhausted()?;
                            Ok::<_, cssparser::ParseError<()>>(name.to_string())
                        })
                        .map_err(|_| ParseError::expected("attr(identifier)"))?;
                    items.push(ContentItem::Attribute(name));
                },
                Token::Function(function)
                    if function.eq_ignore_ascii_case("counter")
                        || function.eq_ignore_ascii_case("counters") =>
                {
                    let nested = function.eq_ignore_ascii_case("counters");
                    let item = parser
                        .parse_nested_block(|p| {
                            let name = p.expect_ident_cloned()?;
                            if !super::counters::counter_name(&name) {
                                return Err(cssparser::ParseError::custom(()));
                            }
                            let separator = if nested {
                                p.expect_comma()?;
                                Some(p.expect_string_cloned()?.to_string())
                            } else {
                                None
                            };
                            let style = if p.is_exhausted() {
                                CounterStyleReference::DECIMAL
                            } else {
                                p.expect_comma()?;
                                CounterStyleReference::parse(p)?
                            };
                            p.expect_exhausted()?;
                            Ok::<_, cssparser::ParseError<()>>(ContentItem::Counter {
                                name: name.to_string(),
                                separator,
                                style,
                            })
                        })
                        .map_err(|_| ParseError::expected("counter() or counters()"))?;
                    items.push(item);
                },
                _ => return Err(ParseError::expected("string or attr(identifier)")),
            }
        }
        if items.is_empty() {
            return Err(ParseError::expected("content"));
        }
        Ok(match shown {
            Some(shown) => Self::Items {
                shown,
                spoken: Some(items),
            },
            None => Self::Items {
                shown: items,
                spoken: None,
            },
        })
    }
}

impl fmt::Display for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Normal => f.write_str("normal"),
            Self::None => f.write_str("none"),
            Self::Items { shown, spoken } => {
                let spoken = spoken.iter().flatten();
                for (index, item) in shown.iter().chain(spoken).enumerate() {
                    if index != 0 {
                        f.write_str(if index == shown.len() { " / " } else { " " })?;
                    }
                    item.fmt(f)?;
                }
                Ok(())
            },
        }
    }
}

impl fmt::Display for ContentItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => Token::QuotedString(text.as_str().into()).to_css(f),
            Self::Quote(quote) => f.write_str(quote.keyword()),
            Self::Attribute(name) => {
                f.write_str("attr(")?;
                cssparser::serialize_identifier(name, f)?;
                f.write_str(")")
            },
            Self::Image(url) => {
                f.write_str("url(")?;
                Token::QuotedString(url.as_str().into()).to_css(f)?;
                f.write_str(")")
            },
            Self::Counter {
                name,
                separator,
                style,
            } => {
                f.write_str(if separator.is_some() {
                    "counters("
                } else {
                    "counter("
                })?;
                cssparser::serialize_identifier(name, f)?;
                if let Some(separator) = separator {
                    f.write_str(", ")?;
                    Token::QuotedString(separator.as_str().into()).to_css(f)?;
                }
                if *style != CounterStyleReference::DECIMAL {
                    write!(f, ", {style}")?;
                }
                f.write_str(")")
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn url_content_is_an_image_item() {
        for source in ["url(face:6162)", r#"url("face:6162")"#] {
            let value: Content = source.parse().unwrap();
            assert_eq!(value.single_image(), Some("face:6162"), "{source}");
            assert_eq!(value.resolve(|_| None), Some(String::new()));
            assert_eq!(value.to_string().parse::<Content>().unwrap(), value);
        }
        let mixed: Content = r#""a" url(x) "b""#.parse().unwrap();
        assert_eq!(mixed.single_image(), None);
        assert_eq!(mixed.resolve(|_| None), Some("ab".into()));
        assert!("url(a b)".parse::<Content>().is_err());
    }

    #[test]
    fn text_content_is_tokenized_and_round_trips() {
        let value: Content = r#""A\41 " attr(data-label) "!""#.parse().unwrap();
        assert_eq!(
            value.resolve(|_| Some("quoted \" value".into())).unwrap(),
            "AAquoted \" value!"
        );
        assert_eq!(value.to_string().parse::<Content>().unwrap(), value);
        assert_eq!(
            "attr(missing)"
                .parse::<Content>()
                .unwrap()
                .resolve(|_| None),
            Some(String::new())
        );
        for invalid in [
            "",
            "none 'x'",
            "counter(foo, none)",
            "attr(x, y)",
        ] {
            assert!(invalid.parse::<Content>().is_err(), "{invalid}");
        }
    }

    #[test]
    fn counter_functions_parse_and_resolve_through_owner() {
        let content: Content = r#"counter(chapter, decimal) "." counters(section, ".", upper-roman)"#
            .parse()
            .unwrap();
        assert_eq!(content.to_string().parse::<Content>().unwrap(), content);
        assert_eq!(
            content
                .resolve_in_place(
                    |_| None,
                    |item| match item.to_string().as_str() {
                        "counter(chapter)" => "2".into(),
                        "counters(section, \".\", upper-roman)" => "III.IV".into(),
                        other => panic!("unexpected request: {other}"),
                    }
                )
                .as_deref(),
            Some("2.III.IV")
        );
        for invalid in [
            "counter(none)",
            "counter(initial)",
            "counter(x,)",
            "counters(x)",
            "counters(x, '.') extra",
            "counter(x, '-')",
            "counter(x, inherit)",
        ] {
            assert!(invalid.parse::<Content>().is_err(), "{invalid}");
        }
    }
}
