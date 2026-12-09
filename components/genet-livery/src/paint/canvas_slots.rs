// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Retained canvas items. A cached frame keeps each canvas element's content
//! as a slot keyed by its node, so a canvas that only redrew patches its
//! image in place instead of re-emitting the list. A GPU canvas's texture is
//! staged each frame by the host and never touches the list.

use std::sync::Arc;

use super::LiveryPaintList;
use crate::ImageSourceLookup;

#[derive(Clone, Debug)]
pub(crate) enum CanvasContent {
    /// The canvas was not painted (no box, or an empty one): its pixels
    /// cannot change the frame until layout does.
    Hidden,
    /// Painted, with nothing to show.
    Nothing,
    /// A software bitmap in `images[image]`.
    Raster { image: usize, data: Arc<Vec<u8>> },
    /// A GPU-backed 2D canvas's texture.
    Texture(u64),
    /// A texture bound through the DOM (WebGL); DOM mutation re-emits.
    External,
}

#[derive(Clone, Debug)]
pub(crate) struct CanvasSlot {
    pub(crate) node: u64,
    pub(crate) content: CanvasContent,
}

impl LiveryPaintList {
    /// Bring the canvas pixels of a cached frame up to date, as
    /// `generation`: whether any changed. `None` when a canvas changed what
    /// it shows (gained or lost a bitmap, or moved between CPU and GPU), and
    /// the list must be emitted again.
    pub fn refresh_canvases(
        &mut self,
        sources: &dyn ImageSourceLookup,
        generation: u64,
    ) -> Option<bool> {
        let mut changed = false;
        for index in 0..self.canvas_slots.len() {
            let node = self.canvas_slots[index].node;
            let texture = sources.canvas_texture(node);
            match (&self.canvas_slots[index].content, texture) {
                (CanvasContent::Hidden | CanvasContent::External, _) => continue,
                (CanvasContent::Texture(key), Some(now)) if *key == now => continue,
                (_, Some(_)) | (CanvasContent::Texture(_), None) => return None,
                _ => {},
            }
            let bitmap = sources.canvas_bitmap(node);
            let CanvasContent::Raster { image, data } = &mut self.canvas_slots[index].content
            else {
                if bitmap.is_some() {
                    return None;
                }
                continue;
            };
            let now = bitmap?;
            if Arc::ptr_eq(data, &now.data) {
                continue;
            }
            *data = Arc::clone(&now.data);
            let resource = &mut self.images[*image];
            resource.width = now.width;
            resource.height = now.height;
            resource.data = now.data;
            changed = true;
        }
        if changed {
            self.generation = generation;
        }
        Some(changed)
    }
}
