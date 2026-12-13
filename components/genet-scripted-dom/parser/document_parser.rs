// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::collections::VecDeque;

use html5ever::tokenizer::{SourceBuffer, SourceChunk, Token, TokenSource};
use markup5ever::TokenizerResult;

use super::*;

type TextObserver = Box<dyn FnMut(NodeId, &str, Option<TokenSource>)>;

pub(super) struct TextSourceCapture {
    pending: Rc<RefCell<Option<TokenSource>>>,
    observer: RefCell<TextObserver>,
}

impl TextSourceCapture {
    pub(super) fn note(&self, node: NodeId, text: &str) {
        (self.observer.borrow_mut())(node, text, self.pending.borrow_mut().take());
    }
}

#[cfg(test)]
mod source_tests;

fn inserted(source: &str) -> SourceChunk {
    SourceChunk {
        text: StrTendril::from(source),
        primary_base: None,
    }
}

fn split_after_tags(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = source;
    while let Some(cut) = rest.find('>') {
        let (head, tail) = rest.split_at(cut + 1);
        out.push(head.to_owned());
        rest = tail;
    }
    if !rest.is_empty() {
        out.push(rest.to_owned());
    }
    out
}

/// html5ever driven a pause at a time, over the live arena.
pub struct DocumentParser<A: DomAccess> {
    parser: driver::Parser<ScriptedTreeSink<A>>,
    policy: Rc<ParserPolicy>,
    /// Source pushed but not yet handed to the tokenizer. Ordinarily the whole
    /// remainder goes in on the first `feed`; while
    /// [`ParserPolicy::upgrade_at_creation`] is set it is fed a tag at a time
    /// so the driver regains control at element creation.
    pending: RefCell<VecDeque<SourceChunk>>,
    positioned: Option<SourceBuffer>,
    primary_bytes: Cell<usize>,
    /// How many chunks at the front of `pending` are `document.write` source
    /// still to tokenize. While a custom element is defined, written source is
    /// queued a tag at a time like the document's own, so [`Self::pump_written`]
    /// can hand control back at element creation inside the write.
    written_chunks: Cell<usize>,
    blocked_write: RefCell<Option<BlockedWrite>>,
}

/// A script discovered inside a write, not yet handed to the parser driver.
/// Its tail and later writes by the same caller precede the document's unread
/// input, but cannot be consumed until the driver handles this script.
struct BlockedWrite {
    script: NodeId,
    tail: VecDeque<SourceChunk>,
}

impl<A: DomAccess> DocumentParser<A> {
    /// Start a document parse into `access`'s arena.
    pub fn new(access: A, policy: Rc<ParserPolicy>) -> Self {
        let sink = ScriptedTreeSink::new(access, Rc::clone(&policy));
        let parser = driver::parse_document(sink, ParseOpts::default());
        Self {
            parser,
            policy,
            pending: RefCell::new(VecDeque::new()),
            positioned: None,
            primary_bytes: Cell::new(0),
            written_chunks: Cell::new(0),
            blocked_write: RefCell::new(None),
        }
    }

    /// Opt in to decoded primary byte locations. Ordinary document parsing
    /// continues to use html5ever's stock input queue and SIMD path.
    pub fn with_token_source(
        mut self,
        observer: impl FnMut(&Token, &TokenSource) + 'static,
    ) -> Self {
        assert!(self.primary_bytes.get() == 0 && self.input_is_empty());
        self.parser
            .tokenizer
            .sink
            .set_token_source_observer(observer);
        self.positioned = Some(SourceBuffer::default());
        self
    }

    pub fn with_element_source(
        mut self,
        observer: impl FnMut(&NodeId, html5ever::tree_builder::ElementSourceEvent) + 'static,
    ) -> Self {
        assert!(self.primary_bytes.get() == 0 && self.input_is_empty());
        self.parser
            .tokenizer
            .sink
            .set_element_source_observer(observer);
        self.positioned.get_or_insert_with(SourceBuffer::default);
        self
    }

    /// Observe which node received each character token, including a text
    /// merge across token boundaries or parser foster parenting.
    pub fn with_text_source(
        mut self,
        observer: impl FnMut(NodeId, &str, Option<TokenSource>) + 'static,
    ) -> Self {
        assert!(self.primary_bytes.get() == 0 && self.input_is_empty());
        let pending = Rc::new(RefCell::new(None));
        let position = pending.clone();
        let tree = &mut self.parser.tokenizer.sink;
        tree.set_text_source_observer(move |source| {
            position.replace(source.cloned());
        });
        tree.sink.text_source = Some(TextSourceCapture {
            pending,
            observer: RefCell::new(Box::new(observer)),
        });
        self.positioned.get_or_insert_with(SourceBuffer::default);
        self
    }

    fn push_input(&self, chunk: SourceChunk) {
        if let Some(positioned) = &self.positioned {
            positioned.push_back(chunk);
        } else {
            self.parser.input_buffer.push_back(chunk.text);
        }
    }

    fn pop_input(&self) -> Option<SourceChunk> {
        match &self.positioned {
            Some(positioned) => positioned.pop_front(),
            None => self
                .parser
                .input_buffer
                .pop_front()
                .map(|text| SourceChunk {
                    text,
                    primary_base: None,
                }),
        }
    }

    fn feed_input(&self) -> TokenizerResult<NodeId> {
        match &self.positioned {
            Some(positioned) => self.parser.tokenizer.feed_source(positioned),
            None => self.parser.tokenizer.feed(&self.parser.input_buffer),
        }
    }

    /// The policy table the host refreshes at each pause.
    pub fn policy(&self) -> &Rc<ParserPolicy> {
        &self.policy
    }

    /// Append source at the **end** of the input stream. This is the document's
    /// own bytes as they arrive, not `document.write`.
    pub fn push_source(&self, source: &str) {
        if !source.is_empty() {
            let base = self.primary_bytes.get();
            self.primary_bytes.set(base + source.len());
            self.pending.borrow_mut().push_back(SourceChunk {
                text: StrTendril::from(source),
                primary_base: Some(base),
            });
        }
    }

    /// Insert source **at the insertion point** — immediately after the
    /// currently executing script's position in the input stream. This is
    /// `document.write` during parsing, and it is why the parser has to own its
    /// own buffer queue rather than being handed one string.
    /// Unread source is handed back to `pending` so [`Self::pump_written`]
    /// can stop after the inserted characters. While a written script awaits
    /// the driver, later writes append at the same caller's insertion point.
    pub fn write_at_insertion_point(&self, source: &str) {
        if source.is_empty() {
            return;
        }
        if let Some(blocked) = self.blocked_write.borrow_mut().as_mut() {
            blocked.tail.push_back(inserted(source));
            return;
        }
        self.reclaim_input();
        if !self.policy.upgrade_at_creation() {
            self.push_input(inserted(source));
            return;
        }
        let chunks = split_after_tags(source);
        let mut pending = self.pending.borrow_mut();
        for chunk in chunks.iter().rev() {
            pending.push_front(inserted(chunk));
        }
        self.written_chunks
            .set(self.written_chunks.get() + chunks.len());
    }

    /// Tokenize written characters up to the insertion point or a script.
    /// Return true at an element creation pause so the caller can upgrade it.
    ///
    /// HTML's `document.write` has the parser process the inserted characters
    /// during the call, and *only* those: the source after the insertion point
    /// is not consumed, or a second write in the same script would land after
    /// markup that follows the first one in the document.
    pub fn pump_written(&self) -> bool {
        if self.blocked_write.borrow().is_some() {
            return false;
        }
        loop {
            match self.feed_input() {
                TokenizerResult::Script(script) => {
                    let mut tail = VecDeque::new();
                    while let Some(chunk) = self.pop_input() {
                        tail.push_back(chunk);
                    }
                    let count = self.written_chunks.replace(0);
                    tail.extend(self.pending.borrow_mut().drain(..count));
                    self.blocked_write
                        .replace(Some(BlockedWrite { script, tail }));
                    return false;
                },
                TokenizerResult::Done => {
                    if self.policy.upgrade_at_creation() && self.policy.has_custom_candidates() {
                        return true;
                    }
                    if !self.feed_written_chunk() {
                        return false;
                    }
                },
                _ => continue,
            }
        }
    }

    /// Move the next queued chunk of written source into the tokenizer.
    fn feed_written_chunk(&self) -> bool {
        if self.written_chunks.get() == 0 {
            return false;
        }
        let Some(chunk) = self.pending.borrow_mut().pop_front() else {
            self.written_chunks.set(0);
            return false;
        };
        self.written_chunks.set(self.written_chunks.get() - 1);
        self.push_input(chunk);
        true
    }

    /// Whether the tokenizer has consumed everything pushed so far.
    pub fn input_is_empty(&self) -> bool {
        self.positioned.as_ref().map_or_else(
            || self.parser.input_buffer.is_empty(),
            SourceBuffer::is_empty,
        ) && self.pending.borrow().is_empty()
            && self
                .blocked_write
                .borrow()
                .as_ref()
                .is_none_or(|blocked| blocked.tail.is_empty())
    }

    /// Move the next slice of pushed source into the tokenizer's buffer queue.
    /// Returns whether anything was moved.
    ///
    /// Whole-remainder ordinarily. While a custom element is defined, one tag
    /// at a time — cut just past the next `>` — so [`resume`](Self::resume) can
    /// hand control back at element creation. `document.write` pushes straight
    /// onto `input_buffer` (the insertion point), which is drained first, so
    /// the two orders compose.
    fn feed_next_chunk(&self) -> bool {
        let mut pending = self.pending.borrow_mut();
        let Some(chunk) = pending.pop_front() else {
            return false;
        };
        // Written chunks sit at the front and are already a tag each.
        if self.written_chunks.get() > 0 {
            self.written_chunks.set(self.written_chunks.get() - 1);
            self.push_input(chunk);
            return true;
        }
        if !self.policy.upgrade_at_creation() {
            self.push_input(chunk);
            return true;
        }
        match chunk.text.find('>') {
            Some(cut) if cut + 1 < chunk.text.len() => {
                let (head, tail) = chunk.split_at((cut + 1) as u32);
                pending.push_front(tail);
                self.push_input(head);
            },
            _ => self.push_input(chunk),
        }
        true
    }

    /// Move everything the tokenizer has not consumed back into `pending`,
    /// preserving order. The buffer queue only ever holds unread text, so this
    /// is a pure hand-back.
    fn reclaim_input(&self) {
        let mut taken = Vec::new();
        while let Some(chunk) = self.pop_input() {
            taken.push(chunk);
        }
        if taken.is_empty() {
            return;
        }
        // Unread text taken back mid-write is written source still owed.
        if self.written_chunks.get() > 0 {
            self.written_chunks
                .set(self.written_chunks.get() + taken.len());
        }
        let mut pending = self.pending.borrow_mut();
        for chunk in taken.into_iter().rev() {
            pending.push_front(chunk);
        }
    }

    /// Tokenize until a `<script>` is popped, an upgrade is owed, or the input
    /// runs out.
    pub fn resume(&self) -> ParsePause {
        if let Some(BlockedWrite { script, tail }) = self.blocked_write.take() {
            // The new script can write ahead of this tail, but its write pump
            // must stop before consuming any of the caller's remaining input.
            let mut pending = self.pending.borrow_mut();
            for chunk in tail.into_iter().rev() {
                pending.push_front(chunk);
            }
            return ParsePause::Script(script);
        }
        // A definition may have appeared since the last pause, and the
        // tokenizer is usually holding the whole rest of the document. Take
        // back what it has not read yet so it can be handed over a tag at a
        // time; otherwise the next `feed` would build the entire remainder
        // before the driver could upgrade anything.
        if self.policy.upgrade_at_creation() {
            self.reclaim_input();
        }
        loop {
            match self.feed_input() {
                TokenizerResult::Script(node) => return ParsePause::Script(node),
                TokenizerResult::Done => {
                    if self.policy.upgrade_at_creation() && self.policy.has_custom_candidates() {
                        return ParsePause::Created;
                    }
                    if !self.feed_next_chunk() {
                        return ParsePause::Done;
                    }
                },
                // An encoding indicator on an already-decoded string stream is
                // nothing to act on; keep tokenizing.
                _ => continue,
            }
        }
    }

    /// Whether this `<script>` was marked "already started" (EOF inside it), in
    /// which case HTML says it must not execute.
    /// What the tree builder is currently holding: the elements it created and
    /// has not popped, the current node those are narrowed against, and the
    /// form element pointer. The host mirrors this into the arena at every
    /// point script can run, so a cross-document adoption during a parse can
    /// refuse precisely the subtrees the parser still has handles on instead of
    /// refusing every subtree in a parsing document.
    pub fn parser_guard(&self) -> (Vec<NodeId>, Option<NodeId>, Option<NodeId>) {
        let sink = &self.parser.tokenizer.sink.sink;
        (
            sink.created_unpopped.borrow().iter().copied().collect(),
            *sink.anchor.borrow(),
            *sink.form_element.borrow(),
        )
    }

    pub fn script_already_started(&self, node: NodeId) -> bool {
        self.parser
            .tokenizer
            .sink
            .sink
            .already_started
            .borrow()
            .contains(&node)
    }

    /// End the parse: flush the tokenizer's EOF handling.
    pub fn end(self) {
        // `Parser::finish` would loop to done and assert the buffer is empty;
        // the caller has already driven it to `Done`, and an abandoned parse
        // (a `document.open` mid-stream) may deliberately leave input behind.
        self.pending.borrow_mut().clear();
        while self.pop_input().is_some() {}
        match &self.positioned {
            Some(positioned) => self.parser.tokenizer.end_source(positioned),
            None => self.parser.tokenizer.end(),
        }
    }
}
