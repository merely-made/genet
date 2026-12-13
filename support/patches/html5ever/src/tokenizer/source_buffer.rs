// SPDX-License-Identifier: MIT OR Apache-2.0

//! Origin information accompanies unread text even when the HTML driver takes
//! chunks back out of the tokenizer or inserts document.write input.

use std::cell::{Cell, RefCell, RefMut};
use std::collections::VecDeque;
use std::ops::Range;
use std::rc::Rc;

use crate::SmallCharSet;
use crate::buffer_queue::{BufferQueue, SetResult};
use crate::tendril::StrTendril;

#[derive(Clone, Debug)]
pub struct SourceChunk {
    pub text: StrTendril,
    /// Byte offset into the primary decoded UTF-8 stream, or None for
    /// characters supplied by document.write.
    pub primary_base: Option<usize>,
}

impl SourceChunk {
    pub fn split_at(&self, at: u32) -> (Self, Self) {
        let (head, tail) = (
            self.text.subtendril(0, at),
            self.text.subtendril(at, self.text.len32() - at),
        );
        (
            Self {
                text: head,
                primary_base: self.primary_base,
            },
            Self {
                text: tail,
                primary_base: self.primary_base.map(|base| base + at as usize),
            },
        )
    }
}

#[derive(Default)]
pub struct SourceBuffer {
    input: BufferQueue,
    unread: RefCell<VecDeque<Segment>>,
    positions: Rc<Positions>,
}

impl SourceBuffer {
    pub fn push_back(&self, chunk: SourceChunk) {
        if !chunk.text.is_empty() {
            let span = Segment {
                primary_base: chunk.primary_base,
                len: chunk.text.len(),
            };
            self.unread.borrow_mut().push_back(span);
            self.input.push_back(chunk.text);
        }
    }

    pub fn pop_front(&self) -> Option<SourceChunk> {
        let mut text = self.input.pop_front()?;
        let mut unread = self.unread.borrow_mut();
        let len = unread
            .front()
            .expect("unread input has origin segments")
            .len
            .min(text.len());
        if len < text.len() {
            // Lookahead can push back one tendril spanning several origins.
            // Keep the pieces separate when the driver reclaims them.
            let tail = text.subtendril(len as u32, text.len32() - len as u32);
            text = text.subtendril(0, len as u32);
            self.input.push_front(tail);
        }
        let origin = Self::take_prefix(&mut unread, len);
        Some(SourceChunk {
            text,
            primary_base: origin,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.input.is_empty()
    }

    pub fn position(&self) -> usize {
        self.positions.cursor.get()
    }

    pub fn primary_range(&self, extent: Range<usize>) -> Option<Range<usize>> {
        self.positions.primary_range(extent)
    }

    pub(super) fn positions(&self) -> Rc<Positions> {
        self.positions.clone()
    }

    fn consume(&self, mut count: usize) {
        let mut unread = self.unread.borrow_mut();
        let mut past = self.positions.past.borrow_mut();
        let mut position = self.positions.cursor.get();
        while count > 0 {
            let front = unread.front().expect("unread input has origin segments");
            let len = count.min(front.len);
            let origin = Self::take_prefix(&mut unread, len);
            if let Some(last) = past.last_mut().filter(|last| last.continues_at(origin)) {
                last.segment.len += len;
            } else {
                past.push(Visited {
                    position,
                    segment: Segment {
                        primary_base: origin,
                        len,
                    },
                });
            }
            position += len;
            count -= len;
        }
        self.positions.cursor.set(position);
    }

    fn unconsume(&self, mut count: usize) {
        let mut unread = self.unread.borrow_mut();
        let mut past = self.positions.past.borrow_mut();
        self.positions
            .cursor
            .set(self.positions.cursor.get() - count);
        while count > 0 {
            let last = past
                .last_mut()
                .expect("tokenizer only requeues consumed input");
            let len = last.segment.len.min(count);
            last.segment.len -= len;
            let primary_base = last
                .segment
                .primary_base
                .map(|base| base + last.segment.len);
            unread.push_front(Segment { primary_base, len });
            if last.segment.len == 0 {
                past.pop();
            }
            count -= len;
        }
    }

    fn take_prefix(unread: &mut VecDeque<Segment>, mut count: usize) -> Option<usize> {
        let base = unread.front()?.primary_base;
        let mut next = base;
        let mut contiguous = true;
        while count > 0 {
            let front = unread
                .front_mut()
                .expect("unread input has origin segments");
            contiguous &= front.primary_base == next;
            let len = front.len.min(count);
            front.primary_base = front.primary_base.map(|base| base + len);
            next = front.primary_base;
            front.len -= len;
            if front.len == 0 {
                unread.pop_front();
            }
            count -= len;
        }
        base.filter(|_| contiguous)
    }
}

struct Segment {
    primary_base: Option<usize>,
    len: usize,
}

struct Visited {
    position: usize,
    segment: Segment,
}

impl Visited {
    fn continues_at(&self, base: Option<usize>) -> bool {
        self.segment
            .primary_base
            .map(|base| base + self.segment.len)
            == base
    }
}

#[derive(Default)]
pub(super) struct Positions {
    cursor: Cell<usize>,
    past: RefCell<Vec<Visited>>,
}

impl Positions {
    pub(super) fn primary_end(&self) -> Option<usize> {
        self.past.borrow().iter().rev().find_map(|visit| {
            visit
                .segment
                .primary_base
                .map(|base| base + visit.segment.len)
        })
    }

    pub(super) fn cursor(&self) -> usize {
        self.cursor.get()
    }

    pub(super) fn has_primary(&self, extent: &Range<usize>) -> bool {
        let past = self.past.borrow();
        let first =
            past.partition_point(|visit| visit.position + visit.segment.len <= extent.start);
        past[first..]
            .iter()
            .take_while(|visit| visit.position < extent.end)
            .any(|visit| visit.segment.primary_base.is_some())
    }

    pub(super) fn primary_range(&self, extent: Range<usize>) -> Option<Range<usize>> {
        if extent.start > extent.end || extent.end > self.cursor.get() {
            return None;
        }
        let past = self.past.borrow();
        let index = past
            .partition_point(|visit| visit.position <= extent.start)
            .checked_sub(1)?;
        let visit = &past[index];
        let base = visit.segment.primary_base?;
        let end = extent.end - visit.position;
        (end <= visit.segment.len).then(|| (base + extent.start - visit.position)..(base + end))
    }
}

pub(super) trait TokenizerInput {
    fn is_empty(&self) -> bool;
    fn next(&self) -> Option<char>;
    fn peek(&self) -> Option<char>;
    fn push_front(&self, text: StrTendril);
    fn pop_front(&self) -> Option<StrTendril>;
    fn pop_except_from(&self, set: SmallCharSet) -> Option<SetResult>;
    fn eat(&self, pattern: &str, eq: fn(&u8, &u8) -> bool) -> Option<bool>;
    fn peek_front_chunk_mut(&self) -> Option<RefMut<'_, StrTendril>>;
    fn tracks_source(&self) -> bool;
}

impl TokenizerInput for BufferQueue {
    fn is_empty(&self) -> bool {
        self.is_empty()
    }
    fn next(&self) -> Option<char> {
        self.next()
    }
    fn peek(&self) -> Option<char> {
        self.peek()
    }
    fn push_front(&self, text: StrTendril) {
        self.push_front(text)
    }
    fn pop_front(&self) -> Option<StrTendril> {
        self.pop_front()
    }
    fn pop_except_from(&self, set: SmallCharSet) -> Option<SetResult> {
        self.pop_except_from(set)
    }
    fn eat(&self, pattern: &str, eq: fn(&u8, &u8) -> bool) -> Option<bool> {
        self.eat(pattern, eq)
    }
    fn peek_front_chunk_mut(&self) -> Option<RefMut<'_, StrTendril>> {
        self.peek_front_chunk_mut()
    }
    fn tracks_source(&self) -> bool {
        false
    }
}

impl TokenizerInput for SourceBuffer {
    fn is_empty(&self) -> bool {
        self.input.is_empty()
    }

    fn next(&self) -> Option<char> {
        let ch = self.input.next()?;
        self.consume(ch.len_utf8());
        Some(ch)
    }

    fn peek(&self) -> Option<char> {
        self.input.peek()
    }

    fn push_front(&self, text: StrTendril) {
        self.unconsume(text.len());
        self.input.push_front(text);
    }

    fn pop_front(&self) -> Option<StrTendril> {
        self.pop_front().map(|chunk| chunk.text)
    }

    fn pop_except_from(&self, set: SmallCharSet) -> Option<SetResult> {
        let result = self.input.pop_except_from(set)?;
        self.consume(match &result {
            SetResult::FromSet(ch) => ch.len_utf8(),
            SetResult::NotFromSet(text) => text.len(),
        });
        Some(result)
    }

    fn eat(&self, pattern: &str, eq: fn(&u8, &u8) -> bool) -> Option<bool> {
        let result = self.input.eat(pattern, eq)?;
        if result {
            self.consume(pattern.len());
        }
        Some(result)
    }

    fn peek_front_chunk_mut(&self) -> Option<RefMut<'_, StrTendril>> {
        unreachable!("tracked input uses tokenizer paths that record consumption")
    }

    fn tracks_source(&self) -> bool {
        true
    }
}
