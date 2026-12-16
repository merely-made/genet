/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Byte-offset spans. Preprocessing may give generated tokens distinct
//! compiler offsets, which diagnostics map back to authored source.

/// Half-open byte range `[start, end)` in the original source.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        debug_assert!(end >= start);
        Self { start, end }
    }

    pub fn merge(self, other: Span) -> Span {
        Span {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }

    pub fn slice<'a>(&self, src: &'a str) -> &'a str {
        &src[self.start..self.end]
    }
}

/// Resolve a byte offset to a 1-based (line, column). Walks once per call;
/// fine for diagnostics, not a hot path.
pub fn line_column(src: &str, offset: usize) -> (u32, u32) {
    let prefix = &src.as_bytes()[..offset.min(src.len())];
    let mut line = 1;
    let mut line_start = 0;
    let mut index = 0;
    while let Some(&byte) = prefix.get(index) {
        index += 1;
        if matches!(byte, b'\r' | b'\n') {
            if matches!(
                (byte, prefix.get(index)),
                (b'\r', Some(b'\n')) | (b'\n', Some(b'\r'))
            ) {
                index += 1;
            }
            line += 1;
            line_start = index;
        }
    }
    (line, (prefix.len() - line_start) as u32 + 1)
}
