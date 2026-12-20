use super::WebGlError;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug)]
struct DeviceBudget {
    device: wgpu::Device,
    bytes: Mutex<Bytes>,
}

#[derive(Debug)]
struct Bytes {
    limit: u64,
    live: u64,
}

#[derive(Clone, Debug)]
pub struct WebGlDevice {
    host: Arc<DeviceBudget>,
    reclaimable: Arc<AtomicU64>,
}

impl std::ops::Deref for WebGlDevice {
    type Target = wgpu::Device;
    fn deref(&self) -> &Self::Target {
        &self.host.device
    }
}

impl From<wgpu::Device> for WebGlDevice {
    fn from(device: wgpu::Device) -> Self {
        let side = u64::from(device.limits().max_texture_dimension_2d);
        let bytes = Bytes {
            limit: (side * side).saturating_mul(16).max(2 << 30),
            live: 0,
        };
        Self {
            host: Arc::new(DeviceBudget {
                device,
                bytes: Mutex::new(bytes),
            }),
            reclaimable: Default::default(),
        }
    }
}

impl WebGlDevice {
    pub(crate) fn for_context(&self) -> Self {
        Self {
            host: self.host.clone(),
            reclaimable: Default::default(),
        }
    }

    pub(crate) fn needs_replacement_credit(&self, required: u64) -> bool {
        let bytes = self.host.bytes.lock().unwrap();
        let keeping_others = bytes.live - self.reclaimable.load(Ordering::Relaxed);
        bytes.live.saturating_add(required) > bytes.limit
            && keeping_others.saturating_add(required) <= bytes.limit
    }

    pub fn set_limit(&self, limit: u64) {
        self.host.bytes.lock().unwrap().limit = limit;
    }
    pub fn limit(&self) -> u64 {
        self.host.bytes.lock().unwrap().limit
    }
    pub fn live_bytes(&self) -> u64 {
        self.host.bytes.lock().unwrap().live
    }
}

#[derive(Debug)]
pub(super) struct Lease {
    budget: WebGlDevice,
    size: u64,
    staged: AtomicUsize,
}

pub(super) fn reserve(device: &WebGlDevice, size: u64) -> Result<Lease, WebGlError> {
    let budget = device.clone();
    {
        let mut bytes = budget.host.bytes.lock().unwrap();
        bytes.live = bytes
            .live
            .checked_add(size)
            .filter(|n| *n <= bytes.limit)
            .ok_or(WebGlError::OutOfMemory)?;
        budget.reclaimable.fetch_add(size, Ordering::Relaxed);
    }
    Ok(Lease {
        budget,
        size,
        staged: AtomicUsize::new(0),
    })
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut bytes = self.budget.host.bytes.lock().unwrap();
        bytes.live -= self.size;
        self.budget
            .reclaimable
            .fetch_sub(self.size, Ordering::Relaxed);
    }
}

impl Lease {
    pub(super) fn track<T>(self, resource: T) -> Store<T> {
        Store {
            resource,
            lease: Arc::new(self),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Store<T> {
    resource: T,
    lease: Arc<Lease>,
}

impl<T> std::ops::Deref for Store<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.resource
    }
}

impl<T: PartialEq> PartialEq for Store<T> {
    fn eq(&self, other: &Self) -> bool {
        self.resource == other.resource
    }
}

pub(crate) type Buffer = Store<wgpu::Buffer>;
pub(crate) type Texture = Store<wgpu::Texture>;
pub(crate) type View = Store<wgpu::TextureView>;

pub struct StagedCanvasView(View);

impl StagedCanvasView {
    pub fn view(&self) -> &wgpu::TextureView {
        &self.0
    }
}

impl Drop for StagedCanvasView {
    fn drop(&mut self) {
        let lease = &self.0.lease;
        let _guard = lease.budget.host.bytes.lock().unwrap();
        if lease.staged.fetch_sub(1, Ordering::Relaxed) == 1 {
            lease
                .budget
                .reclaimable
                .fetch_add(lease.size, Ordering::Relaxed);
        }
    }
}

impl Texture {
    pub(crate) fn stage(&self) -> StagedCanvasView {
        let view = self.retained_view(&Default::default());
        let _guard = self.lease.budget.host.bytes.lock().unwrap();
        if self.lease.staged.fetch_add(1, Ordering::Relaxed) == 0 {
            self.lease
                .budget
                .reclaimable
                .fetch_sub(self.lease.size, Ordering::Relaxed);
        }
        StagedCanvasView(view)
    }

    pub(crate) fn retain(&self, view: wgpu::TextureView) -> View {
        Store {
            resource: view,
            lease: self.lease.clone(),
        }
    }

    pub(crate) fn retained_view(&self, desc: &wgpu::TextureViewDescriptor<'_>) -> View {
        self.retain(self.create_view(desc))
    }
}

pub(super) fn texture_bytes(desc: &wgpu::TextureDescriptor<'_>) -> Result<u64, WebGlError> {
    let (bw, bh) = desc.format.block_dimensions();
    let block = desc
        .format
        .block_copy_size(None)
        .unwrap_or(match desc.format {
            wgpu::TextureFormat::Depth32FloatStencil8 => 8,
            _ => 4,
        });
    let mut total = 0u64;
    let mut extent = desc.size;
    for _ in 0..desc.mip_level_count {
        let bytes = [
            extent.width.div_ceil(bw),
            extent.height.div_ceil(bh),
            extent.depth_or_array_layers,
            block,
            desc.sample_count,
        ]
        .into_iter()
        .try_fold(1u64, |n, v| n.checked_mul(u64::from(v)))
        .ok_or(WebGlError::OutOfMemory)?;
        total = total.checked_add(bytes).ok_or(WebGlError::OutOfMemory)?;
        extent.width = (extent.width / 2).max(1);
        extent.height = (extent.height / 2).max(1);
        if desc.dimension == wgpu::TextureDimension::D3 {
            extent.depth_or_array_layers = (extent.depth_or_array_layers / 2).max(1);
        }
    }
    Ok(total)
}
