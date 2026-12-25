mod pseudo;

use std::fmt;
use std::sync::Arc;

use cssparser::{BasicParseError, BasicParseErrorKind, Delimiter, Parser, SourcePosition, Token};

use crate::PseudoClass;
use crate::ast::{Combinator, Nth, NthKind, Selector, SelectorList, Simple};
use crate::attr::{AttrOperator, Attribute, HTML_CASE_INSENSITIVE_ATTRIBUTES, ParsedCase};
use pseudo::{parse_pseudo_class, parse_pseudo_element};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ParseErrorKind {
    Empty,
    UnsupportedPseudo(String),
    NamespacePrefix(String),
    Misplaced,
    Attribute,
    UnexpectedToken(String),
    UnexpectedEnd,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParseError {
    pub kind: ParseErrorKind,
    pub line: u32,
    pub column: u32,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} at {}:{}", self.kind, self.line, self.column)
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug)]
struct Failure {
    kind: ParseErrorKind,
    line: u32,
    column: u32,
}

type Error = cssparser::ParseError<Failure>;

struct State<'a, P> {
    parent: Option<&'a Arc<[Selector<P>]>>,
    parent_in_has: Option<&'a Arc<[Selector<P>]>>,
    strict: bool,
    nested: bool,
    in_has: bool,
    after_slotted: bool,
    after_part: bool,
    after_generated: bool,
}

impl<P> Clone for State<'_, P> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<P> Copy for State<'_, P> {}

impl<'a, P> State<'a, P> {
    fn new(
        parent: Option<&'a Arc<[Selector<P>]>>,
        parent_in_has: Option<&'a Arc<[Selector<P>]>>,
    ) -> Self {
        Self {
            parent,
            parent_in_has,
            strict: false,
            nested: false,
            in_has: false,
            after_slotted: false,
            after_part: false,
            after_generated: false,
        }
    }

    fn nesting(self) -> Simple<P> {
        Simple::Nesting(if self.in_has { self.parent_in_has } else { self.parent }.cloned())
    }

    fn after_pseudo(self) -> bool {
        self.after_slotted || self.after_part || self.after_generated
    }

    fn nest(self) -> Self {
        Self {
            nested: true,
            ..self
        }
    }
}

fn without<P: PseudoClass>(
    list: &Arc<[Selector<P>]>,
    excluded: impl Fn(&Selector<P>) -> bool,
) -> Arc<[Selector<P>]> {
    if list.iter().any(&excluded) {
        list.iter()
            .filter(|selector| !excluded(selector))
            .cloned()
            .collect()
    } else {
        list.clone()
    }
}

impl<P: PseudoClass> SelectorList<P> {
    pub fn parse(source: &str) -> Result<Self, ParseError> {
        let mut input = Parser::new(source);
        let parsed = parse_list(&mut input, State::new(None, None), false);
        parsed
            .map(|list| Self(list.into()))
            .map_err(|error| parse_error(&input, error))
    }

    pub fn supports(source: &str) -> bool {
        let mut input = Parser::new(source);
        let state = State::<P> {
            strict: true,
            ..State::new(None, None)
        };
        parse_selector(&mut input, state).is_ok() && input.is_exhausted()
    }

    pub fn parse_nested(source: &str, parent: &Self) -> Result<(Self, String), ParseError> {
        let represented = without(&parent.0, Selector::ends_in_pseudo_element);
        let in_has = without(&represented, |selector| {
            selector.any_simple(&|simple| matches!(simple, Simple::Has(_)))
        });
        let state = State::new(Some(&represented), Some(&in_has));
        let mut input = Parser::new(source);
        let mut text = String::new();
        parse_comma_separated(&mut input, false, |input| {
            let (selector, source) = parse_relative(input, state, |state| {
                state.nesting()
            })?;
            if !text.is_empty() {
                text.push_str(", ");
            }
            text.push_str(&source);
            Ok(selector)
        })
        .map(|list| (Self(list.into()), text))
        .map_err(|error| parse_error(&input, error))
    }
}

fn parse_error(input: &Parser<'_>, error: Error) -> ParseError {
    match error.kind {
        cssparser::ParseErrorKind::Custom(Failure { kind, line, column }) => {
            ParseError { kind, line, column }
        },
        cssparser::ParseErrorKind::Basic(_) => {
            let at = input.current_source_location();
            ParseError {
                kind: ParseErrorKind::UnexpectedEnd,
                line: at.line,
                column: at.column,
            }
        },
    }
}

fn custom(input: &Parser<'_>, kind: ParseErrorKind) -> Error {
    let at = input.current_source_location();
    cssparser::ParseError::custom(Failure {
        kind,
        line: at.line,
        column: at.column,
    })
}

fn unexpected(input: &mut Parser<'_>, mut start: SourcePosition) -> Error {
    if input.position() == start {
        input.skip_whitespace();
        start = input.position();
        let _ = input.next_including_whitespace();
    }
    custom(
        input,
        ParseErrorKind::UnexpectedToken(input.slice_from(start).to_owned()),
    )
}

fn basic<'i, T>(
    input: &mut Parser<'i>,
    read: impl FnOnce(&mut Parser<'i>) -> Result<T, BasicParseError>,
) -> Result<T, Error> {
    let start = input.position();
    read(input).map_err(|error| match error.kind {
        BasicParseErrorKind::UnexpectedToken => unexpected(input, start),
        _ => custom(input, ParseErrorKind::UnexpectedEnd),
    })
}

fn parse_comma_separated<'i, P>(
    input: &mut Parser<'i>,
    forgiving: bool,
    mut parse: impl FnMut(&mut Parser<'i>) -> Result<Selector<P>, Error>,
) -> Result<Vec<Selector<P>>, Error> {
    let mut list = Vec::new();
    loop {
        let parsed = input.parse_until_before(Delimiter::Comma, |input| {
            let selector = parse(input)?;
            basic(input, |input| input.expect_exhausted())?;
            Ok(selector)
        });
        match parsed {
            Ok(selector) => list.push(selector),
            Err(_) if forgiving => {},
            Err(error) => return Err(error),
        }
        if input.next().is_err() {
            return Ok(list);
        }
    }
}

fn parse_list<'i, P: PseudoClass>(
    input: &mut Parser<'i>,
    state: State<'_, P>,
    forgiving: bool,
) -> Result<Vec<Selector<P>>, Error> {
    parse_comma_separated(input, forgiving, |input| parse_selector(input, state))
}

fn parse_relative<'i, 'a, P: PseudoClass>(
    input: &mut Parser<'i>,
    state: State<'a, P>,
    anchor: impl FnOnce(State<'a, P>) -> Simple<P>,
) -> Result<(Selector<P>, String), Error> {
    input.skip_whitespace();
    let leading = input
        .try_parse(|input| match parse_combinator(input) {
            Some(combinator) => Ok(combinator),
            None => Err(()),
        })
        .ok();
    let start = input.position();
    let mut selector = parse_selector(input, state)?;
    let source = input.slice_from(start).trim();
    let implied = if state.in_has {
        true
    } else {
        !contains_nesting(&mut Parser::new(source))
    };
    let (combinator, symbol) = match leading {
        Some(Combinator::Child) => (Combinator::Child, "& > "),
        Some(Combinator::NextSibling) => (Combinator::NextSibling, "& + "),
        Some(Combinator::LaterSibling) => (Combinator::LaterSibling, "& ~ "),
        _ if implied => (Combinator::Descendant, "& "),
        _ => return Ok((selector, source.to_owned())),
    };
    selector.compounds.push(vec![anchor(state)]);
    selector.combinators.push(combinator);
    Ok((
        Selector::new(selector.compounds, selector.combinators),
        format!("{symbol}{source}"),
    ))
}

fn contains_nesting(input: &mut Parser<'_>) -> bool {
    let mut found = false;
    while let Ok(token) = input.next() {
        match token {
            Token::Delim('&') => found = true,
            Token::Function(_)
            | Token::ParenthesisBlock
            | Token::SquareBracketBlock
            | Token::CurlyBracketBlock => {
                found |= input
                    .parse_nested_block(|input| {
                        Ok::<_, cssparser::ParseError<()>>(contains_nesting(input))
                    })
                    .unwrap_or(false);
            },
            _ => {},
        }
    }
    found
}

fn parse_selector<'i, P: PseudoClass>(
    input: &mut Parser<'i>,
    mut state: State<'_, P>,
) -> Result<Selector<P>, Error> {
    let mut compounds = Vec::new();
    let mut combinators = Vec::new();
    input.skip_whitespace();
    loop {
        parse_compound(input, &mut state, &mut compounds, &mut combinators)?;
        if state.after_pseudo() {
            break;
        }
        let Some(combinator) = parse_combinator(input) else {
            break;
        };
        combinators.push(combinator);
        input.skip_whitespace();
    }
    compounds.reverse();
    combinators.reverse();
    Ok(Selector::new(compounds, combinators))
}

fn parse_combinator(input: &mut Parser<'_>) -> Option<Combinator> {
    let mut whitespace = false;
    loop {
        let before = input.state();
        match input.next_including_whitespace() {
            Ok(Token::WhiteSpace(_)) => whitespace = true,
            Ok(Token::Delim('>')) => return Some(Combinator::Child),
            Ok(Token::Delim('+')) => return Some(Combinator::NextSibling),
            Ok(Token::Delim('~')) => return Some(Combinator::LaterSibling),
            Ok(_) => {
                input.reset(&before);
                return whitespace.then_some(Combinator::Descendant);
            },
            Err(_) => return None,
        }
    }
}

fn parse_compound<'i, P: PseudoClass>(
    input: &mut Parser<'i>,
    state: &mut State<'_, P>,
    compounds: &mut Vec<Vec<Simple<P>>>,
    combinators: &mut Vec<Combinator>,
) -> Result<(), Error> {
    let mut simples = Vec::new();
    parse_type_selector(input, &mut simples)?;
    if state.after_pseudo() && !simples.is_empty() {
        return Err(custom(input, ParseErrorKind::Misplaced));
    }
    loop {
        let before = input.state();
        let token = match input.next_including_whitespace() {
            Ok(token) => token.clone(),
            Err(_) => break,
        };
        match token {
            Token::IDHash(id) if !state.after_pseudo() => simples.push(Simple::Id((&*id).into())),
            Token::Delim('.') if !state.after_pseudo() => {
                let class = expect_adjacent_ident(input)?;
                simples.push(Simple::Class(class));
            },
            Token::SquareBracketBlock if !state.after_pseudo() => {
                let attribute = input.parse_nested_block(parse_attribute)?;
                simples.push(Simple::Attribute(attribute));
            },
            Token::Delim('&') if !state.after_pseudo() => {
                simples.push(state.nesting());
            },
            Token::IDHash(_) | Token::Delim('.' | '&') | Token::SquareBracketBlock => {
                return Err(custom(input, ParseErrorKind::Misplaced));
            },
            Token::Colon => {
                if state.after_generated {
                    return Err(custom(input, ParseErrorKind::Misplaced));
                }
                let double = input
                    .try_parse(|input| match input.next_including_whitespace() {
                        Ok(Token::Colon) => Ok(()),
                        _ => Err(()),
                    })
                    .is_ok();
                let generated = input
                    .try_parse(|input| match input.next_including_whitespace() {
                        Ok(Token::Ident(name)) if name.eq_ignore_ascii_case("before") => {
                            Ok(crate::GeneratedPseudo::Before)
                        },
                        Ok(Token::Ident(name)) if name.eq_ignore_ascii_case("after") => {
                            Ok(crate::GeneratedPseudo::After)
                        },
                        Ok(Token::Ident(name)) if name.eq_ignore_ascii_case("first-letter") => {
                            Ok(crate::GeneratedPseudo::FirstLetter)
                        },
                        _ => Err(()),
                    })
                    .ok();
                if let Some(pseudo) = generated {
                    if state.nested || state.after_pseudo() {
                        return Err(custom(input, ParseErrorKind::Misplaced));
                    }
                    simples.push(Simple::Generated(pseudo));
                    state.after_generated = true;
                } else if double {
                    compounds.push(std::mem::take(&mut simples));
                    combinators.push(parse_pseudo_element(input, state, &mut simples)?);
                } else {
                    simples.push(parse_pseudo_class(input, *state)?);
                }
            },
            _ => {
                input.reset(&before);
                break;
            },
        }
    }
    if simples.is_empty() {
        return Err(custom(input, ParseErrorKind::Empty));
    }
    compounds.push(simples);
    Ok(())
}

fn expect_adjacent_ident<'i>(input: &mut Parser<'i>) -> Result<Box<str>, Error> {
    let start = input.position();
    match basic(input, |input| input.next_including_whitespace().cloned())? {
        Token::Ident(name) => Ok((&*name).into()),
        _ => Err(unexpected(input, start)),
    }
}

fn parse_type_selector<'i, P>(
    input: &mut Parser<'i>,
    simples: &mut Vec<Simple<P>>,
) -> Result<(), Error> {
    fn local_name<P>(name: &str) -> Simple<P> {
        Simple::LocalName {
            name: name.into(),
            lower: name.to_ascii_lowercase().into(),
        }
    }
    fn bar(input: &mut Parser<'_>) -> bool {
        input
            .try_parse(|input| match input.next_including_whitespace() {
                Ok(Token::Delim('|')) => Ok(()),
                _ => Err(()),
            })
            .is_ok()
    }
    fn after_bar<'i, P>(input: &mut Parser<'i>) -> Result<Simple<P>, Error> {
        let start = input.position();
        match basic(input, |input| input.next_including_whitespace().cloned())? {
            Token::Ident(name) => Ok(local_name(&name)),
            Token::Delim('*') => Ok(Simple::Universal),
            _ => Err(unexpected(input, start)),
        }
    }

    let before = input.state();
    let token = match input.next_including_whitespace() {
        Ok(token) => token.clone(),
        Err(_) => return Ok(()),
    };
    match token {
        Token::Ident(name) => {
            if bar(input) {
                return Err(custom(
                    input,
                    ParseErrorKind::NamespacePrefix(name.to_string()),
                ));
            }
            simples.push(local_name(&name));
        },
        Token::Delim('*') => {
            let simple = if bar(input) {
                after_bar(input)?
            } else {
                Simple::Universal
            };
            simples.push(simple);
        },
        Token::Delim('|') => {
            simples.push(Simple::NoNamespace);
            simples.push(after_bar(input)?);
        },
        _ => input.reset(&before),
    }
    Ok(())
}

fn parse_attribute<'i>(input: &mut Parser<'i>) -> Result<Attribute, Error> {
    let bad = |input: &Parser<'i>| custom(input, ParseErrorKind::Attribute);
    input.skip_whitespace();
    let (any_namespace, explicit_namespace, name) =
        match basic(input, |input| input.next_including_whitespace().cloned())? {
        Token::Ident(name) => {
            let prefixed = input
                .try_parse(|input| match input.next_including_whitespace() {
                    Ok(Token::Delim('|')) => match input.next_including_whitespace() {
                        Ok(Token::Ident(_)) => Ok(()),
                        _ => Err(()),
                    },
                    _ => Err(()),
                })
                .is_ok();
            if prefixed {
                return Err(custom(
                    input,
                    ParseErrorKind::NamespacePrefix(name.to_string()),
                ));
            }
            (false, false, name)
        },
        Token::Delim('*') => match (
            input.next_including_whitespace().cloned(),
            input.next_including_whitespace().cloned(),
        ) {
            (Ok(Token::Delim('|')), Ok(Token::Ident(name))) => (true, true, name),
            _ => return Err(bad(input)),
        },
        Token::Delim('|') => match input.next_including_whitespace().cloned() {
            Ok(Token::Ident(name)) => (false, true, name),
            _ => return Err(bad(input)),
        },
        _ => return Err(bad(input)),
    };
    let name_lower: Box<str> = name.to_ascii_lowercase().into();

    let operator = match input.next() {
        Err(_) => None,
        Ok(Token::Delim('=')) => Some(AttrOperator::Equal),
        Ok(Token::IncludeMatch) => Some(AttrOperator::Includes),
        Ok(Token::DashMatch) => Some(AttrOperator::DashMatch),
        Ok(Token::PrefixMatch) => Some(AttrOperator::Prefix),
        Ok(Token::SubstringMatch) => Some(AttrOperator::Substring),
        Ok(Token::SuffixMatch) => Some(AttrOperator::Suffix),
        Ok(_) => return Err(bad(input)),
    };
    let operation = match operator {
        None => None,
        Some(operator) => {
            let value: Box<str> =
                (&*basic(input, |input| input.expect_ident_or_string().cloned())?).into();
            let flag = match input.next() {
                Err(_) => None,
                Ok(Token::Ident(flag)) => Some(flag.to_ascii_lowercase()),
                Ok(_) => return Err(bad(input)),
            };
            let case = match flag.as_deref() {
                Some("i") => ParsedCase::Insensitive,
                Some("s") => ParsedCase::Sensitive,
                Some(_) => return Err(bad(input)),
                None if !explicit_namespace
                    && HTML_CASE_INSENSITIVE_ATTRIBUTES.contains(&&*name_lower) =>
                {
                    ParsedCase::InsensitiveInHtml
                },
                None => ParsedCase::Sensitive,
            };
            Some((operator, case, value))
        },
    };
    Ok(Attribute {
        any_namespace,
        name: (&*name).into(),
        name_lower,
        operation,
    })
}
