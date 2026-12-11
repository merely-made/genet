// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Route transferred WebGL canvases over the existing latest-frame slots.

use std::sync::atomic::{AtomicU64, Ordering};

use genet_canvas2d::{CanvasFrame, context::pixels::premultiply};

use super::*;

pub(super) struct Placeholder {
    id: u64,
    pub(super) dirty: bool,
    premultiplied: bool,
}

pub(super) struct AttachPlaceholder;

impl<E: ScriptEngine> NativeFn<E> for AttachPlaceholder {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let index = cx.arg(0);
        let placeholder = cx.arg(1);
        let index = cx.value_to_string(&index)?.parse::<usize>().ok();
        let placeholder = cx.value_to_string(&placeholder)?.parse::<u64>().ok();
        if let (Some(index), Some(id), Some(data)) = (index, placeholder, cx.host_data()) {
            if let Some(cell) = data.downcast_ref::<RefCell<HostState>>() {
                let mut host = cell.borrow_mut();
                if let Some(Some(slot)) = host.webgl_contexts.get_mut(index) {
                    let attributes = slot.dispatch(Command::GetContextAttributes);
                    slot.offscreen = Some(Placeholder {
                        id,
                        dirty: true,
                        premultiplied: matches!(attributes, Reply::Attributes(a) if a.premultiplied_alpha),
                    });
                }
            }
        }
        Ok(cx.make_null())
    }
}

impl HostState {
    pub(crate) fn take_webgl_frames(&mut self) -> Vec<(u64, CanvasFrame)> {
        self.webgl_contexts
            .iter_mut()
            .flatten()
            .filter_map(ContextSlot::take_frame)
            .collect()
    }
}

impl ContextSlot {
    fn take_frame(&mut self) -> Option<(u64, CanvasFrame)> {
        static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);
        let placeholder = self.offscreen.as_mut()?;
        if !std::mem::take(&mut placeholder.dirty) {
            return None;
        }
        let [width, height] = self.drawing_buffer;
        let area = u64::from(width) * u64::from(height);
        if area == 0 || area > crate::canvas::MAX_PIXELS {
            return None;
        }
        let Reply::Bytes(mut pixels) = self.handler.dispatch(Command::SnapshotCanvas) else {
            return None;
        };
        if pixels.len() as u64 != area * 4 {
            return None;
        }
        if !placeholder.premultiplied {
            premultiply(&mut pixels);
        }
        Some((
            placeholder.id,
            CanvasFrame {
                width,
                height,
                generation: NEXT_GENERATION.fetch_add(1, Ordering::Relaxed),
                pixels: pixels.into(),
                origin_clean: true,
            },
        ))
    }
}
