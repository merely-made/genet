use std::ops::Range;

use super::{CssOverflow, LayoutDom, LiveryPaintList, StylePlane};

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
    let holds_window_boxes = list
        .window_slots
        .iter()
        .any(|slot| slot.command_index >= start);
    if clips == 1
        && !holds_window_boxes
        && styles.get(node).is_some_and(|style| {
            style.overflow_x == CssOverflow::Auto
                && style.overflow_y == CssOverflow::Auto
                && style.text_overflow.is_clip()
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
