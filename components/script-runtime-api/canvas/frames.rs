use super::{CanvasRegistry, natives::is_canvas};
use crate::dom::adoption::resolve_owner;
use genet_canvas2d::CanvasFrame;
use genet_canvas2d::context::pixels::unpremultiply;
use genet_scripted_dom::NodeId;
use netrender::vello_backends::surface::{SurfacePixmap, premultiplied_pixmap};
use script_engine_api::{CallCx, NativeFn, ScriptEngine};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub(crate) struct FrameSlots(Arc<Mutex<BTreeMap<u64, CanvasFrame>>>);

impl FrameSlots {
    pub(crate) fn put(&self, placeholder: u64, frame: CanvasFrame) {
        if let Ok(mut slots) = self.0.lock() {
            slots.insert(placeholder, frame);
        }
    }

    pub(crate) fn take(&self) -> Vec<(u64, CanvasFrame)> {
        self.0
            .lock()
            .map(|mut slots| std::mem::take(&mut *slots).into_iter().collect())
            .unwrap_or_default()
    }

    pub(crate) fn take_within(&self, mut budget: u64) -> Vec<(u64, CanvasFrame)> {
        let Ok(mut slots) = self.0.lock() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        while let Some(entry) = slots.first_entry() {
            let size = entry.get().pixels.len() as u64;
            if !out.is_empty() && size > budget {
                break;
            }
            budget = budget.saturating_sub(size);
            out.push(entry.remove_entry());
        }
        out
    }
}

pub(super) struct Placeholder {
    node: NodeId,
    frame: Option<CanvasFrame>,
    bitmap: Option<(u64, Arc<Vec<u8>>)>,
}

impl CanvasRegistry {
    pub(crate) fn placeholder(&mut self, node: NodeId) -> u64 {
        self.next_placeholder += 1;
        let id = self.next_placeholder;
        self.placeholders.insert(
            id,
            Placeholder {
                node,
                frame: None,
                bitmap: None,
            },
        );
        self.placeholder_nodes.insert(node, id);
        id
    }

    pub(crate) fn receive_frame(
        &mut self,
        placeholder: u64,
        frame: CanvasFrame,
    ) -> Result<(), CanvasFrame> {
        let Some(slot) = self.placeholders.get_mut(&placeholder) else {
            return Err(frame);
        };
        slot.frame = Some(frame);
        Ok(())
    }

    pub(crate) fn commit_frames(&mut self) -> Vec<(u64, CanvasFrame)> {
        let mut out = Vec::new();
        for entry in self.entries.values_mut() {
            let Some(placeholder) = entry.placeholder else {
                continue;
            };
            entry.context.flush();
            let current = entry.context.generation();
            if entry.committed == Some(current) {
                continue;
            }
            entry.committed = Some(current);
            if let Some(frame) = entry.context.frame() {
                out.push((placeholder, frame));
            }
        }
        out
    }

    pub(super) fn refresh_placeholders(&mut self) {
        for (placeholder, frame) in self.commit_frames() {
            let _ = self.receive_frame(placeholder, frame);
        }
        for slot in self.placeholders.values_mut() {
            let Some(frame) = slot.frame.as_ref() else {
                continue;
            };
            if slot
                .bitmap
                .as_ref()
                .is_some_and(|(g, _)| *g == frame.generation)
            {
                continue;
            }
            let mut pixels = frame.pixels.to_vec();
            unpremultiply(&mut pixels);
            slot.bitmap = Some((frame.generation, Arc::new(pixels)));
        }
    }

    pub(super) fn placeholder_image(&self, placeholder: u64) -> Option<(Arc<SurfacePixmap>, bool)> {
        let frame = self.placeholders.get(&placeholder)?.frame.as_ref()?;
        let (w, h) = (
            u16::try_from(frame.width).ok()?,
            u16::try_from(frame.height).ok()?,
        );
        premultiplied_pixmap(frame.pixels.to_vec(), w, h)
            .ok()
            .map(|image| (Arc::new(image), frame.origin_clean))
    }

    pub(super) fn placeholder_bitmap(&self, node: NodeId) -> Option<(u32, u32, Arc<Vec<u8>>)> {
        let slot = self.placeholders.get(self.placeholder_nodes.get(&node)?)?;
        let frame = slot.frame.as_ref()?;
        let (_, pixels) = slot.bitmap.as_ref()?;
        Some((frame.width, frame.height, Arc::clone(pixels)))
    }

    pub(super) fn retain_placeholders(&mut self, live: &impl Fn(NodeId) -> bool) {
        let dead: Vec<u64> = self
            .placeholders
            .iter()
            .filter(|(_, slot)| !live(slot.node))
            .map(|(id, _)| *id)
            .collect();
        for id in dead {
            if let Some(slot) = self.placeholders.remove(&id) {
                self.placeholder_nodes.remove(&slot.node);
            }
        }
    }
}

pub(crate) struct MakePlaceholder;

impl<E: ScriptEngine> NativeFn<E> for MakePlaceholder {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let canvas = cx.arg(0);
        let Some(raw) = cx.reflector_data(&canvas) else {
            return Ok(cx.make_null());
        };
        let owned = resolve_owner(cx, raw)?;
        let node = owned.id();
        let id = {
            let mut host = owned.host().borrow_mut();
            if !is_canvas(&host.dom, node) || !host.canvas_contexts.insert(node.raw()) {
                None
            } else {
                Some(host.canvas.placeholder(node))
            }
        };
        match id {
            Some(id) => cx.make_string(&id.to_string()),
            None => Ok(cx.make_null()),
        }
    }
}
