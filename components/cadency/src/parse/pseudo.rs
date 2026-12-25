use super::*;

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
        state.after_slotted = true;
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
        state.after_part = true;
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
    match basic(input, |input| input.next_including_whitespace().cloned())? {
        Token::Ident(name) => {
            let lower = name.to_ascii_lowercase();
            if state.after_slotted {
                return Err(custom(input, ParseErrorKind::Misplaced));
            }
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
                    _ => Err(unsupported(input, &format!("{lower}()"))),
                }
            })
        },
        _ => Err(unexpected(input, start)),
    }
}
