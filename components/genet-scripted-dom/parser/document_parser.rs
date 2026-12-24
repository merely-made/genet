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

pub struct HtmlDocumentParser<A: DomAccess> {
    parser: driver::Parser<ScriptedTreeSink<A>>,
    policy: Rc<ParserPolicy>,
    pending: RefCell<VecDeque<SourceChunk>>,
    positioned: Option<SourceBuffer>,
    primary_bytes: Cell<usize>,
    written_chunks: Cell<usize>,
    blocked_write: RefCell<Option<BlockedWrite>>,
}

struct BlockedWrite {
    script: NodeId,
    tail: VecDeque<SourceChunk>,
}

impl<A: DomAccess> HtmlDocumentParser<A> {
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

    pub fn policy(&self) -> &Rc<ParserPolicy> {
        &self.policy
    }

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

    fn feed_next_chunk(&self) -> bool {
        let mut pending = self.pending.borrow_mut();
        let Some(chunk) = pending.pop_front() else {
            return false;
        };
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

    fn reclaim_input(&self) {
        let mut taken = Vec::new();
        while let Some(chunk) = self.pop_input() {
            taken.push(chunk);
        }
        if taken.is_empty() {
            return;
        }
        if self.written_chunks.get() > 0 {
            self.written_chunks
                .set(self.written_chunks.get() + taken.len());
        }
        let mut pending = self.pending.borrow_mut();
        for chunk in taken.into_iter().rev() {
            pending.push_front(chunk);
        }
    }

    pub fn resume(&self) -> ParsePause {
        if let Some(BlockedWrite { script, tail }) = self.blocked_write.take() {
            let mut pending = self.pending.borrow_mut();
            for chunk in tail.into_iter().rev() {
                pending.push_front(chunk);
            }
            return ParsePause::Script(script);
        }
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
                _ => continue,
            }
        }
    }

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

    pub fn end(self) {
        self.pending.borrow_mut().clear();
        while self.pop_input().is_some() {}
        match &self.positioned {
            Some(positioned) => self.parser.tokenizer.end_source(positioned),
            None => self.parser.tokenizer.end(),
        }
    }
}
