use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use genet_canvas2d::CanvasSurface;
use netrender::vello_backends::surface::{
    CpuSurface, GpuSurface, GpuSurfaceRenderer, SurfaceBatch, SurfaceError, SurfaceReport,
};

enum Op {
    Apply(SurfaceBatch),
    Write([u32; 4], Vec<u8>),
    Clear,
}

struct Slot {
    surface: Option<GpuSurface>,
    ops: Vec<Op>,
    failed: usize,
    generation: u64,
}

pub const DEFAULT_QUEUE_LIMIT: usize = 256;

struct Shared {
    renderer: Option<GpuSurfaceRenderer>,
    queue_limit: usize,
    slots: HashMap<u64, Slot>,
    lost: bool,
    sync_waits: u64,
}

impl Shared {
    fn drain(&mut self, key: u64) {
        let Some(slot) = self.slots.get_mut(&key) else {
            return;
        };
        let ops = std::mem::take(&mut slot.ops);
        let (Some(surface), Some(renderer)) = (slot.surface.as_mut(), self.renderer.as_mut()) else {
            return;
        };
        for op in ops {
            let ok = match op {
                Op::Apply(batch) => surface.apply(renderer, &batch).is_ok(),
                Op::Write(region, pixels) => surface.write(renderer, region, &pixels).is_ok(),
                Op::Clear => {
                    surface.clear(renderer);
                    true
                },
            };
            if !ok {
                slot.failed += 1;
            }
        }
    }
}

#[derive(Clone)]
pub struct Canvas2dGpuHost {
    shared: Arc<Mutex<Shared>>,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

impl Canvas2dGpuHost {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self {
            shared: Arc::new(Mutex::new(Shared {
                renderer: Some(GpuSurfaceRenderer::new(&device, &queue)),
                queue_limit: DEFAULT_QUEUE_LIMIT,
                slots: HashMap::new(),
                lost: false,
                sync_waits: 0,
            })),
            device,
            queue,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().expect("GPU canvas lock")
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn matches_device(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        &self.device == device && &self.queue == queue
    }

    pub fn sync_waits(&self) -> u64 {
        self.lock().sync_waits
    }

    pub fn set_queue_limit(&self, limit: usize) {
        self.lock().queue_limit = limit.max(1);
    }

    pub fn failed_batches(&self) -> usize {
        self.lock().slots.values().map(|slot| slot.failed).sum()
    }

    pub fn live_canvases(&self) -> usize {
        self.lock().slots.len()
    }

    pub fn mark_lost(&self) {
        let mut shared = self.lock();
        shared.lost = true;
        for slot in shared.slots.values_mut() {
            slot.surface = None;
            slot.ops.clear();
        }
        shared.renderer = None;
    }

    pub fn draw_pending(&self) {
        let mut shared = self.lock();
        let keys: Vec<u64> = shared.slots.keys().copied().collect();
        for key in keys {
            shared.drain(key);
        }
    }
}

impl genet_canvas2d::SurfaceFactory for Canvas2dGpuHost {
    fn gpu(&self, width: u32, height: u32) -> Option<Box<dyn CanvasSurface>> {
        let mut shared = self.lock();
        if shared.lost {
            return None;
        }
        let surface = GpuSurface::new(shared.renderer.as_ref()?, width, height).ok()?;
        let key = crate::next_texture_key();
        shared.slots.insert(
            key,
            Slot {
                surface: Some(surface),
                ops: Vec::new(),
                failed: 0,
                generation: 1,
            },
        );
        Some(Box::new(GpuCanvas {
            key,
            size: (width, height),
            generation: 1,
            host: self.clone(),
        }))
    }
}

#[derive(Clone, Default)]
pub struct Canvas2dGpuSlot(Arc<Mutex<Option<Canvas2dGpuHost>>>);

impl Canvas2dGpuSlot {
    pub fn new(host: Canvas2dGpuHost) -> Self {
        Self(Arc::new(Mutex::new(Some(host))))
    }

    pub fn host(&self) -> Option<Canvas2dGpuHost> {
        self.0.lock().expect("GPU canvas slot").clone()
    }

    pub fn lose(&self) {
        if let Some(host) = self.0.lock().expect("GPU canvas slot").take() {
            host.mark_lost();
        }
    }

    pub fn restore(&self, host: Canvas2dGpuHost) {
        *self.0.lock().expect("GPU canvas slot") = Some(host);
    }
}

impl genet_canvas2d::SurfaceFactory for Canvas2dGpuSlot {
    fn gpu(&self, width: u32, height: u32) -> Option<Box<dyn CanvasSurface>> {
        self.host()?.gpu(width, height)
    }
}

struct GpuCanvas {
    key: u64,
    size: (u32, u32),
    generation: u64,
    host: Canvas2dGpuHost,
}

impl GpuCanvas {
    fn queue(&mut self, op: Op) {
        self.generation = self.generation.wrapping_add(1);
        let mut shared = self.host.lock();
        let limit = shared.queue_limit;
        let Some(slot) = shared.slots.get_mut(&self.key) else {
            return;
        };
        if slot.surface.is_none() {
            return;
        }
        slot.ops.push(op);
        slot.generation = self.generation;
        if slot.ops.len() >= limit {
            shared.drain(self.key);
        }
    }
}

impl Drop for GpuCanvas {
    fn drop(&mut self) {
        self.host.lock().slots.remove(&self.key);
    }
}

impl CanvasSurface for GpuCanvas {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn generation(&self) -> u64 {
        self.generation
    }

    fn apply(&mut self, batch: &SurfaceBatch) -> Result<SurfaceReport, SurfaceError> {
        self.queue(Op::Apply(batch.clone()));
        Ok(SurfaceReport::default())
    }

    fn read(&self, region: [u32; 4], out: &mut [u8]) -> Result<(), SurfaceError> {
        let mut shared = self.host.lock();
        shared.drain(self.key);
        let shared = &mut *shared;
        let live = shared.slots.get(&self.key).and_then(|s| s.surface.as_ref());
        match (live, shared.renderer.as_ref()) {
            (Some(surface), Some(renderer)) => {
                shared.sync_waits += 1;
                surface.read(renderer, region, out)
            },
            _ => {
                out.fill(0);
                Ok(())
            },
        }
    }

    fn write(&mut self, region: [u32; 4], pixels: &[u8]) -> Result<(), SurfaceError> {
        self.queue(Op::Write(region, pixels.to_vec()));
        Ok(())
    }

    fn clear(&mut self) {
        self.queue(Op::Clear);
    }

    fn texture_key(&self) -> Option<u64> {
        Some(self.key)
    }

    fn download(&self) -> Option<CpuSurface> {
        let mut shared = self.host.lock();
        shared.drain(self.key);
        let shared = &mut *shared;
        let live = shared.slots.get(&self.key)?.surface.as_ref();
        match (live, shared.renderer.as_ref()) {
            (Some(surface), Some(renderer)) => {
                shared.sync_waits += 1;
                surface.download(renderer).ok()
            },
            _ => CpuSurface::new(self.size.0, self.size.1).ok(),
        }
    }

    fn lost(&self) -> bool {
        self.host
            .lock()
            .slots
            .get(&self.key)
            .is_none_or(|slot| slot.surface.is_none())
    }
}

#[derive(Default)]
pub struct Canvas2dImages {
    staged: HashSet<netrender::ImageKey>,
}

impl Canvas2dImages {
    pub fn staged_count(&self) -> usize {
        self.staged.len()
    }

    pub fn clear(&mut self, renderer: &netrender::Renderer) {
        for key in self.staged.drain() {
            renderer.unregister_external_image(key);
        }
    }

    pub fn sync(
        &mut self,
        host: &Canvas2dGpuHost,
        renderer: &netrender::Renderer,
        keys: impl IntoIterator<Item = u64>,
    ) -> Result<(), &'static str> {
        let core = &renderer.wgpu_device.core;
        if !host.matches_device(&core.device, &core.queue) {
            return Err("GPU canvases belong to a different render device");
        }
        let mut shared = host.lock();
        let all: Vec<u64> = shared.slots.keys().copied().collect();
        for key in all {
            shared.drain(key);
        }
        let mut desired = HashSet::new();
        for key in keys {
            let Some(slot) = shared.slots.get(&key) else {
                continue;
            };
            let Some(surface) = slot.surface.as_ref() else {
                continue;
            };
            let image_key = netrender::external_image_key(key);
            let texture = surface.texture();
            renderer.stage_external_image(
                image_key,
                &texture.create_view(&wgpu::TextureViewDescriptor::default()),
                [texture.width(), texture.height()],
                netrender::SourceAlpha::Premultiplied,
                slot.generation,
            );
            desired.insert(image_key);
        }
        for stale in self.staged.difference(&desired) {
            renderer.unregister_external_image(*stale);
        }
        self.staged = desired;
        Ok(())
    }
}
