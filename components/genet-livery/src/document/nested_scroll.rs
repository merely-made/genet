// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::{LayoutDom, LiveryDocument, LiveryPaintList};
use crate::NestedScrollSlot;

pub(super) struct RetainedNestedPaint {
    owner: u64,
    flat_stale: bool,
}

impl<D> LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + std::hash::Hash,
{
    /// Offer the canonical commands for one scrollport with its current offset.
    /// The host's acceptance lets later input reuse those commands. Ordinary
    /// frame preparation rebuilds them before reading a deferred scroll.
    pub fn with_nested_scroll_paint<R>(
        &mut self,
        width: u32,
        height: u32,
        place: impl FnOnce(&LiveryPaintList, NestedScrollSlot, (f32, f32)) -> Option<R>,
    ) -> Option<R> {
        self.prepare_frame(width, height).ok()?;
        if self.scroll != (0.0, 0.0) || self.has_sticky_positioning() {
            return None;
        }
        let (_, paint) = self.cached.as_ref()?;
        let slot = paint.nested_scroll_slot?;
        let offset = self
            .nested_scroll
            .iter()
            .find_map(|(&node, &offset)| (self.dom.opaque_id(node) == slot.owner).then_some(offset))
            .unwrap_or_default();
        let output = place(paint, slot, offset)?;
        self.retained_nested_paint
            .get_or_insert(RetainedNestedPaint {
                owner: slot.owner,
                flat_stale: false,
            });
        Some(output)
    }

    pub(super) fn nested_scroll_changed(&mut self, node: D::NodeId) {
        if let Some(paint) = &mut self.retained_nested_paint
            && paint.owner == self.dom.opaque_id(node)
        {
            paint.flat_stale = true;
        } else {
            self.cached = None;
            self.retained_nested_paint = None;
        }
    }

    pub(super) fn flush_deferred_nested_paint(&mut self) {
        if self
            .retained_nested_paint
            .take()
            .is_some_and(|paint| paint.flat_stale)
        {
            self.cached = None;
        }
    }
}
