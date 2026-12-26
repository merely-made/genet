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

pub struct HtmlDocumentParser<A: DomAccess> {
    parser: driver::Parser<ScriptedTreeSink<A>>,
    policy: Rc<ParserPolicy>,
    pending: RefCell<VecDeque<SourceChunk>>,
    positioned: Option<SourceBuffer>,
    primary_bytes: Cell<usize>,
    written: Cell<usize>,
    outer_writes: RefCell<Vec<usize>>,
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
            written: Cell::new(0),
            outer_writes: RefCell::new(Vec::new()),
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

    pub fn enter_script(&self) {
        let outer = self.written.replace(0);
        self.outer_writes.borrow_mut().push(outer);
        self.reclaim_input();
    }

    pub fn leave_script(&self) {
        let outer = self.outer_writes.borrow_mut().pop().unwrap_or_default();
        self.written.set(self.written.get() + outer);
    }

    pub fn write(&self, source: &str) {
        if source.is_empty() {
            return;
        }
        let mut pending = self.pending.borrow_mut();
        let written = self.written.get();
        let at = if self.outer_writes.borrow().is_empty() {
            pending.len()
        } else {
            written
        };
        pending.insert(at, inserted(source));
        self.written.set(written + 1);
    }

    pub fn pump_written(&self) -> ParsePause {
        loop {
            match self.feed_input() {
                TokenizerResult::Script(script) => {
                    let unread = self.reclaim_input();
                    self.written.set(self.written.get() + unread);
                    return ParsePause::Script(script);
                },
                TokenizerResult::Done => {
                    if self.policy.upgrade_at_creation() && self.policy.has_custom_candidates() {
                        return ParsePause::Created;
                    }
                    if self.written.get() == 0 || !self.feed_next_chunk() {
                        return ParsePause::Done;
                    }
                },
                _ => continue,
            }
        }
    }

    pub fn input_is_empty(&self) -> bool {
        self.positioned.as_ref().map_or_else(
            || self.parser.input_buffer.is_empty(),
            SourceBuffer::is_empty,
        ) && self.pending.borrow().is_empty()
    }

    fn feed_next_chunk(&self) -> bool {
        let mut pending = self.pending.borrow_mut();
        let Some(chunk) = pending.pop_front() else {
            return false;
        };
        let after_tag = chunk
            .text
            .find('>')
            .map(|end| end + 1)
            .filter(|&cut| self.policy.upgrade_at_creation() && cut < chunk.text.len());
        let next = match after_tag {
            Some(cut) => {
                let (next, rest) = chunk.split_at(cut as u32);
                pending.push_front(rest);
                next
            },
            None => {
                self.written.set(self.written.get().saturating_sub(1));
                chunk
            },
        };
        self.push_input(next);
        true
    }

    fn reclaim_input(&self) -> usize {
        let mut taken = Vec::new();
        while let Some(chunk) = self.pop_input() {
            taken.push(chunk);
        }
        let count = taken.len();
        let mut pending = self.pending.borrow_mut();
        for chunk in taken.into_iter().rev() {
            pending.push_front(chunk);
        }
        count
    }

    pub fn resume(&self) -> ParsePause {
        self.written.set(0);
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
