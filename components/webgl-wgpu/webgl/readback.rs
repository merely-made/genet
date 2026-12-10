/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::sync::mpsc;

use super::*;
use webgl_api::Reply;

impl WebGlContext {
    pub(super) fn snapshot_canvas(&self) -> Reply {
        let (width, height) = self.canvas.output.size;
        let Some(mut pixels) = read_texture_rgba8(
            &self.canvas.device,
            &self.canvas.queue,
            &self.canvas.output.texture,
            0,
            0,
            width,
            height,
        ) else {
            return Reply::Null;
        };
        if !self.context_options.alpha {
            for pixel in pixels.chunks_exact_mut(4) {
                pixel[3] = 255;
            }
        }
        Reply::Bytes(pixels)
    }

    pub fn read_pixels(
        &mut self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, WebGlCanvasError> {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return Ok(Vec::new());
        }
        if self.current_framebuffer_status() != WebGlFramebufferStatus::Complete {
            self.record_error(WebGlError::InvalidFramebufferOperation);
            return Ok(Vec::new());
        }
        let Some((texture, (target_width, target_height))) = self.current_readback_texture() else {
            self.record_error(WebGlError::InvalidFramebufferOperation);
            return Ok(Vec::new());
        };
        if width == 0
            || height == 0
            || width > target_width.saturating_sub(x)
            || height > target_height.saturating_sub(y)
        {
            self.record_error(WebGlError::InvalidValue);
            return Ok(Vec::new());
        }
        let Some(pixels) = read_texture_rgba8(
            &self.canvas.device,
            &self.canvas.queue,
            texture,
            x,
            y,
            width,
            height,
        ) else {
            self.record_error(WebGlError::InvalidOperation);
            return Ok(Vec::new());
        };
        Ok(pixels)
    }

    pub(super) fn read_webgl_rgba8(
        &self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        destination_stride: u64,
    ) -> Result<Reply, WebGlError> {
        if width < 0 || height < 0 {
            return Err(WebGlError::InvalidValue);
        }
        if self.current_framebuffer_status() != WebGlFramebufferStatus::Complete {
            return Err(WebGlError::InvalidFramebufferOperation);
        }
        let (texture, (target_width, target_height)) = self
            .current_readback_texture()
            .ok_or(WebGlError::InvalidFramebufferOperation)?;
        let (x, y) = (i64::from(x), i64::from(y));
        let (target_width, target_height) = (i64::from(target_width), i64::from(target_height));
        let left = x.clamp(0, target_width);
        let right = (x + i64::from(width)).clamp(0, target_width);
        let bottom = y.clamp(0, target_height);
        let top = (y + i64::from(height)).clamp(0, target_height);
        if left == right || bottom == top {
            return Ok(Reply::None);
        }
        let width = (right - left) as u32;
        let rows = (top - bottom) as u32;
        let mut bytes = read_texture_rgba8(
            &self.canvas.device,
            &self.canvas.queue,
            texture,
            left as u32,
            (target_height - top) as u32,
            width,
            rows,
        )
        .ok_or(WebGlError::InvalidOperation)?;
        let row_bytes = width * 4;
        // Wgpu copies from the top edge; WebGL packs from the bottom edge.
        for row in 0..(rows / 2) as usize {
            let stride = row_bytes as usize;
            let other = (rows as usize - 1 - row) * stride;
            let (first, second) = bytes.split_at_mut(other);
            first[row * stride..(row + 1) * stride].swap_with_slice(&mut second[..stride]);
        }
        Ok(Reply::PixelRows {
            x: (left - x) as u32,
            y: (bottom - y) as u32,
            row_bytes,
            destination_stride,
            bytes,
        })
    }
}

pub(super) fn read_texture_rgba8(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> Option<Vec<u8>> {
    use wgpu::TextureFormat::*;
    if !matches!(
        texture.format(),
        R8Unorm
            | Rg8Unorm
            | Rgba8Unorm
            | Rgba8UnormSrgb
            | Bgra8Unorm
            | Bgra8UnormSrgb
            | Rgb10a2Unorm
    ) {
        return None;
    }
    let mut pixels = read_texture_bytes(device, queue, texture, 0, 0, [x, y], [width, height])?;
    Some(match texture.format() {
        R8Unorm => pixels.into_iter().flat_map(|r| [r, 0, 0, 255]).collect(),
        Rg8Unorm => pixels
            .chunks_exact(2)
            .flat_map(|rg| [rg[0], rg[1], 0, 255])
            .collect(),
        Bgra8Unorm | Bgra8UnormSrgb => {
            for bgra in pixels.chunks_exact_mut(4) {
                bgra.swap(0, 2);
            }
            pixels
        },
        Rgb10a2Unorm => {
            for pixel in pixels.chunks_exact_mut(4) {
                let word = u32::from_ne_bytes((&*pixel).try_into().expect("four-byte RGB10_A2"));
                for (index, channel) in pixel.iter_mut().enumerate() {
                    let max = if index == 3 { 3 } else { 1023 };
                    let value = (word >> (index * 10)) & max;
                    *channel = ((value * 255 + max / 2) / max) as u8;
                }
            }
            pixels
        },
        _ => pixels,
    })
}

/// Native packed bytes in WebGPU row order; callers choose GL conversion and orientation.
pub(super) fn read_texture_bytes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    level: u32,
    layer: u32,
    [x, y]: [u32; 2],
    [width, height]: [u32; 2],
) -> Option<Vec<u8>> {
    if texture.format().block_dimensions() != (1, 1) {
        return None;
    }
    let bytes_per_pixel = texture.format().block_copy_size(None)?;
    let row_bytes = width.checked_mul(bytes_per_pixel)?;
    let padded_row_bytes =
        row_bytes.checked_next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)?;
    let buffer_size = u64::from(padded_row_bytes).checked_mul(u64::from(height))?;
    if buffer_size > device.limits().max_buffer_size || buffer_size == 0 {
        return None;
    }
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("webgl-wgpu read pixels buffer"),
        size: buffer_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("webgl-wgpu read pixels encoder"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: level,
            origin: wgpu::Origin3d { x, y, z: layer },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_row_bytes),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    let (sender, receiver) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
    receiver.recv().ok()?.ok()?;
    let mapped = slice.get_mapped_range().ok()?;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(row_bytes as usize * height as usize)
        .ok()?;
    for row in mapped.chunks_exact(padded_row_bytes as usize) {
        pixels.extend_from_slice(&row[..row_bytes as usize]);
    }
    drop(mapped);
    buffer.unmap();
    Some(pixels)
}
