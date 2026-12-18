// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Search retained text in logical order, independently of line wrapping and paint order.

use std::borrow::Cow;
use std::hash::Hash;
use std::ops::{ControlFlow, Range};

use super::{TextDirective, TextFrame, TextRange};

struct LogicalText<Id> {
    text: String,
    segments: Vec<(usize, usize, Id)>,
}

impl<Id: Copy + Eq + Hash> TextFrame<Id> {
    fn logical_text(&self, sources: &[Id]) -> Option<LogicalText<Id>> {
        let mut logical = String::new();
        let mut segments = Vec::new();
        let mut previous_group = None;
        for source in sources {
            let text = self.text_values.get(source)?;
            let group = self.text_groups.get(source).copied();
            if !logical.is_empty() && previous_group != group {
                logical.push('\n');
            }
            let start = logical.len();
            logical.push_str(text);
            let end = logical.len();
            if start != end {
                segments.push((start, end, *source));
            }
            previous_group = group;
        }
        Some(LogicalText {
            text: logical,
            segments,
        })
    }

    // A start at an inline boundary belongs to the next source, an end to the
    // previous one. A separator inserted between groups has no source.
    fn source_range(&self, index: &LogicalText<Id>, bytes: Range<usize>) -> Option<TextRange<Id>> {
        let segments = &index.segments;
        let &(a, _, anchor_node) =
            segments.get(segments.partition_point(|&(_, end, _)| end <= bytes.start))?;
        let &(b, _, focus_node) =
            segments.get(segments.partition_point(|&(_, end, _)| end < bytes.end))?;
        if bytes.start < a || bytes.end <= b {
            return None;
        }
        Some(TextRange {
            anchor_node,
            anchor_offset: self.source_offset(anchor_node, bytes.start - a),
            focus_node,
            focus_offset: self.source_offset(focus_node, bytes.end - b),
        })
    }

    pub(crate) fn find_text_ranges(&self, needle: &str, match_case: bool) -> Vec<TextRange<Id>> {
        let mut ranges = Vec::new();
        let _ = self.visit_matches(needle, match_case, |range| {
            ranges.push(range);
            ControlFlow::<()>::Continue(())
        });
        ranges
    }

    pub(crate) fn find_text_range(&self, needle: &str) -> Option<TextRange<Id>> {
        self.visit_matches(needle, false, ControlFlow::Break)
            .break_value()
    }

    /// A phrase may cross inline elements, but never an unrelated block.
    /// Text-target queries stop after the first hit, while Find collects them all.
    fn visit_matches<B>(
        &self,
        needle: &str,
        match_case: bool,
        mut visit: impl FnMut(TextRange<Id>) -> ControlFlow<B>,
    ) -> ControlFlow<B> {
        if needle.is_empty() {
            return ControlFlow::Continue(());
        }
        let needle = if match_case {
            Cow::Borrowed(needle)
        } else {
            Cow::Owned(
                needle
                    .chars()
                    .flat_map(char::to_lowercase)
                    .collect::<String>(),
            )
        };
        for sources in self
            .text_order
            .chunk_by(|a, b| self.text_groups.get(a) == self.text_groups.get(b))
        {
            let Some(mut index) = self.logical_text(sources) else {
                continue;
            };
            let mut boundaries = Vec::new();
            if !match_case && index.text.is_ascii() {
                index.text.make_ascii_lowercase();
            } else if !match_case {
                // Lowercasing may change UTF-8 width or expand one character.
                // Only accept matches whose two ends are original boundaries.
                let mut lower = String::with_capacity(index.text.len());
                for (byte, ch) in index.text.char_indices() {
                    boundaries.push((lower.len(), byte));
                    lower.extend(ch.to_lowercase());
                }
                boundaries.push((lower.len(), index.text.len()));
                index.text = lower;
            }
            let original = |byte| {
                if boundaries.is_empty() {
                    return Some(byte);
                }
                boundaries
                    .binary_search_by_key(&byte, |p| p.0)
                    .ok()
                    .map(|i| boundaries[i].1)
            };
            for (start, matched) in index.text.match_indices(needle.as_ref()) {
                if let (Some(start), Some(end)) = (original(start), original(start + matched.len()))
                    && let Some(range) = self.source_range(&index, start..end)
                {
                    visit(range)?;
                }
            }
        }
        ControlFlow::Continue(())
    }

    /// Resolve a parsed URL Text Directive against the retained logical text.
    ///
    /// Text sources in one retained inline group stay contiguous. A group
    /// boundary contributes a newline, which lets range ends and context cross
    /// blocks through whitespace without allowing one directive term to bridge
    /// non-whitespace content that Livery never shaped together.
    pub(crate) fn find_text_directive_range(
        &self,
        directive: &TextDirective,
    ) -> Option<TextRange<Id>> {
        let index = self.logical_text(&self.text_order)?;
        let logical = index.text.as_str();
        if logical.is_empty() {
            return None;
        }

        let whitespace = |character: char| character.is_whitespace();
        let has_prefix = |start: usize| {
            directive.prefix.as_ref().is_none_or(|prefix| {
                logical[..start]
                    .trim_end_matches(whitespace)
                    .ends_with(prefix)
            })
        };
        let has_suffix = |end: usize| {
            directive.suffix.as_ref().is_none_or(|suffix| {
                logical[end..]
                    .trim_start_matches(whitespace)
                    .starts_with(suffix)
            })
        };

        let mut search_start = 0;
        while search_start < logical.len() {
            let relative = logical[search_start..].find(&directive.start)?;
            let range_start = search_start + relative;
            let after_start = range_start + directive.start.len();
            if has_prefix(range_start) {
                let range_end = match directive.end.as_deref() {
                    Some(end_term) => {
                        let mut end_search_start = after_start;
                        let mut found = None;
                        while end_search_start < logical.len() {
                            let Some(relative_end) = logical[end_search_start..].find(end_term)
                            else {
                                break;
                            };
                            let end_start = end_search_start + relative_end;
                            let end = end_start + end_term.len();
                            if has_suffix(end) {
                                found = Some(end);
                                break;
                            }
                            end_search_start = next_char_boundary(logical, end_start);
                        }
                        found
                    },
                    None => has_suffix(after_start).then_some(after_start),
                };
                if let Some(range_end) = range_end
                    && let Some(range) = self.source_range(&index, range_start..range_end)
                {
                    return Some(range);
                }
            }
            search_start = next_char_boundary(logical, range_start);
        }
        None
    }

    fn source_offset(&self, source: Id, display: usize) -> usize {
        self.password_offsets
            .get(&source)
            .map_or(display, |offsets| offsets.source_offset(display))
    }
}

fn next_char_boundary(text: &str, index: usize) -> usize {
    index
        .checked_add(text[index..].chars().next().map_or(1, char::len_utf8))
        .unwrap_or(text.len())
        .min(text.len())
}
