// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::WebGlError;

mod budget;
pub use budget::{StagedCanvasView, WebGlDevice};
pub(crate) use budget::{Buffer, Texture, View};

// wgpu's default uncaptured OOM handler panics. Check allocations before
// mapping, binding or publishing the returned (possibly invalid) handle.
// Native error scopes resolve immediately; this never waits for GPU work.
pub(crate) fn checked<T>(
    device: &wgpu::Device,
    allocate: impl FnOnce() -> T,
) -> Result<T, WebGlError> {
    let scope = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let result = allocate();
    let invalid = pollster::block_on(validation.pop());
    match pollster::block_on(scope.pop()) {
        Some(_) => Err(WebGlError::OutOfMemory),
        None if invalid.is_some() => Err(WebGlError::InvalidOperation),
        None => Ok(result),
    }
}

pub(super) fn buffer(
    device: &WebGlDevice,
    label: &'static str,
    size: u64,
    usage: wgpu::BufferUsages,
) -> Result<Buffer, WebGlError> {
    if size > device.limits().max_buffer_size {
        return Err(WebGlError::OutOfMemory);
    }
    let lease = budget::reserve(device, size)?;
    checked(device, || {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage,
            mapped_at_creation: false,
        })
    })
    .map(|buffer| lease.track(buffer))
}

// DeviceExt::create_buffer_init maps immediately, before the OOM scope
// can reject an invalid allocation. Check the handle first instead.
pub(super) fn initialized(
    device: &WebGlDevice,
    label: &'static str,
    bytes: &[u8],
    usage: wgpu::BufferUsages,
) -> Result<Buffer, WebGlError> {
    let size = (bytes.len() as u64).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
    if size > device.limits().max_buffer_size {
        return Err(WebGlError::OutOfMemory);
    }
    let lease = budget::reserve(device, size)?;
    let buffer = checked(device, || {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage,
            mapped_at_creation: true,
        })
    })?;
    {
        let mut mapped = buffer
            .slice(..)
            .get_mapped_range_mut()
            .map_err(|_| WebGlError::OutOfMemory)?;
        mapped.slice(..bytes.len()).copy_from_slice(bytes);
    }
    buffer.unmap();
    Ok(lease.track(buffer))
}

pub(crate) fn texture(
    device: &WebGlDevice,
    desc: &wgpu::TextureDescriptor<'_>,
) -> Result<Texture, WebGlError> {
    let lease = budget::reserve(device, budget::texture_bytes(desc)?)?;
    checked(device, || device.create_texture(desc)).map(|texture| lease.track(texture))
}
