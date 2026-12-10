/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::sync::mpsc;

use super::*;
use webgl_api::Reply;

impl WebGlContext {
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

fn read_texture_rgba8(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> Option<Vec<u8>> {
    use wgpu::TextureFormat::*;
    let bytes_per_pixel = match texture.format() {
        R8Unorm => 1,
        Rg8Unorm => 2,
        Rgba8Unorm | Rgba8UnormSrgb | Bgra8Unorm | Bgra8UnormSrgb => 4,
        _ => return None,
    };
    let row_bytes = width * bytes_per_pixel;
    let padded_row_bytes =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer_size = padded_row_bytes as u64 * height as u64;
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
            mip_level: 0,
            origin: wgpu::Origin3d { x, y, z: 0 },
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
        sender.send(result).expect("send map result")
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("device poll");
    receiver.recv().expect("map result").expect("map buffer");

    let mapped = slice.get_mapped_range().expect("map range");
    let mut pixels = vec![0; (row_bytes * height) as usize];
    for row in 0..height as usize {
        let src = row * padded_row_bytes as usize;
        let dst = row * row_bytes as usize;
        pixels[dst..dst + row_bytes as usize]
            .copy_from_slice(&mapped[src..src + row_bytes as usize]);
    }
    drop(mapped);
    buffer.unmap();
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
        _ => pixels,
    })
}
