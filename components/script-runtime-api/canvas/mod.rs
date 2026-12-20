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

pub(crate) use genet_canvas2d::MAX_PIXELS;

pub(crate) struct CanvasEntry {
    pub(crate) context: Context2d,
    pub(crate) node: Option<NodeId>,
    bitmap: Option<(u64, Arc<Vec<u8>>)>,
    placeholder: Option<u64>,
    committed: Option<u64>,
    loss: loss::Loss,
    lost_size: Option<(u32, u32)>,
    gpu: bool,
}

#[derive(Default)]
pub(crate) struct CanvasRegistry {
    entries: HashMap<u32, CanvasEntry>,
    by_node: HashMap<NodeId, u32>,
    next: u32,
    images: Images,
    next_image: u32,
    fonts: Option<FontSet>,
    pub(crate) policy: CanvasBackendPolicy,
    pub(crate) gpu: Option<Arc<dyn SurfaceFactory>>,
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

pub(crate) fn admissible(width: u32, height: u32) -> bool {
    u64::from(width) * u64::from(height) <= MAX_PIXELS
}

impl CanvasRegistry {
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

    pub(crate) fn run(&mut self, id: u32, values: &[f64], strings: &[u16]) -> bool {
        let Some(entry) = self.entries.get_mut(&id) else {
            return false;
        };
        genet_canvas2d::cmd::run(&mut entry.context, values, strings, &self.images).is_ok()
    }

    pub(crate) fn resize(&mut self, id: u32, (width, height): (u32, u32)) {
        let (policy, gpu) = (self.policy, self.gpu.clone());
        if let Some(entry) = self.entry_mut(id) {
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

    pub(crate) fn flush_for_paint(&mut self) {
        self.refresh_placeholders();
        for entry in self.entries.values_mut().filter(|e| e.node.is_some()) {
            entry.context.flush();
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

    pub(crate) fn texture(&self, node: NodeId) -> Option<u64> {
        let entry = self.by_node.get(&node).and_then(|id| self.entries.get(id))?;
        entry.context.texture_key()
    }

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
    pub fn canvas_2d_bitmap(&self, node: NodeId) -> Option<(u32, u32, Arc<Vec<u8>>)> {
        self.canvas.bitmap(node)
    }

    pub fn canvas_2d_texture(&self, node: NodeId) -> Option<u64> {
        self.canvas.texture(node)
    }

    pub fn set_canvas_backend(
        &mut self,
        policy: CanvasBackendPolicy,
        gpu: Option<Arc<dyn SurfaceFactory>>,
    ) {
        self.canvas.policy = policy;
        self.canvas.gpu = gpu;
    }

    pub fn flush_canvases(&mut self) {
        self.canvas.flush_for_paint();
    }
}
