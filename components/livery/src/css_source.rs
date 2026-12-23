use std::ops::Range;

use cssparser::Parser;

use crate::cascade::{DeclarationError, DeclarationErrorKind, ParsedDeclaration};
use crate::css_comments::{CommentMap, strip_comments};

mod blocks;
mod draft;
pub(crate) use blocks::{BlockItem, BlockScope, block_items};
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
                    let inner = if is_group_rule(prelude) {
                        scope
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
    prelude.strip_prefix('@').is_some_and(|keyword| {
        let name = keyword
            .split(|ch: char| !ch.is_ascii_alphabetic() && ch != '-')
            .next()
            .unwrap_or("");
        ["media", "container", "supports", "layer", "scope", "starting-style"]
            .iter()
            .any(|group| name.eq_ignore_ascii_case(group))
    })
}

fn has_known_contents(prelude: &str) -> bool {
    let Some(keyword) = prelude.strip_prefix('@') else {
        return true;
    };
    let keyword = keyword
        .split(|ch: char| !ch.is_ascii_alphabetic() && ch != '-')
        .next()
        .unwrap_or("");
    matches!(
        keyword.to_ascii_lowercase().as_str(),
        "media"
            | "container"
            | "supports"
            | "keyframes"
            | "-webkit-keyframes"
            | "layer"
            | "scope"
            | "starting-style"
            | "font-face"
            | "page"
            | "counter-style"
            | "property"
            | "viewport"
            | "font-palette-values"
    )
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
    let mut depth = 0_u32;
    let mut quote = None;
    let mut escaped = false;
    for (index, ch) in input.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if let Some(active_quote) = quote {
            if ch == '\\' {
                escaped = true;
            } else if ch == active_quote {
                quote = None;
            }
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '\'' | '"' => quote = Some(ch),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if ch == delimiter && depth == 0 => {
                parts.push(&input[start..index]);
                start = index + ch.len_utf8();
            },
            _ => {},
        }
    }
    parts.push(&input[start..]);
    parts
}
