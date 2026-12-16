// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Project HTML tokenizer provenance back through the original file encoding.

use std::ops::Range;

use html5ever::tokenizer::states::AttrValueKind;
use html5ever::tokenizer::{TagKind, Token, TokenOrigin, TokenSource};
pub use source_splice::SourceFileKey;
use source_splice::{Piece, PieceOrigin, PieceRole, Quote};

use crate::html_source::MappedHtmlDocument;

mod elements;
mod intentions;
mod live;
mod text_map;
pub use elements::{
    HtmlElementOrigin, HtmlElementSource, HtmlElementSources, ScriptFreeHtml,
    parse_script_free_html,
};
pub use live::{LiveHtmlSourceCapture, LiveHtmlSourceSnapshot};
pub use text_map::{HtmlTextMap, HtmlTextPoint, HtmlTextSources};

#[derive(Clone, Debug, Eq, PartialEq)]
enum Kind {
    StartTag,
    EndTag,
    Comment,
    Doctype,
    Text,
    CharacterReference,
    RawText,
}

/// One lexical observation made before the tree builder consumed its token.
/// Selectable live objects also need the parser-operation-to-node map.
#[derive(Clone, Debug)]
pub struct HtmlTokenRecord {
    kind: Kind,
    source: TokenSource,
    value: LexicalValue,
}

#[derive(Clone, Debug)]
enum LexicalValue {
    None,
    Text(String),
    Attributes(Vec<String>),
}

impl HtmlTokenRecord {
    pub fn observe(token: &Token, source: &TokenSource) -> Option<Self> {
        let kind = match token {
            Token::TagToken(tag) => match tag.kind {
                TagKind::StartTag => Kind::StartTag,
                TagKind::EndTag => Kind::EndTag,
            },
            Token::CommentToken(_) => Kind::Comment,
            Token::DoctypeToken(_) => Kind::Doctype,
            Token::CharacterTokens(_) | Token::NullCharacterToken => {
                if source.character_reference {
                    Kind::CharacterReference
                } else if source.raw_text {
                    Kind::RawText
                } else {
                    Kind::Text
                }
            },
            Token::ParseError(_) | Token::EOFToken => return None,
        };
        let value = match token {
            Token::CharacterTokens(text) => LexicalValue::Text(text.to_string()),
            Token::NullCharacterToken => LexicalValue::Text("\0".into()),
            Token::TagToken(tag) => LexicalValue::Attributes(
                tag.attrs
                    .iter()
                    .map(|attr| attr.value.to_string())
                    .collect(),
            ),
            _ => LexicalValue::None,
        };
        Some(Self {
            kind,
            source: source.clone(),
            value,
        })
    }

    fn has_same_extent(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.source.origin == other.source.origin
            && self.source.extent == other.source.extent
            && self.source.tag_name == other.source.tag_name
            && self.source.attributes.len() == other.source.attributes.len()
            && self
                .source
                .attributes
                .iter()
                .zip(&other.source.attributes)
                .all(|(a, b)| {
                    a.name == b.name
                        && a.value == b.value
                        && a.quote == b.quote
                        && a.references == b.references
                })
    }
}

const DIVERGENCE: &str = "live parser diverged from the script-free parse";
const UNMAPPED: &str = "token has no exact primary byte range";

/// Compare against the script-free token stream once. Inserted-only text is
/// not part of either file, but a mixed token consumes primary input in a new
/// way and ends the join permanently, even if the later tokens line up again.
pub struct HtmlSourceJoin<'a> {
    script_free: std::slice::Iter<'a, HtmlTokenRecord>,
    first_difference: Option<usize>,
    live_index: usize,
}

impl<'a> HtmlSourceJoin<'a> {
    pub fn new(script_free: &'a [HtmlTokenRecord]) -> Self {
        Self {
            script_free: script_free.iter(),
            first_difference: None,
            live_index: 0,
        }
    }

    pub fn first_difference(&self) -> Option<usize> {
        self.first_difference
    }

    pub fn project(
        &mut self,
        live: &HtmlTokenRecord,
        file: SourceFileKey,
        decoded: &MappedHtmlDocument,
        pieces: &mut Vec<Piece>,
    ) {
        let index = self.live_index;
        self.live_index += 1;
        if live.source.origin == TokenOrigin::Inserted {
            return;
        }
        if self.first_difference.is_none()
            && (live.source.origin == TokenOrigin::Mixed
                || !self
                    .script_free
                    .next()
                    .is_some_and(|dry| live.has_same_extent(dry)))
        {
            self.first_difference = Some(index);
        }
        live.project_pieces(
            file,
            decoded,
            self.first_difference.map(|_| DIVERGENCE),
            None,
            pieces,
        );
    }
}

impl HtmlTokenRecord {
    /// Append physical file pieces in lexical order. Separators, delimiters,
    /// and a BOM remain untouched gaps in the same file coordinates.
    pub fn project_script_free(
        &self,
        file: SourceFileKey,
        decoded: &MappedHtmlDocument,
        pieces: &mut Vec<Piece>,
    ) {
        self.project_with_tree_name(file, decoded, None, pieces);
    }

    fn project_with_tree_name(
        &self,
        file: SourceFileKey,
        decoded: &MappedHtmlDocument,
        tree_name: Option<&str>,
        pieces: &mut Vec<Piece>,
    ) {
        if self.source.origin != TokenOrigin::Inserted {
            let name_adjustment = tree_name
                .filter(|tree_name| {
                    self.source
                        .tag_name
                        .as_ref()
                        .and_then(|name| decoded.document().source.get(name.clone()))
                        .is_some_and(|source_name| {
                            source_name.to_ascii_lowercase().as_str() != *tree_name
                        })
                })
                .map(|_| "foreign element name adjusted by tree construction");
            self.project_pieces(file, decoded, None, name_adjustment, pieces);
        }
    }

    fn project_pieces(
        &self,
        file: SourceFileKey,
        decoded: &MappedHtmlDocument,
        unavailable: Option<&str>,
        name_adjustment: Option<&str>,
        pieces: &mut Vec<Piece>,
    ) {
        let mut push = |role, span: Option<Range<usize>>, adjustment: Option<&str>| {
            let origin = match unavailable {
                Some(reason) => PieceOrigin::Unmapped {
                    reason: reason.into(),
                },
                None => span
                    .and_then(|span| decoded.original_range(span))
                    .map_or_else(
                        || PieceOrigin::Unmapped {
                            reason: UNMAPPED.into(),
                        },
                        |mapped| PieceOrigin::Source {
                            bytes: mapped.bytes,
                            tree_difference: adjustment
                                .or((!mapped.editable).then_some("uneditable input encoding"))
                                .map(Into::into),
                        },
                    ),
            };
            let piece = Piece { file, role, origin };
            // A named reference can supply two scalar tokens from one set of
            // bytes. Keep a single lexical occurrence for both.
            if role != PieceRole::HtmlCharRef
                || !matches!(piece.origin, PieceOrigin::Source { .. })
                || pieces.last() != Some(&piece)
            {
                pieces.push(piece);
            }
        };
        let extent = self.source.extent.clone();
        match self.kind {
            Kind::StartTag | Kind::EndTag => {
                let role = if self.kind == Kind::StartTag {
                    PieceRole::HtmlStartTagName
                } else {
                    PieceRole::HtmlEndTagName
                };
                push(role, self.source.tag_name.clone(), name_adjustment);
                for attr in &self.source.attributes {
                    let difference = attr
                        .dropped_duplicate
                        .then_some("duplicate attribute dropped");
                    push(PieceRole::HtmlAttrName, attr.name.clone(), difference);
                    if let Some(quote) = attr.quote {
                        let quote = match quote {
                            AttrValueKind::SingleQuoted => Quote::Single,
                            AttrValueKind::DoubleQuoted => Quote::Double,
                            AttrValueKind::Unquoted => Quote::Unquoted,
                        };
                        push(
                            PieceRole::HtmlAttrValue { quote },
                            attr.value.clone(),
                            difference,
                        );
                    }
                }
            },
            Kind::Comment => push(PieceRole::HtmlComment, extent, None),
            Kind::Text => push(PieceRole::HtmlText, extent, None),
            Kind::CharacterReference => push(PieceRole::HtmlCharRef, extent, None),
            Kind::RawText => push(PieceRole::HtmlRawText, extent, None),
            Kind::Doctype => push(PieceRole::HtmlDoctype, extent, None),
        }
    }
}
