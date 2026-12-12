// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Live logical WebGL allocations. The renderer also uses the device; driver
//! heaps, internal staging and unrelated consumers are not WebGL stores.

use super::WebGlError;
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

/// One render host's WebGL allocation domain. Pass clones to its contexts.
/// Native device IDs are instance-local, so equality is not a safe key for
/// a global registry. Retired stores retain only their own host's budget.
#[derive(Clone, Debug)]
pub struct WebGlDevice(Arc<DeviceBudget>);

impl std::ops::Deref for WebGlDevice {
    type Target = wgpu::Device;
    fn deref(&self) -> &Self::Target {
        &self.0.device
    }
}

impl From<wgpu::Device> for WebGlDevice {
    fn from(device: wgpu::Device) -> Self {
        // Use the enabled device's single-buffer ceiling as the aggregate
        // default rather than assuming dedicated memory or a fixed VRAM size.
        let bytes = Bytes {
            limit: device.limits().max_buffer_size,
            live: 0,
        };
        Self(Arc::new(DeviceBudget {
            device,
            bytes: Mutex::new(bytes),
        }))
    }
}

impl WebGlDevice {
    /// Existing stores survive a reduction. Further growth requires headroom.
    pub fn set_limit(&self, limit: u64) {
        self.0.bytes.lock().unwrap().limit = limit;
    }
    pub fn limit(&self) -> u64 {
        self.0.bytes.lock().unwrap().limit
    }
    pub fn live_bytes(&self) -> u64 {
        self.0.bytes.lock().unwrap().live
    }
}

#[derive(Debug)]
pub(super) struct Lease {
    budget: WebGlDevice,
    size: u64,
}

pub(super) fn reserve(device: &WebGlDevice, size: u64) -> Result<Lease, WebGlError> {
    let budget = device.clone();
    {
        let mut bytes = budget.0.bytes.lock().unwrap();
        bytes.live = bytes
            .live
            .checked_add(size)
            .filter(|n| *n <= bytes.limit)
            .ok_or(WebGlError::OutOfMemory)?;
    }
    Ok(Lease { budget, size })
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.budget.0.bytes.lock().unwrap().live -= self.size;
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

impl Texture {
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
