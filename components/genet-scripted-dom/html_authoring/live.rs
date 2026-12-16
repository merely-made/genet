// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::{cell::RefCell, rc::Rc};

use html5ever::tree_builder::{ElementOrigin, ElementSourceEvent};

use super::*;
use crate::parser::{DocumentParser, DomAccess};

/// An opt-in source projection for the actual interleaved runtime parser.
/// It never restores file custody at an offset reached after divergence.
#[derive(Clone)]
pub struct LiveHtmlSourceCapture(Rc<RefCell<Live>>);

struct Live {
    decoded: Rc<MappedHtmlDocument>,
    dry: Vec<HtmlTokenRecord>,
    file: SourceFileKey,
    position: usize,
    joined: usize,
    first_difference: Option<usize>,
    pieces: Vec<Piece>,
    elements: HtmlElementSources,
    text_sources: HtmlTextSources,
}

#[derive(Clone)]
pub struct LiveHtmlSourceSnapshot {
    pub first_difference: Option<usize>,
    pub pieces: Vec<Piece>,
    pub elements: HtmlElementSources,
    pub text_sources: HtmlTextSources,
}

impl LiveHtmlSourceCapture {
    pub fn new(
        file: SourceFileKey,
        decoded: Rc<MappedHtmlDocument>,
        dry: Vec<HtmlTokenRecord>,
    ) -> Self {
        Self(Rc::new(RefCell::new(Live {
            decoded,
            dry,
            file,
            position: 0,
            joined: 0,
            first_difference: None,
            pieces: Vec::new(),
            elements: HtmlElementSources::default(),
            text_sources: HtmlTextSources::default(),
        })))
    }

    pub fn matches_input(&self, decoded: &str) -> bool {
        self.0.borrow().decoded.document().source == decoded
    }

    pub fn document_encoding(&self) -> crate::html_encoding::DocumentEncoding {
        self.0.borrow().decoded.document().encoding
    }

    pub fn snapshot(&self) -> LiveHtmlSourceSnapshot {
        let live = self.0.borrow();
        LiveHtmlSourceSnapshot {
            first_difference: live.first_difference,
            pieces: live.pieces.clone(),
            elements: live.elements.clone(),
            text_sources: live.text_sources.clone(),
        }
    }

    pub fn attach<A: DomAccess>(&self, parser: DocumentParser<A>) -> DocumentParser<A> {
        let tokens = self.0.clone();
        let elements = self.0.clone();
        let text = self.0.clone();
        parser
            .with_token_source(move |token, metadata| {
                if let Some(record) = HtmlTokenRecord::observe(token, metadata) {
                    tokens.borrow_mut().observe_token(record);
                } else if matches!(token, Token::EOFToken) {
                    let mut active = tokens.borrow_mut();
                    if active.first_difference.is_none() && active.joined < active.dry.len() {
                        active.first_difference = Some(active.position);
                    }
                }
            })
            .with_element_source(move |node, event| {
                let mut active = elements.borrow_mut();
                let event = if active.first_difference.is_none() {
                    event
                } else {
                    match event {
                        ElementSourceEvent::Created(ElementOrigin::Written) => event,
                        ElementSourceEvent::Created(_) => {
                            ElementSourceEvent::Created(ElementOrigin::Unmapped)
                        },
                        ElementSourceEvent::Closed { .. } => ElementSourceEvent::Closed {
                            explicit: None,
                            implied_end: None,
                        },
                    }
                };
                let decoded = active.decoded.clone();
                active.elements.record(&decoded, *node, event);
            })
            .with_text_source(move |node, value, source| {
                let mut active = text.borrow_mut();
                let source = if active.first_difference.is_none() {
                    source
                } else {
                    None
                };
                active.text_sources.record(node, value, source);
            })
    }
}

impl Live {
    fn observe_token(&mut self, record: HtmlTokenRecord) {
        let index = self.position;
        self.position += 1;
        if record.source.origin == TokenOrigin::Inserted {
            return;
        }
        if self.first_difference.is_none() {
            if record.source.origin == TokenOrigin::Mixed
                || !self
                    .dry
                    .get(self.joined)
                    .is_some_and(|dry| record.has_same_extent(dry))
            {
                self.first_difference = Some(index);
            } else {
                self.joined += 1;
            }
        }
        record.project_pieces(
            self.file,
            &self.decoded,
            self.first_difference.map(|_| DIVERGENCE),
            None,
            &mut self.pieces,
        );
    }
}
