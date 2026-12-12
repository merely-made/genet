// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
struct Box3d {
    offset: [u32; 3],
    size: [u32; 3],
}

impl Box3d {
    fn at(offset: [i32; 3], size: [i32; 3]) -> Result<Self, WebGlError> {
        if offset.into_iter().chain(size).any(|value| value < 0) {
            return Err(WebGlError::InvalidValue);
        }
        Ok(Self {
            offset: offset.map(|value| value as u32),
            size: size.map(|value| value as u32),
        })
    }

    fn fits(self, extent: [u32; 3]) -> bool {
        self.offset
            .into_iter()
            .zip(self.size)
            .zip(extent)
            .all(|((offset, count), limit)| {
                u64::from(offset) + u64::from(count) <= u64::from(limit)
            })
    }
}

pub(super) struct VolumeImage<'a> {
    pub(super) object: &'a TextureObject,
    pub(super) gpu_level: u32,
    pub(super) size: [u32; 3],
}

impl WebGlContext {
    pub(in crate::webgl) fn volume_texture_command(
        &mut self,
        command: Command,
    ) -> Result<Reply, WebGlError> {
        if self.profile != Profile::WebGl2 {
            return Err(WebGlError::InvalidOperation);
        }
        match command {
            Command::TexImage3D {
                target,
                level,
                internal_format,
                width,
                height,
                depth,
                border,
                format,
                ty,
                pixels,
            } => self.tex_image_3d(
                target,
                level,
                [width, height, depth],
                border,
                [internal_format, format, ty],
                pixels.as_ref(),
            )?,
            Command::TexSubImage3D {
                target,
                level,
                x_offset,
                y_offset,
                z_offset,
                width,
                height,
                depth,
                format,
                ty,
                pixels,
            } => {
                let region = Box3d::at([x_offset, y_offset, z_offset], [width, height, depth])?;
                self.tex_sub_image_3d(target, level, region, [format, ty], pixels.as_ref())?;
            },
            Command::TexStorage3D {
                target,
                levels,
                internal_format,
                width,
                height,
                depth,
            } => {
                self.tex_storage_3d(target, levels, internal_format, [width, height, depth])?;
            },
            Command::CopyTexSubImage3D {
                target,
                level,
                x_offset,
                y_offset,
                z_offset,
                x,
                y,
                width,
                height,
            } => {
                let region = Box3d::at([x_offset, y_offset, z_offset], [width, height, 1])?;
                self.copy_tex_sub_image_3d(target, level, [x, y], region)?;
            },
            _ => unreachable!("only volume texture commands reach this dispatcher"),
        }
        Ok(Reply::None)
    }

    fn volume_kind(&self, target: u32) -> Result<TextureKind, WebGlError> {
        match self.texture_binding_kind(target)? {
            kind @ (TextureKind::Texture3D | TextureKind::Texture2DArray) => Ok(kind),
            _ => Err(WebGlError::InvalidEnum),
        }
    }

    fn volume_image_size(
        &self,
        kind: TextureKind,
        level: i32,
        size: [i32; 3],
    ) -> Result<[u32; 3], WebGlError> {
        let limits = self.canvas.device.limits();
        let side_limit = if kind == TextureKind::Texture3D {
            limits.max_texture_dimension_3d
        } else {
            limits.max_texture_dimension_2d
        };
        if level < 0 || level as u32 > side_limit.ilog2() {
            return Err(WebGlError::InvalidValue);
        }
        let side = side_limit >> level;
        let depth = if kind == TextureKind::Texture3D {
            side
        } else {
            limits.max_texture_array_layers
        };
        if size
            .into_iter()
            .zip([side, side, depth])
            .any(|(value, limit)| value < 0 || value as u32 > limit)
        {
            return Err(WebGlError::InvalidValue);
        }
        Ok(size.map(|value| value as u32))
    }

    fn tex_image_3d(
        &mut self,
        target: u32,
        level: i32,
        size: [i32; 3],
        border: i32,
        tuple: [u32; 3],
        pixels: Option<&PixelSource>,
    ) -> Result<(), WebGlError> {
        let kind = self.volume_kind(target)?;
        let id = self.texture_for_write(kind)?;
        self.require_mutable_texture(id)?;
        if border != 0 {
            return Err(WebGlError::InvalidValue);
        }
        let size = self.volume_image_size(kind, level, size)?;
        let [internal, format, ty] = tuple;
        let row = formats::upload_format(self.profile, internal, format, ty)
            .ok_or_else(|| formats::upload_format_error(self.profile, internal, format, ty))?;
        self.validate_unpacked_null(pixels)?;
        let pixels = pixels
            .map(|source| self.unpack_volume_texture(row, size, source))
            .transpose()?;
        let image = self.allocate_volume(row, kind, size, 0, pixels.is_none())?;
        if let (Some(bytes), Some(gpu)) = (pixels.as_deref(), &image.gpu) {
            self.write_layered_pixels(
                row,
                &gpu.texture,
                0,
                Box3d { offset: [0; 3], size },
                bytes,
            )?;
        }
        if level == 0 {
            self.textures.insert(id, image);
        } else {
            self.texture_levels.entry(id).or_default().insert(
                ImageAddress {
                    level: level as u32,
                    face: None,
                },
                image,
            );
        }
        Ok(())
    }

    fn tex_storage_3d(
        &mut self,
        target: u32,
        levels: i32,
        internal: u32,
        size: [i32; 3],
    ) -> Result<(), WebGlError> {
        let kind = self.volume_kind(target)?;
        let id = self.texture_for_write(kind)?;
        self.require_mutable_texture(id)?;
        if let Some(format) = self.extensions.block_format(internal) {
            return self.store_compressed(id, kind, levels, format, size);
        }
        let row = formats::sized_format(internal).ok_or(WebGlError::InvalidEnum)?;
        let size = self.volume_image_size(kind, 0, size)?;
        if levels <= 0 || size.contains(&0) {
            return Err(WebGlError::InvalidValue);
        }
        let max_side = if kind == TextureKind::Texture3D {
            size[0].max(size[1]).max(size[2])
        } else {
            size[0].max(size[1])
        };
        if levels as u32 > max_side.ilog2() + 1 {
            return Err(WebGlError::InvalidOperation);
        }
        let image = self.allocate_volume(row, kind, size, levels as u32, true)?;
        self.textures.insert(id, image);
        self.texture_levels.remove(&id);
        Ok(())
    }

    pub(super) fn volume_at_level(
        &self,
        id: WebGlTextureId,
        kind: TextureKind,
        level: i32,
    ) -> Result<VolumeImage<'_>, WebGlError> {
        if level < 0 {
            return Err(WebGlError::InvalidValue);
        }
        let level = level as u32;
        let base = self.textures.get(&id);
        if let Some(object) = base.filter(|image| image.immutable_levels != 0) {
            if level >= object.immutable_levels || kind != object.kind {
                return Err(WebGlError::InvalidOperation);
            }
            let size = volume_mip_size(
                kind,
                [object.size.0, object.size.1, object.depth_or_layers],
                level,
            );
            return Ok(VolumeImage {
                object,
                size,
                gpu_level: level,
            });
        }
        let object = if level == 0 {
            base
        } else {
            self.texture_levels
                .get(&id)
                .and_then(|levels| levels.get(&ImageAddress { level, face: None }))
        }
        .filter(|object| object.kind == kind)
        .ok_or(WebGlError::InvalidOperation)?;
        let size = [object.size.0, object.size.1, object.depth_or_layers];
        Ok(VolumeImage {
            object,
            size,
            gpu_level: 0,
        })
    }

    fn tex_sub_image_3d(
        &mut self,
        target: u32,
        level: i32,
        region: Box3d,
        format_type: [u32; 2],
        pixels: Option<&PixelSource>,
    ) -> Result<(), WebGlError> {
        let kind = self.volume_kind(target)?;
        let id = self.texture_for_write(kind)?;
        let image = self.volume_at_level(id, kind, level)?;
        if !region.fits(image.size) {
            return Err(WebGlError::InvalidValue);
        }
        let internal = image.object.row.internal_format();
        let [format, ty] = format_type;
        let row = formats::upload_format(self.profile, internal, format, ty)
            .filter(|row| row.storage == image.object.row.storage)
            .ok_or_else(|| formats::upload_format_error(self.profile, internal, format, ty))?;
        self.validate_unpacked_null(pixels)?;
        let source = pixels.ok_or(WebGlError::InvalidValue)?;
        let bytes = self.unpack_volume_texture(row, region.size, source)?;
        if !region.size.contains(&0) {
            let gpu = image
                .object
                .gpu
                .as_ref()
                .ok_or(WebGlError::InvalidOperation)?;
            self.write_layered_pixels(row, &gpu.texture, image.gpu_level, region, &bytes)?;
        }
        Ok(())
    }

    fn copy_tex_sub_image_3d(
        &mut self,
        target: u32,
        level: i32,
        source: [i32; 2],
        region: Box3d,
    ) -> Result<(), WebGlError> {
        let kind = self.volume_kind(target)?;
        let id = self.texture_for_write(kind)?;
        let image = self.volume_at_level(id, kind, level)?;
        if !region.fits(image.size) {
            return Err(WebGlError::InvalidValue);
        }
        let Some((area, bytes)) = self.copy_framebuffer_pixels(
            TextureAttachment {
                id,
                kind,
                level,
                layer: region.offset[2],
            },
            source,
            [region.size[0], region.size[1]],
            image.object.row,
        )?
        else {
            return Ok(());
        };
        let gpu = image
            .object
            .gpu
            .as_ref()
            .ok_or(WebGlError::InvalidOperation)?;
        let area = Box3d {
            offset: [
                region.offset[0] + area.offset[0],
                region.offset[1] + area.offset[1],
                region.offset[2],
            ],
            size: [area.size[0], area.size[1], 1],
        };
        write_volume(
            &self.canvas.queue,
            &gpu.texture,
            image.gpu_level,
            area,
            &bytes,
        );
        Ok(())
    }

    pub(super) fn allocate_volume(
        &self,
        row: FormatRow,
        kind: TextureKind,
        size: [u32; 3],
        immutable_levels: u32,
        initialize: bool,
    ) -> Result<TextureObject, WebGlError> {
        if row.is_depth() && kind == TextureKind::Texture3D {
            return Err(WebGlError::InvalidOperation);
        }
        let [width, height, depth] = size;
        let usage = row.storage_usage(&self.canvas.device)?;
        let gpu = if size.contains(&0) {
            None
        } else {
            let (dimension, view_dimension) = if kind == TextureKind::Texture3D {
                (wgpu::TextureDimension::D3, wgpu::TextureViewDimension::D3)
            } else {
                (
                    wgpu::TextureDimension::D2,
                    wgpu::TextureViewDimension::D2Array,
                )
            };
            let texture = allocation::texture(
                &self.canvas.device,
                &wgpu::TextureDescriptor {
                    label: Some("WebGL layered texture image"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: depth,
                    },
                    mip_level_count: immutable_levels.max(1),
                    sample_count: 1,
                    dimension,
                    format: row.storage,
                    usage,
                    view_formats: &[],
                },
            )?;
            if initialize {
                // Native zero initialization suffices except where a GL RGB
                // format uses physical RGBA storage with opaque alpha.
                for level in 0..immutable_levels.max(1) {
                    let [w, h, layers] = volume_mip_size(kind, size, level);
                    if let Some(plane) = row.zero_pixels(w, h)? {
                        for layer in 0..layers {
                            write_volume(
                                &self.canvas.queue,
                                &texture,
                                level,
                                Box3d {
                                    offset: [0, 0, layer],
                                    size: [w, h, 1],
                                },
                                &plane,
                            );
                        }
                    }
                }
            }
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(view_dimension),
                ..Default::default()
            });
            Some(TextureGpu { texture, view })
        };
        Ok(TextureObject {
            gpu,
            row,
            kind,
            size: (width, height),
            depth_or_layers: depth,
            renderable: usage.contains(wgpu::TextureUsages::RENDER_ATTACHMENT),
            immutable_levels,
        })
    }

    fn write_layered_pixels(
        &self,
        row: FormatRow,
        texture: &wgpu::Texture,
        level: u32,
        region: Box3d,
        bytes: &[u8],
    ) -> Result<(), WebGlError> {
        if !row.is_depth() {
            write_volume(&self.canvas.queue, texture, level, region, bytes);
            return Ok(());
        }
        let [x, y, z] = region.offset;
        let [width, height, layers] = region.size;
        let plane = bytes.len() / layers as usize;
        for (layer, pixels) in bytes.chunks_exact(plane).enumerate() {
            self.write_image_pixels(
                row,
                texture,
                [level, z + layer as u32],
                Region { offset: [x, y], size: [width, height] },
                pixels,
            )?;
        }
        Ok(())
    }
}

pub(super) fn volume_mip_size(
    kind: TextureKind,
    [width, height, depth]: [u32; 3],
    level: u32,
) -> [u32; 3] {
    let layers = if kind == TextureKind::Texture3D {
        (depth >> level).max(1)
    } else {
        depth
    };
    [(width >> level).max(1), (height >> level).max(1), layers]
}

fn write_volume(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    level: u32,
    region: Box3d,
    bytes: &[u8],
) {
    let [width, height, depth] = region.size;
    let [x, y, z] = region.offset;
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: level,
            origin: wgpu::Origin3d { x, y, z },
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(
                width
                    * texture
                        .format()
                        .block_copy_size(None)
                        .expect("uncompressed color texture"),
            ),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: depth,
        },
    );
}
