// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::num::NonZeroUsize;

/// Logical iteration order over a dense, swap-removed array of boxes.
/// Links are stored by slot so walking the order needs no ID lookups.
#[derive(Clone, Debug, Default)]
pub(super) struct BoxOrder {
    links: Vec<Links>,
    first: Link,
    last: Link,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Link(Option<NonZeroUsize>);

impl Link {
    const NONE: Self = Self(None);

    fn to(slot: usize) -> Self {
        Self(NonZeroUsize::new(slot + 1))
    }

    fn slot(self) -> Option<usize> {
        self.0.map(|slot| slot.get() - 1)
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Links {
    previous: Link,
    next: Link,
}

impl BoxOrder {
    pub(super) fn iter(&self) -> impl Iterator<Item = usize> {
        std::iter::successors(self.first.slot(), |&slot| self.links[slot].next.slot())
    }

    pub(super) fn push(&mut self) {
        let slot = Link::to(self.links.len());
        self.links.push(Links::default());
        self.join(self.last, slot);
        self.last = slot;
    }

    /// Unlink a slot, then redirect the physical tail's neighbors if it moves.
    pub(super) fn swap_remove(&mut self, slot: usize) {
        let removed = self.links[slot];
        self.join(removed.previous, removed.next);
        self.links.swap_remove(slot);
        if slot < self.links.len() {
            let moved = self.links[slot];
            let link = Link::to(slot);
            self.join(moved.previous, link);
            self.join(link, moved.next);
        }
    }

    /// Move the appended suffix beginning at `first` after an existing slot.
    pub(super) fn move_suffix_after(&mut self, first: usize, after: usize) {
        let after_link = Link::to(after);
        let old_tail = self.links[first].previous;
        if old_tail == after_link {
            return;
        }
        let suffix_tail = self.last;
        self.join(old_tail, Link::NONE);
        let next = self.links[after].next;
        self.join(after_link, Link::to(first));
        self.join(suffix_tail, next);
    }

    fn join(&mut self, previous: Link, next: Link) {
        if let Some(slot) = previous.slot() {
            self.links[slot].next = next;
        } else {
            self.first = next;
        }
        if let Some(slot) = next.slot() {
            self.links[slot].previous = previous;
        } else {
            self.last = previous;
        }
    }

    #[cfg(any(debug_assertions, test))]
    pub(super) fn assert_invariants(&self, len: usize) {
        assert_eq!(self.links.len(), len);
        let mut previous = Link::NONE;
        let mut count = 0;
        for slot in self.iter() {
            assert!(count < len, "box slot order must be acyclic");
            assert_eq!(self.links[slot].previous, previous);
            previous = Link::to(slot);
            count += 1;
        }
        assert_eq!(count, len);
        assert_eq!(self.last, previous);
    }
}
