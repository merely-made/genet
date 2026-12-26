use cssparser::{ParseError, Parser, Token};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BlockScope {
    Sheet,
    Group,
    Nested,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BlockItem<'a> {
    Declarations(&'a str),
    Statement(&'a str),
    Rule { prelude: &'a str, body: &'a str },
    Stray(&'a str),
}

impl<'a> BlockItem<'a> {
    pub(crate) fn source(&self) -> &'a str {
        match self {
            Self::Declarations(source)
            | Self::Statement(source)
            | Self::Rule {
                prelude: source, ..
            }
            | Self::Stray(source) => source,
        }
    }
}

/// The declarations of a block without the rules between them.
pub(crate) fn own_declarations(body: &str) -> String {
    let items = block_items(body, BlockScope::Nested).into_iter();
    let declarations = items.filter_map(|item| match item {
        BlockItem::Declarations(source) => Some(source),
        _ => None,
    });
    declarations.collect::<Vec<_>>().join("; ")
}

pub(crate) fn block_items(input: &str, scope: BlockScope) -> Vec<BlockItem<'_>> {
    let mut items = Vec::new();
    let mut declarations: Option<(usize, usize)> = None;
    let mut parser = Parser::new(input);
    loop {
        if scope == BlockScope::Sheet {
            skip_html_comment_marks(&mut parser);
        }
        parser.skip_whitespace();
        let start = parser.position().byte_index();
        if start == input.len() {
            break;
        }
        let at_rule = input[start..].starts_with('@');
        let nested = scope == BlockScope::Nested;
        if nested && !at_rule && declares_a_block(&input[start..]) {
            let end = consume(&mut parser, true, false).0;
            declarations = Some((declarations.map_or(start, |run| run.0), end));
            continue;
        }
        let (end, body) = consume(&mut parser, nested || at_rule, true);
        let source = input[start..end].trim_end();
        let item = match body {
            Some((open, close)) => BlockItem::Rule {
                prelude: source,
                body: &input[open..close],
            },
            None if at_rule => BlockItem::Statement(source),
            None if nested && source.is_empty() => continue,
            None if nested => {
                declarations = Some((declarations.map_or(start, |run| run.0), end));
                continue;
            },
            None => BlockItem::Stray(source),
        };
        push_declarations(input, declarations.take(), &mut items);
        items.push(item);
    }
    push_declarations(input, declarations, &mut items);
    items
}

fn skip_html_comment_marks(parser: &mut Parser<'_>) {
    while parser
        .try_parse(|parser| match parser.next() {
            Ok(Token::CDO | Token::CDC) => Ok(()),
            _ => Err(()),
        })
        .is_ok()
    {}
}

fn push_declarations<'a>(
    input: &'a str,
    run: Option<(usize, usize)>,
    items: &mut Vec<BlockItem<'a>>,
) {
    if let Some((start, end)) = run {
        items.push(BlockItem::Declarations(input[start..end].trim_end()));
    }
}

fn declares_a_block(input: &str) -> bool {
    let mut parser = Parser::new(input);
    let Ok(custom) = parser.expect_ident().map(|name| name.starts_with("--")) else {
        return false;
    };
    parser.expect_colon().is_ok() && (custom || is_one_block(&mut parser))
}

fn is_one_block(parser: &mut Parser<'_>) -> bool {
    matches!(parser.next(), Ok(Token::CurlyBracketBlock))
        && matches!(
            parser.next(),
            Err(_) | Ok(Token::Semicolon | Token::Delim('!'))
        )
}

fn consume(
    parser: &mut Parser<'_>,
    ends_at_semicolon: bool,
    ends_at_block: bool,
) -> (usize, Option<(usize, usize)>) {
    loop {
        match parser.next_including_whitespace() {
            Err(_) => return (parser.position().byte_index(), None),
            Ok(Token::Semicolon) if ends_at_semicolon => {
                return (parser.position().byte_index() - 1, None);
            },
            Ok(Token::CurlyBracketBlock) if ends_at_block => {
                let open = parser.position().byte_index();
                let close = parser
                    .parse_nested_block(|body| {
                        while body.next().is_ok() {}
                        Ok::<_, ParseError<()>>(body.position().byte_index())
                    })
                    .unwrap_or(open);
                return (open - 1, Some((open, close)));
            },
            Ok(_) => {},
        }
    }
}
