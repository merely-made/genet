// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::super::framebuffers::{FramebufferAttachment, physical_y};
use super::super::readback::{flip_rows, read_texture_bytes, read_texture_rgba8};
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
        let id = self.texture_for_write(kind)?;
        self.require_mutable_texture(id)?;
        if border != 0 {
            return Err(WebGlError::InvalidValue);
        }
        if self.has_legacy_depth_textures() && formats::is_legacy_depth_format(internal) {
            return Err(WebGlError::InvalidOperation);
        }
        let size = self.image_size(level, size)?;
        self.validate_image_definition(kind, level as u32, size)?;
        let row = self.copy_destination(internal)?;
        let destination = TextureAttachment {
            id,
            kind,
            level,
            layer,
        };
        let clipped = self.copy_framebuffer_pixels(destination, source, size, row)?;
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
        let id = self.texture_for_write(kind)?;
        let image = self.image_at_level(id, kind, level, layer)?;
        if self.profile == Profile::WebGl1 && image.object.row.is_depth() {
            return Err(WebGlError::InvalidOperation);
        }
        if !region.fits(image.size) {
            return Err(WebGlError::InvalidValue);
        }
        let destination = TextureAttachment {
            id,
            kind,
            level,
            layer,
        };
        let clipped =
            self.copy_framebuffer_pixels(destination, source, region.size, image.object.row)?;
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
        destination: TextureAttachment,
        [x, y]: [i32; 2],
        [width, height]: [u32; 2],
        row: FormatRow,
    ) -> Result<Option<(Region, Vec<u8>)>, WebGlError> {
        if self.read_framebuffer_status() != WebGlFramebufferStatus::Complete {
            return Err(WebGlError::InvalidFramebufferOperation);
        }
        let attached = self.read_attachment_object();
        if matches!(attached, Some(FramebufferAttachment::Texture(image)) if image == destination) {
            return Err(WebGlError::InvalidOperation);
        }
        let color = self
            .read_single_sample_color_attachment()
            .ok_or(WebGlError::InvalidOperation)?;
        let source_row = color.row.unwrap_or_else(formats::rgba8_format);
        let texture = color.texture;
        let native_copy = row.native_copy(source_row) && texture.format() == row.storage;
        let float_copy = super::super::readback::is_float_color(texture.format());
        let compatible = if float_copy {
            row.accepts_float_copy(texture.format())
        } else {
            native_copy || row.accepts_normalized_copy(source_row, self.profile)
        };
        if !compatible {
            return Err(WebGlError::InvalidOperation);
        }
        let (x, y) = (i64::from(x), i64::from(y));
        let (frame_width, frame_height) = (i64::from(color.size.0), i64::from(color.size.1));
        let left = x.clamp(0, frame_width);
        let right = (x + i64::from(width)).clamp(0, frame_width);
        let bottom = y.clamp(0, frame_height);
        let top = (y + i64::from(height)).clamp(0, frame_height);
        if left == right || bottom == top {
            return Ok(None);
        }
        let (width, height) = ((right - left) as u32, (top - bottom) as u32);
        let image_rows = self.read_framebuffer.is_some();
        let source_y = physical_y(image_rows, frame_height, bottom, top) as u32;
        let origin = [left as u32, source_y];
        let device = &self.canvas.device;
        let queue = &self.canvas.queue;
        let bytes = if native_copy || float_copy {
            let mut pixels = read_texture_bytes(
                device,
                queue,
                texture,
                color.level,
                color.layer,
                origin,
                [width, height],
            )?;
            if float_copy {
                row.project_float_copy(texture.format(), &mut pixels);
            }
            if !image_rows {
                flip_rows(
                    &mut pixels,
                    width as usize * row.storage.block_copy_size(None).unwrap() as usize,
                );
            }
            pixels
        } else {
            let mut pixels = read_texture_rgba8(
                device,
                queue,
                texture,
                [color.level, color.layer],
                origin,
                [width, height],
            )?;
            if !image_rows {
                flip_rows(&mut pixels, width as usize * 4);
            }
            let mut bytes = Vec::new();
            let size = width as usize
                * height as usize
                * row.storage.block_copy_size(None).unwrap() as usize;
            bytes
                .try_reserve_exact(size)
                .map_err(|_| WebGlError::OutOfMemory)?;
            for pixel in pixels.chunks_exact(4) {
                row.pack_dom_pixel(
                    pixel.try_into().expect("RGBA framebuffer pixel"),
                    &mut bytes,
                )?;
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
