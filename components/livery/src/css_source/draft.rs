// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::ops::Range;

use cssparser::{Parser, Token};

use crate::cascade::{DeclarationError, DeclarationErrorKind, Origin};
use crate::stylesheet::Stylesheet;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DraftDiagnostic {
    pub bytes: Range<usize>,
    pub message: String,
}

/// Ordinary stylesheet parsing recovers from malformed input. Before a live
/// draft can replace the last good sheet, check its structural boundaries and
/// refuse declarations newly made malformed or invalid by the edit.
pub fn stylesheet_draft_diagnostics(previous: &str, proposed: &str) -> Vec<DraftDiagnostic> {
    if previous == proposed {
        return Vec::new();
    }
    let mut diagnostics = structural_diagnostics(proposed);
    if !diagnostics.is_empty() {
        return diagnostics;
    }

    let old = Stylesheet::parse(previous, Origin::Author);
    let next = Stylesheet::parse(proposed, Origin::Author);
    let mut old_errors: Vec<_> = declaration_errors(&old).collect();
    let splice = changed_bytes(previous, proposed);
    for error in declaration_errors(&next) {
        if let Some(existing) = old_errors.iter().position(|old| old == &error) {
            old_errors.swap_remove(existing);
            continue;
        }
        diagnostics.push(DraftDiagnostic {
            bytes: splice.clone(),
            message: if error.value.is_empty() {
                format!("malformed declaration: {}", error.name)
            } else {
                format!("invalid declaration: {}: {}", error.name, error.value)
            },
        });
    }
    diagnostics
}

fn declaration_errors(sheet: &Stylesheet) -> impl Iterator<Item = &DeclarationError> {
    sheet
        .rules()
        .iter()
        .flat_map(|rule| &rule.declaration_block().errors)
        .filter(|error| {
            matches!(
                error.kind,
                DeclarationErrorKind::MalformedDeclaration | DeclarationErrorKind::InvalidValue
            )
        })
}

fn changed_bytes(previous: &str, proposed: &str) -> Range<usize> {
    let prefix = previous
        .chars()
        .zip(proposed.chars())
        .take_while(|(before, after)| before == after)
        .map(|(before, _)| before.len_utf8())
        .sum::<usize>();
    let suffix = previous[prefix..]
        .chars()
        .rev()
        .zip(proposed[prefix..].chars().rev())
        .take_while(|(before, after)| before == after)
        .map(|(after, _)| after.len_utf8())
        .sum::<usize>();
    prefix..proposed.len() - suffix
}

fn structural_diagnostics(css: &str) -> Vec<DraftDiagnostic> {
    let mut offset = 0;
    let mut stack = Vec::new();
    while offset < css.len() {
        // As in css_comments, read one raw token at a time: Parser otherwise
        // repairs unfinished nested blocks at EOF before we can inspect them.
        let mut parser = Parser::new(&css[offset..]);
        let Ok(token) = parser.next_including_whitespace_and_comments().cloned() else {
            break;
        };
        let end = offset + parser.position().byte_index();
        let raw = &css[offset..end];
        let problem = match token {
            Token::Comment(_) if raw.len() < 4 || !raw.ends_with("*/") => Some("unclosed comment"),
            Token::QuotedString(_) if !ends_unescaped(raw, raw.as_bytes()[0]) => {
                Some("unclosed string")
            },
            Token::BadString(_) => Some("unclosed string"),
            Token::UnquotedUrl(_) | Token::BadUrl(_) if !ends_unescaped(raw, b')') => {
                Some("unclosed url()")
            },
            Token::Function(_) | Token::ParenthesisBlock => {
                stack.push((b')', offset));
                None
            },
            Token::SquareBracketBlock => {
                stack.push((b']', offset));
                None
            },
            Token::CurlyBracketBlock => {
                stack.push((b'}', offset));
                None
            },
            Token::CloseParenthesis | Token::CloseSquareBracket | Token::CloseCurlyBracket => {
                (!stack
                    .pop()
                    .is_some_and(|(expected, _)| raw.as_bytes()[0] == expected))
                .then_some("unexpected closing delimiter")
            },
            _ => None,
        };
        if let Some(message) = problem {
            return vec![DraftDiagnostic {
                bytes: offset..end,
                message: message.into(),
            }];
        }
        offset = end;
    }
    stack
        .into_iter()
        .map(|(expected, offset)| DraftDiagnostic {
            bytes: offset..css.len(),
            message: format!("unclosed block: expected {}", char::from(expected)),
        })
        .collect()
}

fn ends_unescaped(raw: &str, delimiter: u8) -> bool {
    let mut bytes = raw.bytes().rev();
    if bytes.next() != Some(delimiter) || raw.len() < 2 {
        return false;
    }
    bytes.take_while(|byte| *byte == b'\\').count() % 2 == 0
}
