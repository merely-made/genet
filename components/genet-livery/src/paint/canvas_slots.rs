use std::sync::Arc;

use super::LiveryPaintList;
use crate::ImageSourceLookup;

#[derive(Clone, Debug)]
pub(crate) enum CanvasContent {
    Hidden,
    Nothing,
    Raster { image: usize, data: Arc<Vec<u8>> },
    Texture(u64),
    External,
}

#[derive(Clone, Debug)]
pub(crate) struct CanvasSlot {
    pub(crate) node: u64,
    pub(crate) content: CanvasContent,
}

impl LiveryPaintList {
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
