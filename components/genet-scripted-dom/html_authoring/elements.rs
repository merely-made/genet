// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use html5ever::tree_builder::{ElementOrigin, ElementSourceEvent};

use super::*;
use crate::{
    NodeId, ScriptedDom,
    parser::{DocumentParser, DomAccess, ParsePause, ParserPolicy},
};
use layout_dom_api::{LayoutDom, NodeKind};

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum HtmlElementOrigin {
    Token {
        start: Range<usize>,
    },
    Implied {
        reason: &'static str,
        at: Option<usize>,
    },
    Written,
    Unmapped,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HtmlElementSource {
    pub origin: HtmlElementOrigin,
    pub end_tag: Option<Range<usize>>,
    pub implied_end: Option<usize>,
}

#[derive(Clone, Default)]
pub struct HtmlElementSources(HashMap<NodeId, HtmlElementSource>);

impl HtmlElementSources {
    pub fn get(&self, node: NodeId) -> Option<&HtmlElementSource> {
        self.0.get(&node)
    }

    pub fn iter(&self) -> impl Iterator<Item = (NodeId, &HtmlElementSource)> {
        self.0.iter().map(|(&node, source)| (node, source))
    }

    pub fn record(
        &mut self,
        decoded: &MappedHtmlDocument,
        node: NodeId,
        event: ElementSourceEvent,
    ) {
        let offset = |position| Some(decoded.original_range(position..position)?.bytes.start);
        match event {
            ElementSourceEvent::Created(origin) => {
                let origin = match origin {
                    ElementOrigin::Primary(token) => token
                        .extent
                        .and_then(|bytes| decoded.original_range(bytes))
                        .map_or(HtmlElementOrigin::Unmapped, |range| {
                            HtmlElementOrigin::Token { start: range.bytes }
                        }),
                    ElementOrigin::Implied { reason, at } => HtmlElementOrigin::Implied {
                        reason,
                        at: at.and_then(offset),
                    },
                    ElementOrigin::Written => HtmlElementOrigin::Written,
                    ElementOrigin::Unmapped => HtmlElementOrigin::Unmapped,
                };
                self.0.insert(
                    node,
                    HtmlElementSource {
                        origin,
                        end_tag: None,
                        implied_end: None,
                    },
                );
            },
            ElementSourceEvent::Closed {
                explicit,
                implied_end,
            } => {
                if let Some(record) = self.0.get_mut(&node)
                    && record.end_tag.is_none()
                    && record.implied_end.is_none()
                {
                    record.end_tag = explicit
                        .and_then(|token| decoded.original_range(token.extent?))
                        .map(|range| range.bytes);
                    record.implied_end = implied_end.and_then(offset);
                }
            },
        }
    }
}

pub struct ScriptFreeHtml {
    pub dom: ScriptedDom,
    pub tokens: Vec<HtmlTokenRecord>,
    pub elements: HtmlElementSources,
    pub text_sources: HtmlTextSources,
}

impl ScriptFreeHtml {
    /// A lossless file ledger, including the delimiters and encoding bytes
    /// between useful token fields. Unmappable observations remain diagnostic
    /// entries; a trivia gap never claims provenance for a live DOM value.
    pub fn piece_ledger(
        &self,
        file: SourceFileKey,
        decoded: &MappedHtmlDocument,
        original_len: usize,
    ) -> Option<Vec<Piece>> {
        let mut observed = Vec::new();
        let tree_names: HashMap<_, _> = self
            .elements
            .iter()
            .filter_map(|(node, element)| {
                let HtmlElementOrigin::Token { start } = &element.origin else {
                    return None;
                };
                Some((
                    decoded.decoded_offset(start.start)?,
                    self.dom.element_name(node)?.local.as_str(),
                ))
            })
            .collect();
        for token in &self.tokens {
            let tree_name = if token.kind == Kind::StartTag {
                token
                    .source
                    .extent
                    .as_ref()
                    .and_then(|range| tree_names.get(&range.start).copied())
            } else {
                None
            };
            token.project_with_tree_name(file, decoded, tree_name, &mut observed);
        }
        let mut ledger = Vec::with_capacity(observed.len());
        let mut cursor = 0;
        let trivia = |bytes: Range<usize>| Piece {
            file,
            role: PieceRole::HtmlTrivia,
            origin: PieceOrigin::Source {
                bytes,
                tree_difference: None,
            },
        };
        for piece in observed {
            if let PieceOrigin::Source { bytes, .. } = &piece.origin {
                if bytes.start < cursor || bytes.end > original_len {
                    return None;
                }
                if cursor < bytes.start {
                    ledger.push(trivia(cursor..bytes.start));
                }
                cursor = bytes.end;
            }
            ledger.push(piece);
        }
        if cursor < original_len {
            ledger.push(trivia(cursor..original_len));
        }
        Some(ledger)
    }

    pub fn into_reconcile_revision(
        self,
        carry: impl Fn(Range<usize>) -> Option<crate::source_reconcile::PieceIdentity>,
    ) -> crate::source_reconcile::ParsedRevision {
        use crate::source_reconcile::{ElementOrigin, ParsedRevision, ParsedSourceFacts};
        let mut facts = ParsedSourceFacts::default();
        for (node, source) in self.elements.iter() {
            let origin = match &source.origin {
                HtmlElementOrigin::Token { start } => {
                    if let Some(piece) = carry(start.clone()) {
                        facts.pieces.insert(node, piece);
                    }
                    ElementOrigin::Written
                },
                HtmlElementOrigin::Implied {
                    at: Some(anchor), ..
                } => ElementOrigin::Implied { anchor: *anchor },
                _ => ElementOrigin::Unmapped,
            };
            facts.elements.insert(node, origin);
        }
        ParsedRevision {
            dom: self.dom,
            facts,
        }
    }

    /// Resolve through the tree builder's actual text append operations.
    pub fn text_map(&self, decoded: &MappedHtmlDocument, text: NodeId) -> Option<HtmlTextMap> {
        if !self.dom.is_live(text) || self.dom.kind(text) != NodeKind::Text {
            return None;
        }
        self.text_sources.map(decoded, text, self.dom.text(text)?)
    }

    /// The lexical index admits spelling, quotes and reference provenance;
    /// the caller supplies the expected current DOM value to enforce custody.
    pub fn attribute_text_map(
        &self,
        decoded: &MappedHtmlDocument,
        element: NodeId,
        lexical_index: usize,
        live_value: &str,
    ) -> Option<HtmlTextMap> {
        let token = self.opening_token(decoded, element)?;
        HtmlTextMap::attribute(decoded, token, lexical_index, live_value)
    }

    /// Children of the attribute value piece. They are kept beside that
    /// parent rather than duplicated into the nonoverlapping file ledger.
    pub fn attribute_character_references(
        &self,
        file: SourceFileKey,
        decoded: &MappedHtmlDocument,
        element: NodeId,
        index: usize,
    ) -> Option<Vec<Piece>> {
        let attr = self
            .opening_token(decoded, element)?
            .source
            .attributes
            .get(index)?;
        Some(
            attr.references
                .iter()
                .map(|reference| Piece {
                    file,
                    role: PieceRole::HtmlCharRef,
                    origin: decoded
                        .original_range(reference.source.clone())
                        .map_or_else(
                            || PieceOrigin::Unmapped {
                                reason: super::UNMAPPED.into(),
                            },
                            |span| PieceOrigin::Source {
                                bytes: span.bytes,
                                tree_difference: if attr.dropped_duplicate {
                                    Some("duplicate attribute dropped".into())
                                } else {
                                    (!span.editable).then(|| "uneditable input encoding".into())
                                },
                            },
                        ),
                })
                .collect(),
        )
    }

    fn opening_token(
        &self,
        decoded: &MappedHtmlDocument,
        element: NodeId,
    ) -> Option<&HtmlTokenRecord> {
        let HtmlElementOrigin::Token { start } = &self.elements.get(element)?.origin else {
            return None;
        };
        let token_start = decoded.decoded_offset(start.start)?;
        self.tokens.iter().find(|token| {
            token.kind == Kind::StartTag
                && token
                    .source
                    .extent
                    .as_ref()
                    .is_some_and(|range| range.start == token_start)
        })
    }
}

#[derive(Clone)]
struct Scratch(Rc<RefCell<ScriptedDom>>);

impl DomAccess for Scratch {
    fn with<R>(&self, visit: impl FnOnce(&mut ScriptedDom) -> R) -> R {
        visit(&mut self.0.borrow_mut())
    }
}

/// Build a second tree with identical parser options, but without running
/// scripts, dispatching upgrades, or inserting script-provided input.
pub fn parse_script_free_html(decoded: Rc<MappedHtmlDocument>) -> ScriptFreeHtml {
    let mut dom = ScriptedDom::new();
    dom.set_parsing(true);
    let scratch = Scratch(Rc::new(RefCell::new(dom)));
    let tokens = Rc::new(RefCell::new(Vec::new()));
    let elements = Rc::new(RefCell::new(HtmlElementSources::default()));
    let text_sources = Rc::new(RefCell::new(HtmlTextSources::default()));
    let capture_tokens = tokens.clone();
    let capture_elements = elements.clone();
    let capture_text = text_sources.clone();
    let source = decoded.clone();
    let parser = DocumentParser::new(scratch.clone(), Rc::new(ParserPolicy::default()))
        .with_token_source(move |token, metadata| {
            if let Some(record) = HtmlTokenRecord::observe(token, metadata) {
                capture_tokens.borrow_mut().push(record);
            }
        })
        .with_element_source(move |node, event| {
            capture_elements.borrow_mut().record(&source, *node, event)
        })
        .with_text_source(move |node, value, source| {
            capture_text.borrow_mut().record(node, value, source)
        });
    parser.push_source(&decoded.document().source);
    while !matches!(parser.resume(), ParsePause::Done) {}
    parser.end();
    let mut dom = Rc::into_inner(scratch.0)
        .expect("parser stopped borrowing arena")
        .into_inner();
    dom.set_parsing(false);
    ScriptFreeHtml {
        dom,
        tokens: Rc::into_inner(tokens).unwrap().into_inner(),
        elements: Rc::into_inner(elements).unwrap().into_inner(),
        text_sources: Rc::into_inner(text_sources).unwrap().into_inner(),
    }
}
