// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Remove CSS comments without changing the surrounding token stream.

use std::ops::Range;

use cssparser::{Parser, Token, TokenSerializationType};

struct CommentEdit {
    range: Range<usize>,
    replacement: &'static str,
}

fn finish_comments(
    pending: &mut Vec<Range<usize>>,
    previous: TokenSerializationType,
    next: TokenSerializationType,
    edits: &mut Vec<CommentEdit>,
) {
    let separator_needed = previous.needs_separator_when_before(next);
    for (index, range) in pending.drain(..).enumerate() {
        edits.push(CommentEdit {
            range,
            replacement: if index == 0 && separator_needed {
                "/**/"
            } else {
                ""
            },
        });
    }
}

fn next_token(input: &str) -> Option<(usize, TokenSerializationType, bool)> {
    let mut parser = Parser::new(input);
    let token = parser.next_including_whitespace_and_comments().ok()?;
    let kind = token.serialization_type();
    let is_comment = matches!(token, Token::Comment(_));
    Some((parser.position().byte_index(), kind, is_comment))
}

fn comment_edits(css: &str, edits: &mut Vec<CommentEdit>) {
    let mut previous = TokenSerializationType::Nothing;
    let mut pending = Vec::new();
    let mut offset = 0;
    while offset < css.len() {
        // One parser per token lets cssparser's tokenizer identify strings,
        // URLs, comments, and escapes without its Parser skipping nested
        // blocks on the next call. Closers are ordinary root-level tokens.
        let Some((consumed, kind, is_comment)) = next_token(&css[offset..]) else {
            break;
        };
        if consumed == 0 {
            break;
        }
        let start = offset;
        offset += consumed;
        if is_comment {
            pending.push(start..offset);
            continue;
        }

        finish_comments(&mut pending, previous, kind, edits);
        previous = kind;
    }
    finish_comments(
        &mut pending,
        previous,
        TokenSerializationType::Nothing,
        edits,
    );
}

pub(crate) fn without_comments(css: &str) -> String {
    strip_comments(css).clean
}

pub(crate) struct CommentMap {
    pub clean: String,
    edits: Vec<MappedEdit>,
}

struct MappedEdit {
    clean: Range<usize>,
    original: Range<usize>,
}

pub(crate) fn strip_comments(css: &str) -> CommentMap {
    let mut edits = Vec::new();
    comment_edits(css, &mut edits);

    let mut clean = String::with_capacity(css.len());
    let mut mapped = Vec::with_capacity(edits.len());
    let mut cursor = 0;
    for edit in edits {
        clean.push_str(&css[cursor..edit.range.start]);
        let start = clean.len();
        clean.push_str(edit.replacement);
        cursor = edit.range.end;
        mapped.push(MappedEdit {
            clean: start..clean.len(),
            original: edit.range,
        });
    }
    clean.push_str(&css[cursor..]);
    CommentMap {
        clean,
        edits: mapped,
    }
}

impl CommentMap {
    /// Inverse image of a span in the cleaned text. Keep comments within the
    /// span, but not a deleted comment exactly on one of its boundaries.
    pub(crate) fn project(&self, cleaned: Range<usize>) -> Range<usize> {
        let start = self.project_boundary(cleaned.start, true);
        if cleaned.is_empty() {
            return start..start;
        }
        start..self.project_boundary(cleaned.end, false)
    }

    fn project_boundary(&self, offset: usize, before_text: bool) -> usize {
        let index = self.edits.partition_point(|edit| {
            edit.clean.end < offset || (before_text && edit.clean.end == offset)
        });
        if let Some(edit) = self
            .edits
            .get(index)
            .filter(|edit| edit.clean.start <= offset)
        {
            if offset == edit.clean.start || (before_text && offset < edit.clean.end) {
                return edit.original.start;
            }
            return edit.original.end;
        }
        self.edits
            .get(index.wrapping_sub(1))
            .map_or(offset, |previous| {
                previous.original.end + (offset - previous.clean.end)
            })
    }
}
