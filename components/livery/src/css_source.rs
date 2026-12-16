// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! CSS source pieces before shorthand expansion and value computation.

use std::ops::Range;

use cssparser::Parser;

use crate::cascade::{DeclarationError, DeclarationErrorKind, ParsedDeclaration};
use crate::css_comments::{CommentMap, strip_comments};

mod draft;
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

/// Source ranges are relative to the declaration-list input. In an inline
/// style these are the DOM attribute's decoded UTF-8 coordinates; only the
/// HTML adapter can project them through source entities and file encoding.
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
    // All callers pass borrows sliced from map.clean. In particular, we do
    // not search for the contents, which would conflate duplicate values.
    let start = slice.as_ptr().addr() - map.clean.as_ptr().addr();
    debug_assert!(start + slice.len() <= map.clean.len());
    map.project(start..start + slice.len())
}

pub(crate) fn sheet_ranges(original: &str, map: &CommentMap) -> Vec<RuleRanges> {
    rules_in_range(original, map, &map.clean, 0)
}

fn rules_in_range(
    original: &str,
    map: &CommentMap,
    mut input: &str,
    depth: usize,
) -> Vec<RuleRanges> {
    let mut rules = Vec::new();
    // The semantic lane currently supports only one level of groups. Keep
    // lexical provenance for other groups without unbounded recursion.
    if depth >= 128 {
        return rules;
    }
    loop {
        input = input.trim_start();
        if input.is_empty() {
            break;
        }
        let mut pieces = RuleRanges {
            prelude: 0..0,
            declarations: Vec::new(),
            children: Vec::new(),
        };
        if let Some(open) = find_open_brace(input, 0) {
            let prelude = input[..open].trim_end();
            pieces.prelude = project_slice(map, prelude);
            let Some(close) = find_close_brace(input, open) else {
                rules.push(pieces);
                break;
            };
            let body = &input[open + 1..close];
            match block_contents(prelude) {
                BlockContents::Rules => {
                    pieces.children = rules_in_range(original, map, body, depth + 1)
                },
                BlockContents::Declarations => {
                    let range = project_slice(map, body);
                    pieces.declarations = parse_declarations_with_ranges(&original[range.clone()]);
                    for declaration in &mut pieces.declarations {
                        declaration.ranges.offset_by(range.start);
                    }
                },
                BlockContents::Unsupported => {},
            }
            input = &input[close + 1..];
        } else if let Some(end) = find_statement_end(input, 0) {
            pieces.prelude = project_slice(map, input[..end].trim_end());
            input = &input[end + 1..];
        } else {
            pieces.prelude = project_slice(map, input.trim_end());
            input = "";
        }
        rules.push(pieces);
    }
    rules
}

impl DeclarationRanges {
    fn offset_by(&mut self, base: usize) {
        let offset = |span: &Range<usize>| base + span.start..base + span.end;
        self.name = offset(&self.name);
        self.value = offset(&self.value);
        self.priority = self.priority.as_ref().map(offset);
    }
}

enum BlockContents {
    Rules,
    Declarations,
    Unsupported,
}

fn block_contents(prelude: &str) -> BlockContents {
    let Some(keyword) = prelude.strip_prefix('@') else {
        return BlockContents::Declarations;
    };
    let keyword = keyword
        .split(|ch: char| !ch.is_ascii_alphabetic() && ch != '-')
        .next()
        .unwrap_or("");
    match keyword.to_ascii_lowercase().as_str() {
        "media" | "container" | "supports" | "keyframes" | "-webkit-keyframes" | "layer"
        | "scope" | "starting-style" => BlockContents::Rules,
        "font-face"
        | "page"
        | "counter-style"
        | "property"
        | "viewport"
        | "font-palette-values" => BlockContents::Declarations,
        _ => BlockContents::Unsupported,
    }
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

pub(crate) fn find_open_brace(input: &str, start: usize) -> Option<usize> {
    let mut quote = None;
    let mut escaped = false;
    for (offset, ch) in input[start..].char_indices() {
        if let Some(active_quote) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == active_quote {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '{' => return Some(start + offset),
            ';' => return None,
            _ => {},
        }
    }
    None
}

/// The semicolon that ends the statement at-rule starting at `start`,
/// outside any quoted string. A `{` first means it is a block rule.
pub(crate) fn find_statement_end(input: &str, start: usize) -> Option<usize> {
    let mut quote = None;
    let mut escaped = false;
    for (offset, ch) in input[start..].char_indices() {
        if let Some(active_quote) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == active_quote {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            ';' => return Some(start + offset),
            '{' => return None,
            _ => {},
        }
    }
    None
}

pub(crate) fn find_close_brace(input: &str, open: usize) -> Option<usize> {
    let mut depth = 1_u32;
    let mut quote = None;
    let mut escaped = false;
    for (offset, ch) in input[open + 1..].char_indices() {
        if let Some(active_quote) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == active_quote {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + 1 + offset);
                }
            },
            _ => {},
        }
    }
    None
}
