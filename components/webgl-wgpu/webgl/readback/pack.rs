// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::webgl::framebuffers::{ColorAttachment, physical_y};
use std::borrow::Cow;
use webgl_api::{PixelArrayKind, ReadDestination};

#[derive(Clone, Copy)]
enum ReadKind {
    Rgba8,
    RgbaFloat,
    RgbaSigned,
    RgbaUnsigned,
}

impl ReadKind {
    fn bytes(self) -> u32 {
        match self {
            Self::Rgba8 => 4,
            Self::RgbaFloat | Self::RgbaSigned | Self::RgbaUnsigned => 16,
        }
    }

    fn valid_format(self, format: wgpu::TextureFormat) -> bool {
        if is_float_color(format) {
            return matches!(self, Self::RgbaFloat);
        }
        use wgpu::TextureSampleType as S;
        matches!((self, format.sample_type(None, None)),
            (Self::Rgba8, Some(S::Float { .. }))
            | (Self::RgbaSigned, Some(S::Sint))
            | (Self::RgbaUnsigned, Some(S::Uint)))
    }

    fn native_copy(self, format: wgpu::TextureFormat) -> bool {
        use wgpu::TextureFormat as F;
        matches!((self, format),
            (Self::Rgba8, F::Rgba8Unorm | F::Rgba8UnormSrgb)
                | (Self::RgbaFloat, F::Rgba32Float)
                | (Self::RgbaSigned, F::Rgba32Sint)
                | (Self::RgbaUnsigned, F::Rgba32Uint)
        )
    }

    fn valid_array(self, destination: &ReadDestination) -> bool {
        match (self, destination) {
            (Self::Rgba8, ReadDestination::Bytes(_)) => true,
            (
                Self::RgbaFloat,
                ReadDestination::TypedArray {
                    kind: PixelArrayKind::Float32,
                    ..
                },
            )
            | (
                Self::RgbaSigned,
                ReadDestination::TypedArray {
                    kind: PixelArrayKind::SignedInt,
                    ..
                },
            )
            | (
                Self::RgbaUnsigned,
                ReadDestination::TypedArray {
                    kind: PixelArrayKind::UnsignedInt,
                    ..
                },
            ) => true,
            (_, ReadDestination::Null | ReadDestination::PackBuffer(_)) => true,
            _ => false,
        }
    }
}

#[derive(Default)]
pub(in crate::webgl) struct PackLayout {
    row_length: u32,
    skip_rows: u32,
    skip_pixels: u32,
}

impl PackLayout {
    pub(in crate::webgl) fn parameter(&self, pname: u32) -> Reply {
        Reply::Int(i64::from(match pname {
            0x0d02 => self.row_length,
            0x0d03 => self.skip_rows,
            _ => self.skip_pixels,
        }))
    }

    pub(in crate::webgl) fn set(&mut self, pname: u32, value: i32) -> Result<(), WebGlError> {
        let slot = match pname {
            0x0d02 => &mut self.row_length,
            0x0d03 => &mut self.skip_rows,
            _ => &mut self.skip_pixels,
        };
        *slot = u32::try_from(value).map_err(|_| WebGlError::InvalidValue)?;
        Ok(())
    }

    fn storage(&self, [width, height]: [u32; 2], alignment: u32, pixel_bytes: u32) -> Result<(u64, u64), WebGlError> {
        let store_width = if self.row_length == 0 {
            width
        } else {
            self.row_length
        };
        let columns = u64::from(self.skip_pixels) + u64::from(width);
        if columns > u64::from(store_width) {
            return Err(WebGlError::InvalidOperation);
        }
        let pixel_bytes = u64::from(pixel_bytes);
        let stride = (u64::from(store_width) * pixel_bytes).next_multiple_of(u64::from(alignment));
        if width == 0 || height == 0 {
            return Ok((stride, 0));
        }
        let required = (u64::from(height) + u64::from(self.skip_rows) - 1)
            .checked_mul(stride)
            .and_then(|n| n.checked_add(columns * pixel_bytes))
            .ok_or(WebGlError::InvalidOperation)?;
        Ok((stride, required))
    }
}

struct ReadRegion {
    origin: [u32; 2],
    size: [u32; 2],
    destination: [u32; 2],
}

impl ReadRegion {
    fn clipped(
        [x, y]: [i32; 2],
        [width, height]: [u32; 2],
        (target_width, target_height): (u32, u32),
        image_rows: bool,
    ) -> Option<Self> {
        let (x, y) = (i64::from(x), i64::from(y));
        let (target_width, target_height) = (i64::from(target_width), i64::from(target_height));
        let left = x.clamp(0, target_width);
        let right = (x + i64::from(width)).clamp(0, target_width);
        let bottom = y.clamp(0, target_height);
        let top = (y + i64::from(height)).clamp(0, target_height);
        if left == right || bottom == top {
            return None;
        }
        Some(Self {
            origin: [
                left as u32,
                physical_y(image_rows, target_height, bottom, top) as u32,
            ],
            size: [(right - left) as u32, (top - bottom) as u32],
            destination: [(left - x) as u32, (bottom - y) as u32],
        })
    }
}

impl WebGlContext {
    pub(in crate::webgl) fn read_pixels_command(
        &mut self,
        origin: [i32; 2],
        [width, height]: [i32; 2],
        format: u32,
        ty: u32,
        destination: ReadDestination,
    ) -> Result<Reply, WebGlError> {
        let kind = self.read_kind(format, ty)?;
        if !kind.valid_array(&destination) {
            return Err(WebGlError::InvalidOperation);
        }
        let pixel_bytes = kind.bytes();
        let width = u32::try_from(width).map_err(|_| WebGlError::InvalidValue)?;
        let height = u32::try_from(height).map_err(|_| WebGlError::InvalidValue)?;
        let (buffer_offset, capacity) = self.pack_destination(destination)?;
        let size = [width, height];
        let (stride, required) = self.pack_layout.storage(size, self.pack_alignment, pixel_bytes)?;
        if required > capacity {
            return Err(WebGlError::InvalidOperation);
        }
        if self.read_framebuffer_status() != WebGlFramebufferStatus::Complete {
            return Err(WebGlError::InvalidFramebufferOperation);
        }
        let color = self
            .read_single_sample_color_attachment()
            .ok_or(WebGlError::InvalidOperation)?;
        if !kind.valid_format(color.texture.format()) {
            return Err(WebGlError::InvalidOperation);
        }
        let image_rows = self.read_framebuffer.is_some();
        let Some(region) = ReadRegion::clipped(origin, size, color.size, image_rows) else {
            return Ok(Reply::None);
        };
        let x = region.destination[0] + self.pack_layout.skip_pixels;
        let y = region.destination[1] + self.pack_layout.skip_rows;
        let row_bytes = region.size[0] * pixel_bytes;
        if let Some((id, offset)) = buffer_offset {
            if pixel_bytes == 16 && !offset.is_multiple_of(4) {
                return Err(WebGlError::InvalidOperation);
            }
            let start = offset + u64::from(x) * u64::from(pixel_bytes) + u64::from(y) * stride;
            // GL aligns the destination offset to a component; the native
            // copy also needs a whole texel's alignment. Use staging when
            // an integer read is GL-aligned but not native-copy-aligned.
            let copy_alignment = u64::from(pixel_bytes).max(wgpu::COPY_BUFFER_ALIGNMENT);
            if !color.implicit_alpha
                && color.texture.usage().contains(wgpu::TextureUsages::COPY_SRC)
                && kind.native_copy(color.texture.format())
                && stride.is_multiple_of(copy_alignment)
                && start.is_multiple_of(copy_alignment)
            {
                copy_color_rows(
                    &self.canvas,
                    &color,
                    &region,
                    image_rows,
                    &self.buffers[&id].buffer,
                    start,
                    stride,
                );
                self.buffers.get_mut(&id).unwrap().mark_gpu_modified();
            } else {
                let bytes = self.read_region(kind, &region)?;
                self.buffers.get_mut(&id).unwrap().write_pixel_rows(
                    &self.canvas,
                    start,
                    stride,
                    row_bytes,
                    &bytes,
                )?;
            }
            self.finished = false;
            return Ok(Reply::None);
        }
        Ok(Reply::PixelRows {
            x,
            y,
            row_bytes,
            destination_stride: stride,
            bytes: self.read_region(kind, &region)?,
        })
    }

    fn read_region(&mut self, kind: ReadKind, region: &ReadRegion) -> Result<Vec<u8>, WebGlError> {
        match kind {
            ReadKind::Rgba8 => self.read_webgl_rgba8(region.origin, region.size),
            ReadKind::RgbaFloat => float::read_rgba_float(
                &self.canvas,
                &self
                    .read_color_attachment()
                    .ok_or(WebGlError::InvalidOperation)?,
                region.origin,
                region.size,
            ),
            ReadKind::RgbaSigned | ReadKind::RgbaUnsigned => integer::read_rgba_integer(
                &self.canvas,
                &self.read_color_attachment().ok_or(WebGlError::InvalidOperation)?,
                region.origin,
                region.size,
                matches!(kind, ReadKind::RgbaSigned),
            ),
        }
    }

    fn read_kind(&self, format: u32, ty: u32) -> Result<ReadKind, WebGlError> {
        if format == 0x1908 && ty == 0x1406 && self.has_float_color() {
            return Ok(ReadKind::RgbaFloat);
        }
        if format == 0x1908 && ty == 0x1401 {
            return Ok(ReadKind::Rgba8);
        }
        if self.profile == Profile::WebGl2 && format == 0x8d99 {
            match ty {
                0x1404 => return Ok(ReadKind::RgbaSigned),
                0x1405 => return Ok(ReadKind::RgbaUnsigned),
                _ => (),
            }
        }
        if self.profile == Profile::WebGl2
            && matches!(
                format,
                0x1903 | 0x1906..=0x1908 | 0x8227 | 0x8d94 | 0x8d98 | 0x8d99 | 0x8228
            )
            && matches!(
                ty,
                0x1400..=0x1406 | 0x140b | 0x8033 | 0x8034 | 0x8363 | 0x8368
            )
        {
            return Err(WebGlError::InvalidOperation);
        }
        Err(WebGlError::InvalidEnum)
    }

    fn pack_destination(
        &self,
        destination: ReadDestination,
    ) -> Result<(Option<(WebGlBufferId, u64)>, u64), WebGlError> {
        match destination {
            ReadDestination::PackBuffer(offset) => {
                if self.profile != Profile::WebGl2 {
                    return Err(WebGlError::InvalidOperation);
                }
                let offset = u64::try_from(offset).map_err(|_| WebGlError::InvalidValue)?;
                let id = self
                    .bound_pixel_pack_buffer
                    .ok_or(WebGlError::InvalidOperation)?;
                if self.feedback.bound_output(id) {
                    return Err(WebGlError::InvalidOperation);
                }
                let size = self.buffers.get(&id).map_or(0, |buffer| buffer.byte_len);
                let capacity = size
                    .checked_sub(offset)
                    .ok_or(WebGlError::InvalidOperation)?;
                Ok((Some((id, offset)), capacity))
            },
            _ if self.bound_pixel_pack_buffer.is_some() => Err(WebGlError::InvalidOperation),
            ReadDestination::Null => Err(WebGlError::InvalidValue),
            ReadDestination::OtherView => Err(WebGlError::InvalidOperation),
            ReadDestination::Bytes(size) | ReadDestination::TypedArray { size, .. } => Ok((None, size)),
        }
    }
}

fn copy_color_rows(
    canvas: &WebGlCanvas,
    color: &ColorAttachment<'_>,
    region: &ReadRegion,
    image_rows: bool,
    buffer: &wgpu::Buffer,
    start: u64,
    stride: u64,
) {
    let mut encoder = canvas
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("WebGL pixel pack"),
        });
    // Single-row copies allow GL's stride without wgpu's 256-byte pitch
    // restriction, and reverse a top-first canvas without touching padding.
    for row in 0..region.size[1] {
        let physical_row = if image_rows {
            row
        } else {
            region.size[1] - 1 - row
        };
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: color.texture,
                mip_level: color.level,
                origin: wgpu::Origin3d {
                    x: region.origin[0],
                    y: region.origin[1] + physical_row,
                    z: color.layer,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: start + u64::from(row) * stride,
                    bytes_per_row: None,
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: region.size[0],
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    }
    canvas.queue.submit([encoder.finish()]);
}

impl BufferObject {
    fn write_pixel_rows(
        &mut self,
        canvas: &WebGlCanvas,
        start: u64,
        stride: u64,
        row_bytes: u32,
        bytes: &[u8],
    ) -> Result<(), WebGlError> {
        let row_bytes = row_bytes as usize;
        let rows = bytes.len() / row_bytes;
        if rows == 1 || stride == row_bytes as u64 {
            return self.write_bytes(canvas, start, bytes);
        }
        // Strided fallbacks preserve gaps and neighboring bytes even if the
        // buffer's latest contents were produced by a prior GPU operation.
        let span = stride * (rows as u64 - 1) + row_bytes as u64;
        let mut destination = self
            .cpu_bytes(canvas, start..start + span)?
            .map_or_else(|| vec![0; span as usize], Cow::into_owned);
        for (row, source) in bytes.chunks_exact(row_bytes).enumerate() {
            let offset = row * stride as usize;
            destination[offset..offset + row_bytes].copy_from_slice(source);
        }
        self.write_bytes(canvas, start, &destination)
    }
}
