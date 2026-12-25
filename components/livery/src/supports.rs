use std::{fmt, ops::Range, str::FromStr};

use cssparser::{Parser, Token, serialize_identifier};

use crate::at_rule::AtRuleName;
use crate::cascade::{contains_top_level_declaration_delimiter, parse_declaration_block};
use crate::css_source::split_top_level;
use crate::selector::SelectorList;
use crate::stylesheet::{is_font_format, is_font_technology};

type Error = cssparser::ParseError<()>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupportsCondition {
    css_text: String,
    holds: bool,
}

impl SupportsCondition {
    pub fn holds(&self) -> bool {
        self.holds
    }

    pub fn css_text(&self) -> &str {
        &self.css_text
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidSupportsCondition;

impl fmt::Display for InvalidSupportsCondition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid supports condition")
    }
}

impl std::error::Error for InvalidSupportsCondition {}

impl FromStr for SupportsCondition {
    type Err = InvalidSupportsCondition;

    fn from_str(source: &str) -> Result<Self, Self::Err> {
        let source = crate::css_comments::without_comments(source);
        let source = source.trim();
        let mut reader = Reader::default();
        let holds = reader
            .whole_condition(&mut Parser::new(source))
            .map_err(|_| InvalidSupportsCondition)?;
        Ok(Self {
            css_text: reader.text(source),
            holds,
        })
    }
}

pub fn supports_condition(source: &str) -> bool {
    let holds = |source: &str| {
        source
            .parse::<SupportsCondition>()
            .is_ok_and(|condition| condition.holds())
    };
    holds(source) || holds(&format!("({source})"))
}

pub fn supports_declaration(property: &str, value: &str) -> bool {
    let mut declaration = String::new();
    if serialize_identifier(property, &mut declaration).is_err()
        || split_top_level(value, '!').len() > 1
    {
        return false;
    }
    declaration.push(':');
    declaration.push_str(value);
    is_supported_declaration(&declaration)
}

fn is_supported_declaration(source: &str) -> bool {
    if contains_top_level_declaration_delimiter(source) {
        return false;
    }
    let block = parse_declaration_block(source);
    block.errors.is_empty() && !(block.declarations.is_empty() && block.custom.is_empty())
}

#[derive(Default)]
struct Reader {
    rewritten: Vec<(Range<usize>, String)>,
}

impl Reader {
    fn text(self, source: &str) -> String {
        let mut text = String::with_capacity(source.len());
        let mut end = 0;
        for (range, rewritten) in self.rewritten {
            text.push_str(&source[end..range.start]);
            text.push_str(&rewritten);
            end = range.end;
        }
        text + &source[end..]
    }

    fn whole_condition(&mut self, input: &mut Parser<'_>) -> Result<bool, Error> {
        let holds = self.condition(input)?;
        input.expect_exhausted()?;
        Ok(holds)
    }

    fn condition(&mut self, input: &mut Parser<'_>) -> Result<bool, Error> {
        if takes(input, "not") {
            return self.in_parentheses(input).map(|holds| !holds);
        }
        let mut holds = self.in_parentheses(input)?;
        if takes(input, "and") {
            holds &= self.in_parentheses(input)?;
            while takes(input, "and") {
                holds &= self.in_parentheses(input)?;
            }
        } else {
            while takes(input, "or") {
                holds |= self.in_parentheses(input)?;
            }
        }
        Ok(holds)
    }

    fn in_parentheses(&mut self, input: &mut Parser<'_>) -> Result<bool, Error> {
        match input.next()?.clone() {
            Token::ParenthesisBlock => input.parse_nested_block(|input| {
                let start = input.state();
                let known = self.rewritten.len();
                self.whole_condition(input).or_else(|_| {
                    self.rewritten.truncate(known);
                    input.reset(&start);
                    any_value(input).map(|(_, source)| is_supported_declaration(source))
                })
            }),
            Token::Function(name) => {
                input.parse_nested_block(|input| self.function(&name.to_ascii_lowercase(), input))
            },
            _ => Err(Error::unexpected_token()),
        }
    }

    fn function(&mut self, name: &str, input: &mut Parser<'_>) -> Result<bool, Error> {
        let (start, source) = any_value(input)?;
        let identifier = || {
            only(source, |token| match token {
                Token::Ident(name) => Some(name.to_string()),
                _ => None,
            })
        };
        Ok(match name {
            "selector" => SelectorList::supports(source),
            "font-format" => identifier().is_some_and(|name| is_font_format(&name)),
            "font-tech" => identifier().is_some_and(|name| is_font_technology(&name)),
            "at-rule" => {
                let keyword = only(source, |token| match token {
                    Token::AtKeyword(name) => Some(name.to_string()),
                    _ => None,
                });
                keyword.is_some_and(|keyword| {
                    let mut rewritten = String::from("@");
                    let _ = serialize_identifier(&keyword, &mut rewritten);
                    self.rewritten
                        .push((start..start + source.len(), rewritten));
                    AtRuleName::named(&keyword).is_some_and(AtRuleName::is_supported)
                })
            },
            _ => false,
        })
    }
}

fn takes(input: &mut Parser<'_>, keyword: &str) -> bool {
    input
        .try_parse(|input| input.expect_ident_matching(keyword))
        .is_ok()
}

fn any_value<'i>(input: &mut Parser<'i>) -> Result<(usize, &'i str), Error> {
    let start = input.position();
    input.expect_no_error_token()?;
    Ok((start.byte_index(), input.slice_from(start)))
}

fn only<T>(source: &str, read: impl FnOnce(&Token<'_>) -> Option<T>) -> Option<T> {
    let mut input = Parser::new(source);
    let found = read(input.next().ok()?)?;
    input.is_exhausted().then_some(found)
}
