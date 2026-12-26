use super::*;
use crate::GeneratedPseudo;

const CONTROLS: [&str; 4] = [
    "checkmark",
    "details-content",
    "file-selector-button",
    "picker-icon",
];
const LEAVES: [&str; 8] = [
    "cue",
    "grammar-error",
    "marker",
    "placeholder",
    "search-text",
    "selection",
    "spelling-error",
    "target-text",
];

/// Reads a pseudo-element that belongs to the element before it: a generated box, or one that
/// only its name is known of.
pub(super) fn parse_own_pseudo_element<P>(
    input: &mut Parser<'_>,
    state: &mut State<'_, P>,
    double: bool,
) -> Result<Option<Simple<P>>, Error> {
    let before = input.state();
    let found = match input.next_including_whitespace().cloned() {
        Ok(Token::Ident(name)) => {
            let name = name.to_ascii_lowercase();
            if state.strict && name.starts_with("-webkit-") {
                None
            } else {
                named_pseudo_element(name, double)
            }
        },
        Ok(Token::Function(name)) if double => {
            let name = name.to_ascii_lowercase();
            match &*name {
                "highlight" | "picker" => {
                    let argument = input.parse_nested_block(|input| {
                        basic(input, |input| input.expect_ident_cloned())
                    })?;
                    let mut text = format!("{name}(");
                    let _ = cssparser::serialize_identifier(&argument, &mut text);
                    text.push(')');
                    let named = if name == "picker" {
                        Named::Control
                    } else {
                        Named::Leaf
                    };
                    Some((Simple::Unseen(text.into()), named))
                },
                _ => None,
            }
        },
        _ => None,
    };
    let Some((pseudo, named)) = found else {
        input.reset(&before);
        return Ok(None);
    };
    let fits = match state.named {
        Named::Element | Named::Slotted | Named::Part => true,
        Named::Generated => matches!(&pseudo, Simple::Unseen(name) if **name == *"marker"),
        Named::Control | Named::Leaf => false,
    };
    if state.nested || !fits {
        return Err(custom(input, ParseErrorKind::Misplaced));
    }
    state.named = named;
    Ok(Some(pseudo))
}

fn named_pseudo_element<P>(name: String, double: bool) -> Option<(Simple<P>, Named)> {
    let generated = |pseudo, named| Some((Simple::Generated(pseudo), named));
    match &*name {
        "before" => return generated(GeneratedPseudo::Before, Named::Generated),
        "after" => return generated(GeneratedPseudo::After, Named::Generated),
        "first-letter" => return generated(GeneratedPseudo::FirstLetter, Named::Leaf),
        "first-line" => {},
        _ if !double => return None,
        "backdrop" => return generated(GeneratedPseudo::Backdrop, Named::Leaf),
        _ => {},
    }
    let named = if name.starts_with("-webkit-") || CONTROLS.contains(&&*name) {
        Named::Control
    } else if name == "first-line" || LEAVES.contains(&&*name) {
        Named::Leaf
    } else {
        return None;
    };
    Some((Simple::Unseen(name.into()), named))
}

pub(super) fn parse_pseudo_element<'i, P: PseudoClass>(
    input: &mut Parser<'i>,
    state: &mut State<'_, P>,
    simples: &mut Vec<Simple<P>>,
) -> Result<Combinator, Error> {
    let start = input.position();
    let name = match basic(input, |input| input.next_including_whitespace().cloned())? {
        Token::Function(name) => name,
        Token::Ident(name) => {
            return Err(custom(
                input,
                ParseErrorKind::UnsupportedPseudo(format!("::{name}")),
            ));
        },
        _ => return Err(unexpected(input, start)),
    };
    if state.nested || state.after_pseudo() {
        return Err(custom(input, ParseErrorKind::Misplaced));
    }
    let nested = state.nest();
    if name.eq_ignore_ascii_case("slotted") {
        let inner = input.parse_nested_block(|input| parse_compound_only(input, nested))?;
        simples.push(Simple::Slotted(Box::new(inner)));
        state.named = Named::Slotted;
        Ok(Combinator::SlotAssignment)
    } else if name.eq_ignore_ascii_case("part") {
        let names = input.parse_nested_block(|input| {
            let mut names = vec![Box::<str>::from(&*basic(input, |input| {
                input.expect_ident_cloned()
            })?)];
            while let Ok(name) = input.try_parse(|input| input.expect_ident_cloned()) {
                names.push((&*name).into());
            }
            Ok(names)
        })?;
        simples.push(Simple::Part(names));
        state.named = Named::Part;
        Ok(Combinator::Part)
    } else {
        Err(custom(
            input,
            ParseErrorKind::UnsupportedPseudo(format!("::{name}()")),
        ))
    }
}

fn parse_compound_only<'i, P: PseudoClass>(
    input: &mut Parser<'i>,
    mut state: State<'_, P>,
) -> Result<Selector<P>, Error> {
    let mut compounds = Vec::new();
    input.skip_whitespace();
    parse_compound(input, &mut state, &mut compounds, &mut Vec::new())?;
    input.skip_whitespace();
    Ok(Selector::new(compounds, Vec::new()))
}

pub(super) fn parse_pseudo_class<'i, P: PseudoClass>(
    input: &mut Parser<'i>,
    state: State<'_, P>,
) -> Result<Simple<P>, Error> {
    let start = input.position();
    let unsupported = |input: &Parser<'i>, name: &str| {
        custom(input, ParseErrorKind::UnsupportedPseudo(format!(":{name}")))
    };
    let edge = |kind| {
        Simple::Nth(Nth {
            kind,
            a: 0,
            b: 1,
            of: Vec::new(),
        })
    };
    let token = basic(input, |input| input.next_including_whitespace().cloned())?;
    if !state.takes_pseudo_classes() {
        return Err(custom(input, ParseErrorKind::Misplaced));
    }
    match token {
        Token::Ident(name) => {
            let lower = name.to_ascii_lowercase();
            let structural = match &*lower {
                "root" => Some(Simple::Root),
                "empty" => Some(Simple::Empty),
                "scope" => Some(Simple::Scope),
                "host" => Some(Simple::Host(None)),
                "first-child" => Some(edge(NthKind::Child)),
                "last-child" => Some(edge(NthKind::LastChild)),
                "first-of-type" => Some(edge(NthKind::OfType)),
                "last-of-type" => Some(edge(NthKind::LastOfType)),
                "only-child" => Some(Simple::Only { of_type: false }),
                "only-of-type" => Some(Simple::Only { of_type: true }),
                _ => None,
            };
            match structural {
                Some(_) if state.after_pseudo() => Err(custom(input, ParseErrorKind::Misplaced)),
                Some(simple) => Ok(simple),
                None => P::parse(&lower)
                    .map(Simple::State)
                    .ok_or_else(|| unsupported(input, &lower)),
            }
        },
        Token::Function(name) => {
            let lower = name.to_ascii_lowercase();
            let nested = state.nest();
            let nth = match &*lower {
                "nth-child" => Some(NthKind::Child),
                "nth-last-child" => Some(NthKind::LastChild),
                "nth-of-type" => Some(NthKind::OfType),
                "nth-last-of-type" => Some(NthKind::LastOfType),
                _ => None,
            };
            if (nth.is_some() || matches!(&*lower, "host" | "has")) && state.after_pseudo() {
                return Err(custom(input, ParseErrorKind::Misplaced));
            }
            input.parse_nested_block(|input| {
                if let Some(kind) = nth {
                    let (a, b) = basic(input, cssparser::parse_nth)?;
                    let of = if !kind.of_type()
                        && input
                            .try_parse(|input| input.expect_ident_matching("of"))
                            .is_ok()
                    {
                        parse_list(input, nested, false)?
                    } else {
                        Vec::new()
                    };
                    return Ok(Simple::Nth(Nth { kind, a, b, of }));
                }
                match &*lower {
                    "not" => Ok(Simple::Not(parse_list(input, nested, false)?)),
                    "is" => Ok(Simple::Is(parse_list(input, nested, !nested.strict)?)),
                    "where" => Ok(Simple::Where(parse_list(input, nested, !nested.strict)?)),
                    "has" if state.in_has => Err(custom(input, ParseErrorKind::Misplaced)),
                    "has" => {
                        let state = State {
                            in_has: true,
                            ..nested
                        };
                        parse_comma_separated(input, false, |input| {
                            parse_relative(input, state, |_| Simple::Anchor)
                                .map(|(selector, _)| selector)
                        })
                        .map(Simple::Has)
                    },
                    "host" => Ok(Simple::Host(Some(Box::new(parse_compound_only(
                        input, nested,
                    )?)))),
                    _ => P::parse_functional(&lower, input)
                        .map(Simple::State)
                        .ok_or_else(|| unsupported(input, &format!("{lower}()"))),
                }
            })
        },
        _ => Err(unexpected(input, start)),
    }
}
