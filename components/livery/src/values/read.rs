use std::str::FromStr;

use cssparser::{Parser, Token};

use crate::cascade::WideKeyword;

/// Whether an identifier can be a name that authors choose: the words of all properties and
/// `default` can't, nor can the `excluded` ones, which mean something else in this place.
pub(crate) fn is_custom_ident(name: &str, excluded: &[&str]) -> bool {
    let mut words = excluded.iter().chain(&["default"]);
    WideKeyword::parse(name).is_none() && !words.any(|word| name.eq_ignore_ascii_case(word))
}

pub(crate) fn whole<T>(input: &str, read: impl FnOnce(&mut Parser<'_>) -> Option<T>) -> Option<T> {
    let mut parser = Parser::new(input);
    let value = read(&mut parser)?;
    parser.is_exhausted().then_some(value)
}

pub(crate) fn attempt<T>(
    parser: &mut Parser<'_>,
    read: impl FnOnce(&mut Parser<'_>) -> Option<T>,
) -> Option<T> {
    parser.try_parse(|parser| read(parser).ok_or(())).ok()
}

pub(crate) fn keyword<T: FromStr>(parser: &mut Parser<'_>) -> Option<T> {
    attempt(parser, |parser| parser.expect_ident().ok()?.parse().ok())
}

pub(crate) fn named<T: Copy>(parser: &mut Parser<'_>, names: &[(&str, T)]) -> Option<T> {
    attempt(parser, |parser| {
        let name = parser.expect_ident().ok()?;
        names
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| *value)
    })
}

pub(crate) fn skip_block(parser: &mut Parser<'_>) -> Option<()> {
    parser
        .parse_nested_block(|block| {
            while block.next().is_ok() {}
            Ok::<_, cssparser::ParseError<()>>(())
        })
        .ok()
}

pub(crate) fn component<'i>(parser: &mut Parser<'i>) -> Option<&'i str> {
    parser.skip_whitespace();
    let start = parser.position();
    let opens = matches!(
        parser.next().ok()?,
        Token::Function(_)
            | Token::ParenthesisBlock
            | Token::SquareBracketBlock
            | Token::CurlyBracketBlock
    );
    if opens {
        skip_block(parser)?;
    }
    Some(parser.slice_from(start))
}

pub(crate) fn value<T: FromStr>(parser: &mut Parser<'_>) -> Option<T> {
    attempt(parser, |parser| component(parser)?.parse().ok())
}

pub(crate) fn take<T>(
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

pub(crate) struct Arguments<'p, 'i> {
    parser: &'p mut Parser<'i>,
    started: bool,
}

impl<'p, 'i> Arguments<'p, 'i> {
    pub(crate) fn new(parser: &'p mut Parser<'i>) -> Self {
        Self {
            parser,
            started: false,
        }
    }

    pub(crate) fn next<T>(&mut self, read: impl FnOnce(&mut Parser<'i>) -> Option<T>) -> Option<T> {
        if std::mem::replace(&mut self.started, true) {
            self.parser.expect_comma().ok()?;
        }
        read(self.parser)
    }

    pub(crate) fn optional<T>(
        &mut self,
        read: impl FnOnce(&mut Parser<'i>) -> Option<T>,
    ) -> Option<Option<T>> {
        if self.parser.is_exhausted() {
            return Some(None);
        }
        self.next(read).map(Some)
    }
}
