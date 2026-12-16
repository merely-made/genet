// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! GPU-backed Canvas 2D bitmaps on the shared device (R2, R11). Script only
//! records: a canvas's batches queue here, and the host draws them when it
//! stages the frame. A script read waits for the GPU once and moves the
//! canvas to the CPU.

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
    /// `None` once the device is lost.
    surface: Option<GpuSurface>,
    ops: Vec<Op>,
    /// Batches the GPU renderer refused when drawn.
    failed: usize,
    /// Recorded changes, so a staged view refreshes when the pixels do.
    generation: u64,
}

/// Queued operations a canvas may hold before they are drawn without
/// waiting for a frame (R11's admission bound).
pub const DEFAULT_QUEUE_LIMIT: usize = 256;

struct Shared {
    /// `None` once the device is lost: its pipelines and textures go with it.
    renderer: Option<GpuSurfaceRenderer>,
    queue_limit: usize,
    slots: HashMap<u64, Slot>,
    lost: bool,
    /// Times script made the GPU wait: reads and demotions (R11 asks for
    /// this to stay near zero on the GPU path).
    sync_waits: u64,
}

impl Shared {
    /// Draw a slot's queued operations.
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

/// The GPU canvases of one device. Clones share it.
#[derive(Clone)]
pub struct Canvas2dGpuHost {
    shared: Arc<Mutex<Shared>>,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

impl Canvas2dGpuHost {
    /// Build from the render core's device; this makes no second device.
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

    /// Whether these handles belong to the device that owns the canvases.
    pub fn matches_device(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        &self.device == device && &self.queue == queue
    }

    /// Times script waited for the GPU (reads and demotions).
    pub fn sync_waits(&self) -> u64 {
        self.lock().sync_waits
    }

    /// How many operations a canvas queues before drawing them at once.
    pub fn set_queue_limit(&self, limit: usize) {
        self.lock().queue_limit = limit.max(1);
    }

    /// Batches the GPU refused when drawn, across live canvases.
    pub fn failed_batches(&self) -> usize {
        self.lock().slots.values().map(|slot| slot.failed).sum()
    }

    /// Live GPU canvases.
    pub fn live_canvases(&self) -> usize {
        self.lock().slots.len()
    }

    /// The device was lost: every GPU canvas drops its pixels and reports
    /// itself lost to script, which fires `contextlost` (R4).
    pub fn mark_lost(&self) {
        let mut shared = self.lock();
        shared.lost = true;
        for slot in shared.slots.values_mut() {
            slot.surface = None;
            slot.ops.clear();
        }
        shared.renderer = None;
    }

    /// Draw every canvas's queued batches; the frame stages after this.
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

/// The host a document's canvases draw on, swapped across device recovery.
/// Canvases made on a lost host report themselves lost; the context's
/// restoration asks this slot again and gets the new device's host.
#[derive(Clone, Default)]
pub struct Canvas2dGpuSlot(Arc<Mutex<Option<Canvas2dGpuHost>>>);

impl Canvas2dGpuSlot {
    pub fn new(host: Canvas2dGpuHost) -> Self {
        Self(Arc::new(Mutex::new(Some(host))))
    }

    /// The current host.
    pub fn host(&self) -> Option<Canvas2dGpuHost> {
        self.0.lock().expect("GPU canvas slot").clone()
    }

    /// The device was lost: drop every canvas's pixels and the host.
    pub fn lose(&self) {
        if let Some(host) = self.0.lock().expect("GPU canvas slot").take() {
            host.mark_lost();
        }
    }

    /// Install the recovered device's host.
    pub fn restore(&self, host: Canvas2dGpuHost) {
        *self.0.lock().expect("GPU canvas slot") = Some(host);
    }
}

impl genet_canvas2d::SurfaceFactory for Canvas2dGpuSlot {
    fn gpu(&self, width: u32, height: u32) -> Option<Box<dyn CanvasSurface>> {
        self.host()?.gpu(width, height)
    }
}

/// Script's handle on one GPU canvas. Its generation counts recorded
/// changes, so paint sees a new frame before the GPU has drawn it.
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
        // A lost canvas draws nothing; nothing will drain it.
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
            // Lost: transparent black.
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

/// The GPU canvases staged into one renderer.
#[derive(Default)]
pub struct Canvas2dImages {
    staged: HashSet<netrender::ImageKey>,
}

impl Canvas2dImages {
    pub fn staged_count(&self) -> usize {
        self.staged.len()
    }

    /// Retire this renderer's canvas views before detaching it.
    pub fn clear(&mut self, renderer: &netrender::Renderer) {
        for key in self.staged.drain() {
            renderer.unregister_external_image(key);
        }
    }

    /// Draw pending batches, then stage the canvases among `keys` (the
    /// frame's external texture draws) and retire the rest.
    ///
    /// # Errors
    /// When the renderer and canvas host use different devices.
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
        // Draw and stage under one lock, so a staged generation is never
        // newer than the pixels drawn.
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
