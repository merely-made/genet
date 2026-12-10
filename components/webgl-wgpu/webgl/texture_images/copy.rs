// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::super::readback::{read_texture_bytes, read_texture_rgba8};
use super::*;

impl WebGlContext {
    pub(super) fn copy_tex_image_2d(
        &mut self,
        target: u32,
        level: i32,
        internal: u32,
        source: [i32; 2],
        size: [i32; 2],
        border: i32,
    ) -> Result<(), WebGlError> {
        let (kind, layer) = image_target(target)?;
        let id = self.bound_image_texture(kind)?;
        self.require_mutable_texture(id)?;
        if border != 0 {
            return Err(WebGlError::InvalidValue);
        }
        let size = self.image_size(level, size)?;
        if kind == TextureKind::TextureCube && size[0] != size[1] {
            return Err(WebGlError::InvalidValue);
        }
        let row = formats::copy_format(self.profile, internal).ok_or(WebGlError::InvalidEnum)?;
        let clipped = self.copy_framebuffer_pixels(id, level, source, size, row)?;
        let address = ImageAddress {
            level: level as u32,
            face: (kind == TextureKind::TextureCube).then_some(layer),
        };
        self.define_mutable_image(id, address, row, size, None)?;
        if let Some((region, bytes)) = clipped {
            let image = self.image_at_level(id, kind, level, layer)?;
            let gpu = image
                .object
                .gpu
                .as_ref()
                .ok_or(WebGlError::InvalidOperation)?;
            write_region(
                &self.canvas.queue,
                &gpu.texture,
                image.gpu_level,
                image.gpu_layer,
                region,
                &bytes,
            );
            self.refresh_mutable_cube_base(id, address.level, address.face)?;
        }
        Ok(())
    }

    pub(super) fn copy_tex_sub_image_2d(
        &mut self,
        target: u32,
        level: i32,
        source: [i32; 2],
        region: Region,
    ) -> Result<(), WebGlError> {
        let (kind, layer) = image_target(target)?;
        let id = self.bound_image_texture(kind)?;
        let image = self.image_at_level(id, kind, level, layer)?;
        if !region.fits(image.size) {
            return Err(WebGlError::InvalidValue);
        }
        let clipped =
            self.copy_framebuffer_pixels(id, level, source, region.size, image.object.row)?;
        if let Some((mut clipped, bytes)) = clipped {
            let gpu = image
                .object
                .gpu
                .as_ref()
                .ok_or(WebGlError::InvalidOperation)?;
            clipped.offset[0] += region.offset[0];
            clipped.offset[1] += region.offset[1];
            write_region(
                &self.canvas.queue,
                &gpu.texture,
                image.gpu_level,
                image.gpu_layer,
                clipped,
                &bytes,
            );
            self.refresh_mutable_cube_base(
                id,
                level as u32,
                (kind == TextureKind::TextureCube).then_some(layer),
            )?;
        }
        Ok(())
    }

    pub(super) fn copy_framebuffer_pixels(
        &self,
        destination: WebGlTextureId,
        level: i32,
        [x, y]: [i32; 2],
        [width, height]: [u32; 2],
        row: FormatRow,
    ) -> Result<Option<(Region, Vec<u8>)>, WebGlError> {
        if self.current_framebuffer_status() != WebGlFramebufferStatus::Complete {
            return Err(WebGlError::InvalidFramebufferOperation);
        }
        let attached = self
            .bound_framebuffer
            .and_then(|id| self.framebuffers.get(&id))
            .and_then(|framebuffer| framebuffer.color_texture);
        if attached == Some(destination) && level == 0 {
            return Err(WebGlError::InvalidOperation);
        }
        let source_row = attached
            .and_then(|id| self.textures.get(&id))
            .map_or_else(formats::rgba8_format, |image| image.row);
        let (texture, (frame_width, frame_height)) = self
            .current_readback_texture()
            .ok_or(WebGlError::InvalidFramebufferOperation)?;
        let native_copy = row.native_copy(source_row) && texture.format() == row.storage;
        if !native_copy && !row.accepts_normalized_copy(source_row, self.profile) {
            return Err(WebGlError::InvalidOperation);
        }
        let (x, y) = (i64::from(x), i64::from(y));
        let (frame_width, frame_height) = (i64::from(frame_width), i64::from(frame_height));
        let left = x.clamp(0, frame_width);
        let right = (x + i64::from(width)).clamp(0, frame_width);
        let bottom = y.clamp(0, frame_height);
        let top = (y + i64::from(height)).clamp(0, frame_height);
        if left == right || bottom == top {
            return Ok(None);
        }
        let (width, height) = ((right - left) as u32, (top - bottom) as u32);
        let (source_x, source_y) = (left as u32, (frame_height - top) as u32);
        let device = &self.canvas.device;
        let queue = &self.canvas.queue;
        let bytes = if native_copy {
            let mut pixels = read_texture_bytes(
                device,
                queue,
                texture,
                0,
                0,
                [source_x, source_y],
                [width, height],
            )
            .ok_or(WebGlError::InvalidOperation)?;
            flip_rows(
                &mut pixels,
                width as usize * row.storage.block_copy_size(None).unwrap() as usize,
            );
            pixels
        } else {
            let pixels =
                read_texture_rgba8(device, queue, texture, source_x, source_y, width, height)
                    .ok_or(WebGlError::InvalidOperation)?;
            let mut bytes = Vec::new();
            let size = width as usize
                * height as usize
                * row.storage.block_copy_size(None).unwrap() as usize;
            bytes
                .try_reserve_exact(size)
                .map_err(|_| WebGlError::OutOfMemory)?;
            for y in pixels.rchunks_exact(width as usize * 4) {
                for pixel in y.chunks_exact(4) {
                    row.pack_dom_pixel(
                        pixel.try_into().expect("RGBA framebuffer pixel"),
                        &mut bytes,
                    )?;
                }
            }
            bytes
        };
        debug_assert!(!bytes.is_empty());
        let region = Region {
            offset: [(left - x) as u32, (bottom - y) as u32],
            size: [width, height],
        };
        Ok(Some((region, bytes)))
    }
}

fn flip_rows(bytes: &mut [u8], stride: usize) {
    let rows = bytes.len() / stride;
    for row in 0..rows / 2 {
        let high = (rows - 1 - row) * stride;
        let (low, high) = bytes.split_at_mut(high);
        low[row * stride..(row + 1) * stride].swap_with_slice(&mut high[..stride]);
    }
}
