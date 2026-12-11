// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Canvas 2D contexts for this host: element-owned and offscreen, keyed by
//! a registry id the bootstrap keeps on each context object. Drawing is
//! recorded in script and decoded here at flush points (`genet-canvas2d`).

mod frames;
mod image_load;
mod images;
mod loss;
mod natives;
mod wire;

pub(crate) use frames::FrameSlots;

pub(crate) use natives::install;

use genet_canvas2d::cmd::ImageSource;
use genet_canvas2d::{CanvasBackendPolicy, Context2d, SurfaceFactory, make_surface};
use genet_fonts::FontSet;
use genet_scripted_dom::NodeId;
use netrender::vello_backends::surface::SurfacePixmap;
use std::collections::HashMap;
use std::sync::Arc;

/// Largest canvas bitmap, in pixels, a context will allocate.
pub(crate) const MAX_PIXELS: u64 = 16 * 1024 * 1024;

pub(crate) struct CanvasEntry {
    pub(crate) context: Context2d,
    /// The canvas element, or `None` for an `OffscreenCanvas`.
    pub(crate) node: Option<NodeId>,
    /// Straight-alpha pixels for paint, with the generation they show.
    bitmap: Option<(u64, Arc<Vec<u8>>)>,
    /// The placeholder an `OffscreenCanvas` from `transferControlToOffscreen`
    /// commits to, and the generation it last committed.
    placeholder: Option<u64>,
    committed: Option<u64>,
    loss: loss::Loss,
    /// The size a resize asked for while the context was lost.
    lost_size: Option<(u32, u32)>,
    /// An element canvas without `willReadFrequently`: the policy may put
    /// its bitmap on the GPU.
    gpu: bool,
}

#[derive(Default)]
pub(crate) struct CanvasRegistry {
    entries: HashMap<u32, CanvasEntry>,
    by_node: HashMap<NodeId, u32>,
    next: u32,
    /// Image sources recorded commands name, by id.
    images: Images,
    next_image: u32,
    /// Fonts each new context clones; made on first use.
    fonts: Option<FontSet>,
    pub(crate) policy: CanvasBackendPolicy,
    /// The host's GPU surfaces, for element canvases the policy promotes.
    pub(crate) gpu: Option<Arc<dyn SurfaceFactory>>,
    /// Image requests delaying the document's load event.
    load: image_load::LoadDelay,
    placeholders: HashMap<u64, frames::Placeholder>,
    placeholder_nodes: HashMap<NodeId, u64>,
    next_placeholder: u64,
}

#[derive(Default)]
struct Images(HashMap<u32, images::ImagePixels>);

impl ImageSource for Images {
    fn image(&self, id: u32) -> Option<Arc<SurfacePixmap>> {
        self.0.get(&id).map(|image| Arc::clone(&image.canvas))
    }
}

/// A bitmap size a canvas may allocate; `None` draws nothing.
pub(crate) fn admissible(width: u32, height: u32) -> bool {
    u64::from(width) * u64::from(height) <= MAX_PIXELS
}

impl CanvasRegistry {
    /// A new context with a `width` x `height` bitmap.
    pub(crate) fn create(
        &mut self,
        node: Option<NodeId>,
        (width, height): (u32, u32),
        opaque: bool,
        placeholder: Option<u64>,
    ) -> u32 {
        let surface = admissible(width, height)
            .then(|| make_surface(self.policy, None, width, height))
            .flatten();
        let fonts = self.fonts.get_or_insert_with(FontSet::new).clone();
        let id = self.next;
        self.next = self.next.wrapping_add(1);
        self.entries.insert(
            id,
            CanvasEntry {
                context: Context2d::new(surface, fonts, opaque),
                node,
                bitmap: None,
                placeholder,
                committed: None,
                loss: loss::Loss::Live,
                lost_size: None,
                gpu: false,
            },
        );
        if let Some(node) = node {
            self.by_node.insert(node, id);
        }
        id
    }

    /// Let the policy move a new element canvas's bitmap to the GPU.
    pub(crate) fn allow_gpu(&mut self, id: u32) {
        let (policy, gpu) = (self.policy, self.gpu.clone());
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };
        entry.gpu = true;
        let (width, height) = entry.context.size();
        if policy != CanvasBackendPolicy::PreferGpu || !admissible(width, height) {
            return;
        }
        if let Some(surface) = gpu.as_deref().and_then(|f| f.gpu(width, height)) {
            entry.context.replace_surface(Some(surface));
        }
    }

    pub(crate) fn by_node(&self, node: NodeId) -> Option<u32> {
        self.by_node.get(&node).copied()
    }

    pub(crate) fn entry_mut(&mut self, id: u32) -> Option<&mut CanvasEntry> {
        self.entries.get_mut(&id)
    }

    /// Decode recorded commands onto a context.
    pub(crate) fn run(&mut self, id: u32, values: &[f64], strings: &[u16]) -> bool {
        let Some(entry) = self.entries.get_mut(&id) else {
            return false;
        };
        genet_canvas2d::cmd::run(&mut entry.context, values, strings, &self.images).is_ok()
    }

    /// Replace a context's bitmap: the canvas was resized or reset.
    pub(crate) fn resize(&mut self, id: u32, (width, height): (u32, u32)) {
        let (policy, gpu) = (self.policy, self.gpu.clone());
        if let Some(entry) = self.entry_mut(id) {
            // A lost context stays lost through a resize; restoration makes
            // the bitmap at the size the canvas has then.
            if entry.loss != loss::Loss::Live {
                entry.context.reset();
                entry.lost_size = Some((width, height));
                return;
            }
            let factory = gpu.as_deref().filter(|_| entry.gpu);
            let surface = admissible(width, height)
                .then(|| make_surface(policy, factory, width, height))
                .flatten();
            entry.context.replace_surface(surface);
            entry.bitmap = None;
        }
    }

    pub(crate) fn add_image(&mut self, image: Arc<SurfacePixmap>) -> u32 {
        self.add_bitmap(images::ImagePixels { canvas: image, straight: None })
    }

    fn add_bitmap(&mut self, image: images::ImagePixels) -> u32 {
        let id = self.next_image;
        self.next_image = self.next_image.wrapping_add(1);
        self.images.0.insert(id, image);
        id
    }

    pub(crate) fn release_image(&mut self, id: u32) {
        self.images.0.remove(&id);
    }

    pub(crate) fn release(&mut self, id: u32) {
        if let Some(node) = self.entries.remove(&id).and_then(|entry| entry.node) {
            self.by_node.remove(&node);
        }
    }

    /// Drop contexts whose canvas element is gone.
    pub(crate) fn retain_nodes(&mut self, live: impl Fn(NodeId) -> bool) {
        let dead: Vec<u32> = self
            .entries
            .iter()
            .filter(|(_, e)| e.node.is_some_and(|node| !live(node)))
            .map(|(id, _)| *id)
            .collect();
        for id in dead {
            self.release(id);
        }
        self.retain_placeholders(&live);
    }

    /// Apply pending drawing everywhere and refresh paint bitmaps that changed.
    pub(crate) fn flush_for_paint(&mut self) {
        self.refresh_placeholders();
        for entry in self.entries.values_mut().filter(|e| e.node.is_some()) {
            entry.context.flush();
            // A GPU bitmap paints through its texture, not as an image.
            if entry.context.texture_key().is_some() {
                entry.bitmap = None;
                continue;
            }
            let current = entry.context.generation();
            if entry.bitmap.as_ref().is_some_and(|(g, _)| *g == current) {
                continue;
            }
            entry.bitmap = entry.context.frame().map(|frame| {
                let mut pixels = frame.pixels.to_vec();
                genet_canvas2d::context::pixels::unpremultiply(&mut pixels);
                (frame.generation, Arc::new(pixels))
            });
        }
    }

    /// The texture key of a GPU-backed canvas element.
    pub(crate) fn texture(&self, node: NodeId) -> Option<u64> {
        let entry = self.by_node.get(&node).and_then(|id| self.entries.get(id))?;
        entry.context.texture_key()
    }

    /// The straight-alpha bitmap paint shows for a canvas element.
    pub(crate) fn bitmap(&self, node: NodeId) -> Option<(u32, u32, Arc<Vec<u8>>)> {
        let Some(entry) = self.by_node.get(&node).and_then(|id| self.entries.get(id)) else {
            return self.placeholder_bitmap(node);
        };
        let (width, height) = entry.context.size();
        let (_, pixels) = entry.bitmap.as_ref()?;
        Some((width, height, Arc::clone(pixels)))
    }
}

impl crate::HostState {
    /// Straight-alpha RGBA pixels in the element's own bitmap coordinates,
    /// as of the last [`Self::flush_canvases`].
    pub fn canvas_2d_bitmap(&self, node: NodeId) -> Option<(u32, u32, Arc<Vec<u8>>)> {
        self.canvas.bitmap(node)
    }

    /// The external texture a GPU-backed canvas element paints through.
    /// Paint retains canvas items by node, so a canvas that redraws (on
    /// either surface) re-emits nothing.
    pub fn canvas_2d_texture(&self, node: NodeId) -> Option<u64> {
        self.canvas.texture(node)
    }

    /// Install the host's GPU canvas surfaces and the policy that uses them.
    /// Existing canvases keep their surfaces until resized.
    pub fn set_canvas_backend(
        &mut self,
        policy: CanvasBackendPolicy,
        gpu: Option<Arc<dyn SurfaceFactory>>,
    ) {
        self.canvas.policy = policy;
        self.canvas.gpu = gpu;
    }

    /// Apply recorded canvas drawing before paint reads the bitmaps.
    pub fn flush_canvases(&mut self) {
        self.canvas.flush_for_paint();
    }
}
