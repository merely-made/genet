use super::*;
use crate::attr::{
    AttrOperator, Attribute, AttributeNamespace, HTML_CASE_INSENSITIVE_ATTRIBUTES, ParsedCase,
};

/// A compound without a type selector only finds elements of the default namespace, unless it is
/// an argument or stands for a shadow host or the elements of the rule around it.
pub(super) fn add_default_namespace<P>(state: State<'_, P>, simples: &mut Vec<Simple<P>>) {
    let stands_alone = state.nested
        || state.after_pseudo()
        || simples.iter().any(|simple| {
            matches!(
                simple,
                Simple::Host(_) | Simple::Slotted(_) | Simple::Part(_) | Simple::Nesting(_)
            )
        });
    if !stands_alone && let Some(url) = state.namespaces.unprefixed() {
        simples.push(Simple::Namespace(url));
    }
}

pub(super) fn parse_type_selector<'i, P>(
    input: &mut Parser<'i>,
    namespaces: &Namespaces,
    simples: &mut Vec<Simple<P>>,
) -> Result<bool, Error> {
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
        Err(_) => return Ok(false),
    };
    let namespace = match token {
        Token::Ident(name) => {
            if bar(input) {
                let url = declared(input, namespaces, &name)?;
                simples.push(after_bar(input)?);
                Some(url)
            } else {
                simples.push(local_name(&name));
                namespaces.unprefixed()
            }
        },
        Token::Delim('*') => {
            if bar(input) {
                simples.push(after_bar(input)?);
                None
            } else {
                simples.push(Simple::Universal);
                namespaces.unprefixed()
            }
        },
        Token::Delim('|') => {
            simples.push(after_bar(input)?);
            Some("".into())
        },
        _ => {
            input.reset(&before);
            return Ok(false);
        },
    };
    simples.extend(namespace.map(Simple::Namespace));
    Ok(true)
}

fn declared(input: &Parser<'_>, namespaces: &Namespaces, prefix: &str) -> Result<Arc<str>, Error> {
    namespaces
        .named(prefix)
        .ok_or_else(|| custom(input, ParseErrorKind::NamespacePrefix(prefix.to_owned())))
}

pub(super) fn parse_attribute<'i>(
    input: &mut Parser<'i>,
    namespaces: &Namespaces,
) -> Result<Attribute, Error> {
    let bad = |input: &Parser<'i>| custom(input, ParseErrorKind::Attribute);
    input.skip_whitespace();
    let (namespace, explicit_namespace, name) =
        match basic(input, |input| input.next_including_whitespace().cloned())? {
            Token::Ident(name) => {
                let prefixed = input.try_parse(|input| match input.next_including_whitespace() {
                    Ok(Token::Delim('|')) => match input.next_including_whitespace() {
                        Ok(Token::Ident(local)) => Ok(local.clone()),
                        _ => Err(()),
                    },
                    _ => Err(()),
                });
                match prefixed {
                    Ok(local) => {
                        let url = declared(input, namespaces, &name)?;
                        (AttributeNamespace::Named(url), true, local)
                    },
                    Err(()) => (AttributeNamespace::None, false, name),
                }
            },
            Token::Delim('*') => match (
                input.next_including_whitespace().cloned(),
                input.next_including_whitespace().cloned(),
            ) {
                (Ok(Token::Delim('|')), Ok(Token::Ident(name))) => {
                    (AttributeNamespace::Any, true, name)
                },
                _ => return Err(bad(input)),
            },
            Token::Delim('|') => match input.next_including_whitespace().cloned() {
                Ok(Token::Ident(name)) => (AttributeNamespace::None, true, name),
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
        namespace,
        name: (&*name).into(),
        name_lower,
        operation,
    })
}
