// SPDX-License-Identifier: MIT OR Apache-2.0

use super::*;
use crate::tokenizer::{TokenOrigin, TokenSource};

pub enum ElementOrigin {
    Primary(TokenSource),
    Written,
    Unmapped,
    Implied {
        reason: &'static str,
        at: Option<usize>,
    },
}

pub enum ElementSourceEvent {
    Created(ElementOrigin),
    Closed {
        explicit: Option<TokenSource>,
        implied_end: Option<usize>,
    },
}

pub(super) type ElementSourceObserver<Handle> = Box<dyn FnMut(&Handle, ElementSourceEvent)>;
pub(super) type TextSourceObserver = Box<dyn FnMut(Option<&TokenSource>)>;

#[derive(Clone)]
pub(super) struct ActiveSource {
    pub(super) position: TokenSource,
    pub(super) opening: Option<LocalName>,
    pub(super) closing: Option<LocalName>,
    pub(super) text: Option<StrTendril>,
}

impl<Handle: Clone, Sink: TreeSink<Handle = Handle>> TreeBuilder<Handle, Sink> {
    /// Observe exact handles as tree construction creates or closes them.
    /// This does not keep a DOM handle alive past the observer call.
    pub fn set_element_source_observer(
        &mut self,
        observer: impl FnMut(&Handle, ElementSourceEvent) + 'static,
    ) {
        self.element_source_observer
            .replace(Some(Box::new(observer)));
    }

    /// Follow the next actual text append, including text deferred by the
    /// table insertion mode. The client sink knows the text node it returned.
    pub fn set_text_source_observer(&mut self, observer: impl FnMut(Option<&TokenSource>) + 'static) {
        self.text_source_observer.replace(Some(Box::new(observer)));
    }

    pub(super) fn report_text_source(&self, text: &str) {
        if let Some(observer) = self.text_source_observer.borrow_mut().as_mut() {
            let active = self.active_source.borrow();
            let matching = active.as_ref().filter(|token| token.text.as_deref() == Some(text));
            observer(matching.map(|token| &token.position));
        }
    }

    pub(super) fn defer_text_source(&self) -> Option<Box<ActiveSource>> {
        if self.text_source_observer.borrow().is_some() {
            self.active_source.borrow().clone().map(Box::new)
        } else {
            None
        }
    }

    pub(super) fn with_deferred_text_source<T>(&self, source: Option<Box<ActiveSource>>, append: impl FnOnce() -> T) -> T {
        if self.text_source_observer.borrow().is_none() {
            return append();
        }
        let original = self.active_source.replace(source.map(|source| *source));
        let result = append();
        self.active_source.replace(original);
        result
    }

    pub(super) fn source_created(&self, elem: &Handle, implied: Option<&'static str>) {
        let mut observer = self.element_source_observer.borrow_mut();
        let Some(observer) = observer.as_mut() else {
            return;
        };
        let source = self.active_source.borrow();
        let origin = if let Some(reason) = implied {
            let at = source
                .as_ref()
                .and_then(|token| token.position.extent.as_ref().map(|range| range.start));
            ElementOrigin::Implied { reason, at }
        } else {
            match source.as_ref().map(|source| source.position.origin) {
                Some(TokenOrigin::Primary) => {
                    ElementOrigin::Primary(source.as_ref().unwrap().position.clone())
                },
                Some(TokenOrigin::Inserted) => ElementOrigin::Written,
                _ => ElementOrigin::Unmapped,
            }
        };
        observer(elem, ElementSourceEvent::Created(origin));
    }

    pub(super) fn source_has_opening(&self, name: &LocalName) -> bool {
        self.active_source
            .borrow()
            .as_ref()
            .and_then(|token| token.opening.as_ref())
            == Some(name)
    }

    pub(super) fn report_closed_elements(&self, prior: &[Handle]) {
        let open = self.open_elems.borrow();
        let unchanged = prior
            .iter()
            .zip(open.iter())
            .take_while(|(old, new)| self.sink.same_node(old, new))
            .count();
        for node in prior[unchanged..].iter().rev() {
            if !open[unchanged..]
                .iter()
                .any(|active| self.sink.same_node(active, node))
            {
                self.source_closed(node);
            }
        }
    }

    pub(super) fn source_closed(&self, elem: &Handle) {
        let mut observer = self.element_source_observer.borrow_mut();
        let Some(observer) = observer.as_mut() else {
            return;
        };
        let source = self.active_source.borrow();
        let explicit = source
            .as_ref()
            .filter(|active| {
                active.closing.as_ref().is_some_and(|name| {
                    let element = self.sink.elem_name(elem);
                    let local: &str = element.local_name().as_ref();
                    local.eq_ignore_ascii_case(name.as_ref())
                }) && active.position.origin == TokenOrigin::Primary
            })
            .map(|active| active.position.clone());
        let implied_end = if explicit.is_none() {
            source
                .as_ref()
                .and_then(|active| active.position.extent.as_ref().map(|range| range.start))
                .or(self.primary_source_end.get())
        } else {
            None
        };
        observer(
            elem,
            ElementSourceEvent::Closed {
                explicit,
                implied_end,
            },
        );
    }
}
