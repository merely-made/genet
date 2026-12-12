// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::WebGlError;

// wgpu's default uncaptured OOM handler panics. Check allocations before
// mapping, binding or publishing the returned (possibly invalid) handle.
// Native error scopes resolve immediately; this never waits for GPU work.
pub(crate) fn checked<T>(
    device: &wgpu::Device,
    allocate: impl FnOnce() -> T,
) -> Result<T, WebGlError> {
    let scope = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let result = allocate();
    match pollster::block_on(scope.pop()) {
        Some(_) => Err(WebGlError::OutOfMemory),
        None => Ok(result),
    }
}

pub(super) fn buffer(
    device: &wgpu::Device,
    label: &'static str,
    size: u64,
    usage: wgpu::BufferUsages,
) -> Result<wgpu::Buffer, WebGlError> {
    if size > device.limits().max_buffer_size {
        return Err(WebGlError::OutOfMemory);
    }
    checked(device, || {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage,
            mapped_at_creation: false,
        })
    })
}

// DeviceExt::create_buffer_init maps immediately, before the OOM scope
// can reject an invalid allocation. Check the handle first instead.
pub(super) fn initialized(
    device: &wgpu::Device,
    label: &'static str,
    bytes: &[u8],
    usage: wgpu::BufferUsages,
) -> Result<wgpu::Buffer, WebGlError> {
    let size = (bytes.len() as u64).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
    if size > device.limits().max_buffer_size {
        return Err(WebGlError::OutOfMemory);
    }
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
    Ok(buffer)
}

pub(super) fn texture(
    device: &wgpu::Device,
    desc: &wgpu::TextureDescriptor<'_>,
) -> Result<wgpu::Texture, WebGlError> {
    checked(device, || device.create_texture(desc))
}
