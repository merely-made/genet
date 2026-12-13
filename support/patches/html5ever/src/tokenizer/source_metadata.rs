// SPDX-License-Identifier: MIT OR Apache-2.0

use std::ops::Range;
use std::rc::Rc;

use super::source_buffer::Positions;
use super::states::{AttrValueKind, State};
use super::{Token, TokenSink, Tokenizer};

/// Provenance in the primary, decoded UTF-8 stream. `None` marks input that
/// tokenized across an insertion, or whose origin is not recoverable.
#[derive(Clone, Debug)]
pub struct TokenSource {
    pub extent: Option<Range<usize>>,
    pub origin: TokenOrigin,
    pub tag_name: Option<Range<usize>>,
    pub attributes: Vec<AttributeSource>,
    pub character_reference: bool,
    pub raw_text: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TokenOrigin {
    Primary,
    Inserted,
    Mixed,
    Unmapped,
}

#[cfg(test)]
mod tests;

#[derive(Clone, Debug)]
pub struct AttributeSource {
    pub name: Option<Range<usize>>,
    pub value: Option<Range<usize>>,
    pub quote: Option<AttrValueKind>,
    pub dropped_duplicate: bool,
    pub references: Vec<AttributeReferenceSource>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttributeReferenceSource {
    /// In the primary decoded HTML stream.
    pub source: Range<usize>,
    /// In the tokenizer's decoded attribute value.
    pub value: Range<usize>,
}

#[derive(Default)]
pub(super) struct Tracking {
    pub(super) positions: Option<Rc<Positions>>,
    markup: Option<usize>,
    tag_name: Option<Range<usize>>,
    attribute: Option<AttributeTracker>,
    attributes: Vec<AttributeSource>,
    text: Option<Range<usize>>,
    reference: Option<usize>,
}

struct AttributeTracker {
    name: Range<usize>,
    value: Option<Range<usize>>,
    quote: Option<AttrValueKind>,
    references: Vec<AttributeReferenceSource>,
}

impl<Sink: TokenSink> Tokenizer<Sink> {
    pub(super) fn source_markup_start(&self) {
        let mut source = self.source.borrow_mut();
        source.markup = source
            .positions
            .as_ref()
            .and_then(|positions| positions.cursor().checked_sub(1));
    }

    pub(super) fn source_attribute_start(&self) {
        let mut source = self.source.borrow_mut();
        if let Some(positions) = &source.positions {
            let end = positions.cursor();
            let start = end - self.current_char.get().len_utf8();
            source.attribute = Some(AttributeTracker {
                name: start..end,
                value: None,
                quote: None,
                references: Vec::new(),
            });
        }
    }

    pub(super) fn source_discard_tag(&self) {
        let mut source = self.source.borrow_mut();
        source.tag_name = None;
        source.attribute = None;
        source.attributes.clear();
    }

    pub(super) fn source_tag_start(&self) {
        let mut source = self.source.borrow_mut();
        if let Some(positions) = &source.positions {
            let end = positions.cursor();
            source.tag_name = Some(end - self.current_char.get().len_utf8()..end);
        }
    }

    pub(super) fn source_tag_name_end(&self) {
        let mut source = self.source.borrow_mut();
        if let Some((end, name)) = source
            .positions
            .as_ref()
            .map(|pos| pos.cursor())
            .zip(source.tag_name.as_mut())
        {
            name.end = end;
        }
    }

    pub(super) fn source_name_end(&self) {
        let mut source = self.source.borrow_mut();
        if let Some((end, attr)) = source
            .positions
            .as_ref()
            .map(|pos| pos.cursor())
            .zip(source.attribute.as_mut())
        {
            attr.name.end = end;
        }
    }

    pub(super) fn source_value_start(&self, quote: AttrValueKind) {
        let mut source = self.source.borrow_mut();
        if let Some((start, attr)) = source
            .positions
            .as_ref()
            .map(|pos| pos.cursor())
            .zip(source.attribute.as_mut())
        {
            attr.value = Some(start..start);
            attr.quote = Some(quote);
        }
    }

    pub(super) fn source_value_end(&self, trailing_bytes: usize) {
        let mut source = self.source.borrow_mut();
        let end = source
            .positions
            .as_ref()
            .map(|pos| pos.cursor() - trailing_bytes);
        if let Some((end, value)) = end.zip(
            source
                .attribute
                .as_mut()
                .and_then(|attr| attr.value.as_mut()),
        ) {
            value.end = end;
        }
    }

    pub(super) fn source_attribute_finish(&self, dropped_duplicate: bool) {
        let mut source = self.source.borrow_mut();
        let Some(attr) = source.attribute.take() else {
            return;
        };
        let Some(positions) = &source.positions else {
            return;
        };
        let name = positions.primary_range(attr.name);
        let value = attr.value.and_then(|span| positions.primary_range(span));
        source.attributes.push(AttributeSource {
            name,
            value,
            quote: attr.quote,
            dropped_duplicate,
            references: attr.references,
        });
    }

    pub(super) fn source_reference_start(&self) {
        let mut source = self.source.borrow_mut();
        source.reference = source
            .positions
            .as_ref()
            .and_then(|positions| positions.cursor().checked_sub(1));
    }

    pub(super) fn source_reference_end(&self) {
        self.source.borrow_mut().reference = None;
    }

    pub(super) fn source_attribute_reference(&self, chars: &[char]) {
        let mut tracking = self.source.borrow_mut();
        let Some(positions) = &tracking.positions else {
            return;
        };
        let Some(start) = tracking.reference else {
            return;
        };
        let Some(source) = positions.primary_range(start..positions.cursor()) else {
            return;
        };
        let Some(attr) = tracking.attribute.as_mut() else {
            return;
        };
        let start = self.current_attr_value.borrow().len();
        let end = start
            + chars
                .iter()
                .map(|character| character.len_utf8())
                .sum::<usize>();
        attr.references.push(AttributeReferenceSource {
            source,
            value: start..end,
        });
    }

    pub(super) fn source_cdata_start(&self) {
        let mut source = self.source.borrow_mut();
        source.markup = source.positions.as_ref().map(|pos| pos.cursor());
    }

    // CRLF normalization means the buffered CDATA length is not its source
    // length. Exclude the closing delimiter, or a separately emitted NUL.
    pub(super) fn source_cdata_text(&self, trailing: usize) {
        let mut source = self.source.borrow_mut();
        if let (Some(start), Some(pos)) = (source.markup, &source.positions) {
            let cursor = pos.cursor();
            source.text = cursor.checked_sub(trailing).map(|end| start..end);
            source.markup = Some(cursor);
        }
    }

    pub(super) fn source_text(&self, bytes: usize) {
        use super::states::{RawKind::ScriptDataEscaped, ScriptEscapeKind::DoubleEscaped};
        let mut source = self.source.borrow_mut();
        let Some(positions) = &source.positions else {
            return;
        };
        if source.text.is_some() {
            return; // The CDATA buffer has an explicit range.
        }
        let cursor = positions.cursor();
        if let Some(start) = source.reference {
            source.text = Some(start..cursor);
            return;
        }
        let state = self.state.get();
        // An unsuccessful tag probe emits the buffered ASCII prefix while
        // the cursor already includes lookahead. Advance the prefix itself,
        // never the lookahead. In double-escaped script data the '<' has
        // already been emitted and only the current slash is outstanding.
        if matches!(
            state,
            State::TagOpen
                | State::EndTagOpen
                | State::RawLessThanSign(_)
                | State::RawEndTagOpen(_)
                | State::RawEndTagName(_)
        ) && state != State::RawLessThanSign(ScriptDataEscaped(DoubleEscaped))
        {
            if let Some(start) = source.markup {
                let end = start + bytes;
                if end <= cursor {
                    source.text = Some(start..end);
                    source.markup = Some(end);
                }
            }
        } else {
            source.text = cursor.checked_sub(bytes).map(|start| start..cursor);
        }
    }

    pub(super) fn token_source(&self, token: &Token) -> Option<TokenSource> {
        let mut source = self.source.borrow_mut();
        let positions = source.positions.clone()?;
        let mut attributes = Vec::new();
        let mut tag_name = None;
        let mut character_reference = false;
        let mut raw_text = false;
        let logical = match token {
            Token::TagToken(_) => {
                attributes = std::mem::take(&mut source.attributes);
                tag_name = source
                    .tag_name
                    .take()
                    .and_then(|range| positions.primary_range(range));
                source.markup.take().map(|start| start..positions.cursor())
            },
            Token::CommentToken(_) | Token::DoctypeToken(_) => {
                source.markup.take().map(|start| start..positions.cursor())
            },
            Token::CharacterTokens(_) | Token::NullCharacterToken => {
                character_reference = source.reference.is_some();
                use super::states::RawKind::Rcdata;
                raw_text = match self.state.get() {
                    State::RawData(kind)
                    | State::RawLessThanSign(kind)
                    | State::RawEndTagOpen(kind)
                    | State::RawEndTagName(kind) => kind != Rcdata,
                    State::Plaintext
                    | State::ScriptDataEscapeStart(_)
                    | State::ScriptDataEscapeStartDash
                    | State::ScriptDataEscapedDash(_)
                    | State::ScriptDataEscapedDashDash(_)
                    | State::ScriptDataDoubleEscapeEnd => true,
                    _ => false,
                };
                source.text.take()
            },
            Token::ParseError(_) => return None,
            Token::EOFToken => {
                return Some(TokenSource {
                    extent: positions.primary_end().map(|position| position..position),
                    origin: TokenOrigin::Primary,
                    tag_name: None,
                    attributes,
                    character_reference,
                    raw_text,
                });
            },
        };
        let extent = logical
            .clone()
            .and_then(|range| positions.primary_range(range));
        let origin = match (extent.is_some(), logical) {
            (true, _) => TokenOrigin::Primary,
            (false, Some(range)) if positions.has_primary(&range) => TokenOrigin::Mixed,
            (false, Some(_)) => TokenOrigin::Inserted,
            (false, None) => TokenOrigin::Unmapped,
        };
        Some(TokenSource {
            extent,
            origin,
            tag_name,
            attributes,
            character_reference,
            raw_text,
        })
    }
}
