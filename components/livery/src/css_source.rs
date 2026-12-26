use std::ops::Range;

use cssparser::{Parser, Token};

use crate::at_rule::AtRuleName;
use crate::cascade::{DeclarationError, DeclarationErrorKind, ParsedDeclaration};
use crate::css_comments::{CommentMap, strip_comments};

mod blocks;
mod draft;
pub(crate) use blocks::{BlockItem, BlockScope, block_items, own_declarations};
pub use draft::{DraftDiagnostic, stylesheet_draft_diagnostics};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeclarationRanges {
    pub name: Range<usize>,
    pub value: Range<usize>,
    pub priority: Option<Range<usize>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthoredDeclaration {
    pub parsed: ParsedDeclaration,
    pub ranges: DeclarationRanges,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuleRanges {
    pub prelude: Range<usize>,
    pub declarations: Vec<AuthoredDeclaration>,
    pub children: Vec<RuleRanges>,
}

impl DeclarationRanges {
    pub(crate) fn project_in_sheet(&mut self, map: &CommentMap, base: usize) {
        let project = |span: &Range<usize>| map.project(base + span.start..base + span.end);
        self.name = project(&self.name);
        self.value = project(&self.value);
        self.priority = self.priority.as_ref().map(project);
    }
}

pub fn parse_declarations_with_ranges(input: &str) -> Vec<AuthoredDeclaration> {
    parse_declaration_syntax(input)
        .into_iter()
        .filter_map(Result::ok)
        .collect()
}

pub(crate) fn parse_declaration_syntax(
    input: &str,
) -> Vec<Result<AuthoredDeclaration, DeclarationError>> {
    let map = strip_comments(input);
    split_top_level(&map.clean, ';')
        .into_iter()
        .filter_map(|raw| {
            let declaration = raw.trim();
            if declaration.is_empty() {
                return None;
            }
            let colon = split_top_level(declaration, ':')
                .first()
                .map(|head| head.len())?;
            if colon == declaration.len() {
                return Some(Err(DeclarationError {
                    name: declaration.to_owned(),
                    value: String::new(),
                    kind: DeclarationErrorKind::MalformedDeclaration,
                }));
            }
            let raw_name = declaration[..colon].trim();
            let mut parser = Parser::new(raw_name);
            let name = parser
                .expect_ident_cloned()
                .ok()
                .filter(|_| parser.expect_exhausted().is_ok());
            let (value, priority) = split_priority(&declaration[colon + 1..]);
            let Some(name) = name.filter(|name| name.len() != 2 || !name.starts_with("--")) else {
                return Some(Err(DeclarationError {
                    name: raw_name.to_owned(),
                    value: value.to_owned(),
                    kind: DeclarationErrorKind::MalformedDeclaration,
                }));
            };
            let name = if name.starts_with("--") {
                name.to_string()
            } else {
                name.to_ascii_lowercase()
            };
            Some(Ok(AuthoredDeclaration {
                parsed: ParsedDeclaration {
                    name,
                    value: value.to_owned(),
                    important: priority.is_some(),
                },
                ranges: DeclarationRanges {
                    name: project_slice(&map, raw_name),
                    value: project_slice(&map, value),
                    priority: priority.map(|priority| project_slice(&map, priority)),
                },
            }))
        })
        .collect()
}

pub(crate) fn project_slice(map: &CommentMap, slice: &str) -> Range<usize> {
    let start = slice.as_ptr().addr() - map.clean.as_ptr().addr();
    debug_assert!(start + slice.len() <= map.clean.len());
    map.project(start..start + slice.len())
}

pub(crate) const MAX_RULE_DEPTH: usize = 128;

pub(crate) fn sheet_ranges(original: &str, map: &CommentMap) -> Vec<RuleRanges> {
    rules_in_range(original, map, &map.clean, BlockScope::Sheet, 0)
}

fn rules_in_range(
    original: &str,
    map: &CommentMap,
    input: &str,
    scope: BlockScope,
    depth: usize,
) -> Vec<RuleRanges> {
    if depth >= MAX_RULE_DEPTH {
        return Vec::new();
    }
    block_items(input, scope)
        .into_iter()
        .map(|item| match item {
            BlockItem::Declarations(source) => {
                let range = project_slice(map, source);
                RuleRanges {
                    prelude: range.start..range.start,
                    declarations: declarations_in_range(original, range),
                    children: Vec::new(),
                }
            },
            BlockItem::Statement(source) | BlockItem::Stray(source) => RuleRanges {
                prelude: project_slice(map, source),
                declarations: Vec::new(),
                children: Vec::new(),
            },
            BlockItem::Rule { prelude, body } => {
                let mut children = if has_known_contents(prelude) {
                    let inner = if is_group_rule(prelude) && scope != BlockScope::Nested {
                        BlockScope::Group
                    } else {
                        BlockScope::Nested
                    };
                    rules_in_range(original, map, body, inner, depth + 1)
                } else {
                    Vec::new()
                };
                let leads_with_declarations = children
                    .first()
                    .is_some_and(|first| first.prelude.is_empty());
                RuleRanges {
                    prelude: project_slice(map, prelude),
                    declarations: if leads_with_declarations {
                        children.remove(0).declarations
                    } else {
                        Vec::new()
                    },
                    children,
                }
            },
        })
        .collect()
}

fn declarations_in_range(original: &str, range: Range<usize>) -> Vec<AuthoredDeclaration> {
    let base = range.start;
    let mut declarations = parse_declarations_with_ranges(&original[range]);
    for declaration in &mut declarations {
        declaration.ranges.offset_by(base);
    }
    declarations
}

impl DeclarationRanges {
    fn offset_by(&mut self, base: usize) {
        let offset = |span: &Range<usize>| base + span.start..base + span.end;
        self.name = offset(&self.name);
        self.value = offset(&self.value);
        self.priority = self.priority.as_ref().map(offset);
    }
}

fn is_group_rule(prelude: &str) -> bool {
    AtRuleName::split(prelude)
        .0
        .is_some_and(AtRuleName::is_group)
}

fn has_known_contents(prelude: &str) -> bool {
    !prelude.starts_with('@')
        || AtRuleName::split(prelude)
            .0
            .is_some_and(AtRuleName::has_a_block)
}

pub(crate) fn is_declaration_value(value: &str) -> bool {
    let mut rest = value;
    let mut input = Parser::new(rest);
    let mut open = Vec::new();
    while let Ok(token) = input.next_including_whitespace_and_comments() {
        let closed_by = match token {
            Token::Function(_) | Token::ParenthesisBlock => Token::CloseParenthesis,
            Token::SquareBracketBlock => Token::CloseSquareBracket,
            Token::CurlyBracketBlock => Token::CloseCurlyBracket,
            Token::CloseParenthesis | Token::CloseSquareBracket | Token::CloseCurlyBracket => {
                if open.pop().as_ref() == Some(token) {
                    continue;
                }
                return false;
            },
            Token::BadUrl(_) | Token::BadString(_) => return false,
            Token::Semicolon | Token::Delim('!') if open.is_empty() => return false,
            _ => continue,
        };
        open.push(closed_by);
        rest = &rest[input.position().byte_index()..];
        input = Parser::new(rest);
    }
    true
}

fn split_priority(value: &str) -> (&str, Option<&str>) {
    let trimmed = value.trim();
    let parts = split_top_level(trimmed, '!');
    let Some(tail) = parts.last() else {
        return (trimmed, None);
    };
    if parts.len() > 1 && tail.trim().eq_ignore_ascii_case("important") {
        let bang = trimmed.len() - tail.len() - 1;
        (trimmed[..bang].trim_end(), Some(&trimmed[bang..]))
    } else {
        (trimmed, None)
    }
}

pub(crate) fn split_top_level(input: &str, delimiter: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut parser = Parser::new(input);
    while let Ok(token) = parser.next_including_whitespace_and_comments() {
        let found = match token {
            Token::Comma => ',',
            Token::Colon => ':',
            Token::Semicolon => ';',
            Token::Delim(character) => *character,
            _ => continue,
        };
        if found == delimiter {
            let end = parser.position().byte_index();
            parts.push(&input[start..end - delimiter.len_utf8()]);
            start = end;
        }
    }
    parts.push(&input[start..]);
    parts
}
