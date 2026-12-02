// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::ops::Range;

use super::{CssOverflow, LayoutDom, LiveryPaintList, StylePlane};

/// A scrollport's contents and the optional scroll transform around them.
/// Indices refer to the canonical paint list before root scroll or host splices.
#[derive(Clone, Copy, Debug)]
pub struct NestedScrollSlot {
    pub(crate) owner: u64,
    start: usize,
    end: usize,
    wrapped: bool,
}

impl NestedScrollSlot {
    pub fn replacement_range(self) -> Range<usize> {
        self.start..self.end
    }

    pub fn contents_range(self) -> Range<usize> {
        let wrapper = usize::from(self.wrapped);
        self.start + wrapper..self.end - wrapper
    }

    pub(super) fn shift_for_canvas(&mut self) {
        self.start += 1;
        self.end += 1;
    }
}

pub(super) fn record<D: LayoutDom>(
    list: &mut LiveryPaintList,
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    node: D::NodeId,
    clips: usize,
    start: usize,
    wrapped: bool,
) where
    D::NodeId: Copy + Eq + std::hash::Hash,
{
    if clips == 1
        && styles.get(node).is_some_and(|style| {
            style.overflow_x == CssOverflow::Auto && style.overflow_y == CssOverflow::Auto
        })
    {
        list.nested_scroll_slot = Some(NestedScrollSlot {
            owner: dom.opaque_id(node),
            start,
            end: list.commands.len(),
            wrapped,
        });
    }
}
