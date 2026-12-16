// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::NodeId;
use std::collections::{HashMap, HashSet};

/// Lexer observations joined to the text nodes the tree builder actually
/// appended into, in DOM byte order. A merge can span disjoint source ranges.
#[derive(Clone, Default)]
pub struct HtmlTextSources {
    records: HashMap<NodeId, Vec<HtmlTokenRecord>>,
    unmapped: HashSet<NodeId>,
}

impl HtmlTextSources {
    /// One source occurrence key for each parser-created text node. This
    /// joins the two parses without mistaking script text for file text.
    pub fn origins(&self) -> impl Iterator<Item = (NodeId, Range<usize>)> + '_ {
        self.records
            .iter()
            .filter_map(|(&node, records)| Some((node, records.first()?.source.extent.clone()?)))
    }

    pub(super) fn record(&mut self, node: NodeId, text: &str, source: Option<TokenSource>) {
        if self.unmapped.contains(&node) {
            return;
        }
        let record = source
            .filter(|source| source.origin == TokenOrigin::Primary)
            .and_then(|source| {
                HtmlTokenRecord::observe(&Token::CharacterTokens(text.into()), &source)
            });
        if let Some(record) = record {
            self.records.entry(node).or_default().push(record);
        } else {
            self.records.remove(&node);
            self.unmapped.insert(node);
        }
    }

    pub fn map(
        &self,
        decoded: &MappedHtmlDocument,
        node: NodeId,
        live_value: &str,
    ) -> Option<HtmlTextMap> {
        HtmlTextMap::text(decoded, self.records.get(&node)?, live_value)
    }
}

#[derive(Clone, Debug)]
struct Segment {
    dom: Range<usize>,
    source: Range<usize>,
    piece: Range<usize>,
    editable: bool,
}

/// A caret at an original file offset and the token piece that owns it. An
/// offset inside a character reference cannot be edited as a literal byte.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HtmlTextPoint {
    pub byte: usize,
    pub piece: Range<usize>,
    pub editable: bool,
}

/// Map one live text node (or attribute) to the tokenizer pieces that fed it.
/// Offsets are UTF-8 bytes in the DOM, and physical bytes in the source file.
pub struct HtmlTextMap {
    dom: String,
    segments: Vec<Segment>,
}

impl HtmlTextMap {
    /// The caller supplies the text tokens joined to this live node. A script
    /// change, a parser adjustment, or an untracked token refuses the join.
    pub fn text<'a>(
        decoded: &MappedHtmlDocument,
        records: impl IntoIterator<Item = &'a HtmlTokenRecord>,
        live_value: &str,
    ) -> Option<Self> {
        let mut mapping = Self::new();
        let mut last_reference = None;
        let raw = decoded.document().source.as_str();
        for record in records {
            let LexicalValue::Text(value) = &record.value else {
                return None;
            };
            let mut extent = record.source.extent.clone()?;
            if record.kind == Kind::CharacterReference {
                if last_reference.as_ref() == Some(&extent) {
                    mapping.extend_reference(value)?;
                } else {
                    mapping.push_unit(decoded, extent.clone(), extent.clone(), value)?;
                }
                last_reference = Some(extent);
            } else {
                if value == "\n"
                    && raw.get(extent.clone()) == Some("\r")
                    && raw.as_bytes().get(extent.end) == Some(&b'\n')
                {
                    extent.end += 1;
                }
                mapping.push_literals(decoded, extent.clone(), extent, value)?;
                last_reference = None;
            }
        }
        (mapping.dom == live_value).then_some(mapping)
    }

    /// Attribute index is lexical: duplicate attributes have an index but
    /// never a live value to which their bytes can be joined.
    pub fn attribute(
        decoded: &MappedHtmlDocument,
        token: &HtmlTokenRecord,
        lexical_index: usize,
        live_value: &str,
    ) -> Option<Self> {
        let LexicalValue::Attributes(values) = &token.value else {
            return None;
        };
        let attr = token.source.attributes.get(lexical_index)?;
        if attr.dropped_duplicate {
            return None;
        }
        let kept = token.source.attributes[..lexical_index]
            .iter()
            .filter(|attr| !attr.dropped_duplicate)
            .count();
        if values.get(kept)? != live_value {
            return None;
        }
        let piece = attr.value.clone()?;
        let mut mapping = Self::new();
        let (mut source, mut dom) = (piece.start, 0);
        for reference in &attr.references {
            mapping.push_literals(
                decoded,
                source..reference.source.start,
                piece.clone(),
                live_value.get(dom..reference.value.start)?,
            )?;
            mapping.push_unit(
                decoded,
                reference.source.clone(),
                piece.clone(),
                live_value.get(reference.value.clone())?,
            )?;
            (source, dom) = (reference.source.end, reference.value.end);
        }
        mapping.push_literals(decoded, source..piece.end, piece, live_value.get(dom..)?)?;
        Some(mapping)
    }

    pub fn to_source(&self, byte: usize) -> Option<HtmlTextPoint> {
        if !self.dom.is_char_boundary(byte) {
            return None;
        }
        let segment = self
            .segments
            .iter()
            .find(|segment| segment.dom.contains(&byte))
            .or_else(|| self.segments.last().filter(|last| last.dom.end == byte))?;
        Some(HtmlTextPoint {
            byte: if byte == segment.dom.end {
                segment.source.end
            } else {
                segment.source.start
            },
            piece: segment.piece.clone(),
            editable: segment.editable && (byte == segment.dom.start || byte == segment.dom.end),
        })
    }

    pub fn to_dom(&self, byte: usize) -> Option<usize> {
        self.segments.iter().find_map(|unit| {
            if byte == unit.source.start {
                Some(unit.dom.start)
            } else if byte == unit.source.end {
                Some(unit.dom.end)
            } else {
                None
            }
        })
    }

    fn new() -> Self {
        Self {
            dom: String::new(),
            segments: Vec::new(),
        }
    }

    fn extend_reference(&mut self, scalar: &str) -> Option<()> {
        self.segments.last_mut()?.dom.end += scalar.len();
        self.dom.push_str(scalar);
        Some(())
    }

    fn push_unit(
        &mut self,
        decoded: &MappedHtmlDocument,
        raw: Range<usize>,
        piece: Range<usize>,
        value: &str,
    ) -> Option<()> {
        let source = decoded.original_range(raw)?;
        let piece = decoded.original_range(piece)?;
        self.segments.push(Segment {
            dom: self.dom.len()..self.dom.len() + value.len(),
            source: source.bytes,
            piece: piece.bytes,
            editable: source.editable,
        });
        self.dom.push_str(value);
        Some(())
    }

    fn push_literals(
        &mut self,
        decoded: &MappedHtmlDocument,
        range: Range<usize>,
        piece: Range<usize>,
        expected: &str,
    ) -> Option<()> {
        let raw = decoded.document().source.get(range.clone())?;
        let mut chars = raw.char_indices().peekable();
        let mut actual = expected.chars();
        while let Some((start, c)) = chars.next() {
            let (character, count) = if c == '\r' {
                let count = if chars.next_if(|(_, next)| *next == '\n').is_some() {
                    2
                } else {
                    1
                };
                ('\n', count)
            } else {
                let character = if c == '\0' && actual.as_str().starts_with('\u{fffd}') {
                    '\u{fffd}'
                } else {
                    c
                };
                (character, c.len_utf8())
            };
            if actual.next() != Some(character) {
                return None;
            }
            let start = range.start + start;
            self.push_unit(
                decoded,
                start..start + count,
                piece.clone(),
                character.encode_utf8(&mut [0; 4]),
            )?;
        }
        if raw.is_empty() && expected.is_empty() && range == piece {
            self.push_unit(decoded, range, piece, "")?;
        }
        actual.next().is_none().then_some(())
    }
}
