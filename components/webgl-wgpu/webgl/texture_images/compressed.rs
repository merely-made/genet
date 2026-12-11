// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::borrow::Cow;

use super::super::{buffer_read::client_byte_range, extensions::BlockFormat};
use super::*;
use webgl_api::{BlockSource, CompressedTextureCommand};

mod chain;
#[cfg(test)]
mod tests;

const BLOCK_SIDE: u32 = 4;

struct ImageSelection {
    id: WebGlTextureId,
    kind: TextureKind,
    address: ImageAddress,
    format: BlockFormat,
}

impl WebGlContext {
    pub(in crate::webgl) fn compressed_texture_command(
        &mut self,
        command: CompressedTextureCommand,
    ) -> Result<Reply, WebGlError> {
        match command {
            CompressedTextureCommand::Image {
                target,
                level,
                format,
                size,
                border,
                source,
                layered,
            } => {
                let (image, extent) =
                    self.compressed_image(target, level, format, size, layered)?;
                self.require_mutable_texture(image.id)?;
                if border != 0 || (image.kind == TextureKind::TextureCube && extent[0] != extent[1])
                {
                    return Err(WebGlError::InvalidValue);
                }
                validate_compressed_mip_size(extent, image.address.level)?;
                if self.profile == Profile::WebGl1
                    && image.address.level != 0
                    && extent[..2]
                        .iter()
                        .any(|side| *side != 0 && !side.is_power_of_two())
                {
                    return Err(WebGlError::InvalidValue);
                }
                let data = self.unpack_blocks(&source, image.format, extent)?;
                let face = image.address.face.is_some();
                let kind = if face {
                    TextureKind::Texture2D
                } else {
                    image.kind
                };
                let texture = self.allocate_compressed(image.format, kind, extent, 1, false)?;
                if let Some(gpu) = texture.gpu.as_ref() {
                    write_blocks(&self.canvas.queue, &gpu.texture, 0, [0; 3], extent, &data);
                }
                if image.address.level == 0 && !face {
                    self.textures.insert(image.id, texture);
                } else {
                    self.texture_levels
                        .entry(image.id)
                        .or_default()
                        .insert(image.address, texture);
                }
                self.refresh_compressed_chain(image.id, image.kind, image.address)?;
            },
            CompressedTextureCommand::SubImage {
                target,
                level,
                format,
                offset,
                size,
                source,
                layered,
            } => {
                let (image, extent) =
                    self.compressed_image(target, level, format, size, layered)?;
                self.compressed_subimage(image, extent, offset, &source)?;
            },
        }
        Ok(Reply::None)
    }

    fn compressed_image(
        &self,
        target: u32,
        level: i32,
        format: u32,
        [width, height, depth]: [i32; 3],
        layered: bool,
    ) -> Result<(ImageSelection, [u32; 3]), WebGlError> {
        let (kind, face) = if layered {
            if self.profile != Profile::WebGl2 {
                return Err(WebGlError::InvalidOperation);
            }
            match self.texture_binding_kind(target)? {
                TextureKind::Texture2DArray => (TextureKind::Texture2DArray, None),
                TextureKind::Texture3D => return Err(WebGlError::InvalidOperation),
                _ => return Err(WebGlError::InvalidEnum),
            }
        } else {
            let (kind, layer) = image_target(target)?;
            (kind, (kind == TextureKind::TextureCube).then_some(layer))
        };
        let format = self
            .extensions
            .block_format(format)
            .ok_or(WebGlError::InvalidEnum)?;
        let id = self.bound_image_texture(kind)?;
        let [width, height] = self.image_size(level, [width, height])?;
        if depth < 0
            || (layered && depth as u32 > self.canvas.device.limits().max_texture_array_layers)
            || (!layered && depth != 1)
        {
            return Err(WebGlError::InvalidValue);
        }
        Ok((
            ImageSelection {
                id,
                kind,
                address: ImageAddress {
                    level: level as u32,
                    face,
                },
                format,
            },
            [width, height, depth as u32],
        ))
    }

    fn compressed_subimage(
        &mut self,
        image: ImageSelection,
        extent: [u32; 3],
        offset: [i32; 3],
        source: &BlockSource,
    ) -> Result<(), WebGlError> {
        if offset.iter().any(|value| *value < 0) {
            return Err(WebGlError::InvalidValue);
        }
        let [x, y, z] = offset.map(|value| value as u32);
        let (object, level, layer, subresource_size) = if image.kind == TextureKind::Texture2DArray
        {
            let image = self.volume_at_level(image.id, image.kind, image.address.level as i32)?;
            (image.object, image.gpu_level, z, image.size)
        } else {
            let image = self.image_at_level(
                image.id,
                image.kind,
                image.address.level as i32,
                image.address.face.unwrap_or(0),
            )?;
            (
                image.object,
                image.gpu_level,
                image.gpu_layer,
                [image.size[0], image.size[1], 1],
            )
        };
        if object.row.internal_format() != image.format.gl {
            return Err(WebGlError::InvalidOperation);
        }
        if [x, y, z]
            .into_iter()
            .zip(extent)
            .zip(subresource_size)
            .any(|((offset, extent), limit)| offset.saturating_add(extent) > limit)
        {
            return Err(WebGlError::InvalidValue);
        }
        let partial_edge = (0x8dbb..=0x8dbe).contains(&image.format.gl);
        let aligned = |offset: u32, span: u32, whole: u32| {
            span.is_multiple_of(BLOCK_SIDE) || span + if partial_edge { offset } else { 0 } == whole
        };
        if !x.is_multiple_of(BLOCK_SIDE)
            || !y.is_multiple_of(BLOCK_SIDE)
            || !aligned(x, extent[0], subresource_size[0])
            || !aligned(y, extent[1], subresource_size[1])
        {
            return Err(WebGlError::InvalidOperation);
        }
        let bytes = self.unpack_blocks(source, image.format, extent)?;
        if let Some(gpu) = object.gpu.as_ref().filter(|_| !extent.contains(&0)) {
            write_blocks(
                &self.canvas.queue,
                &gpu.texture,
                level,
                [x, y, layer],
                extent,
                &bytes,
            );
        }
        if object.immutable_levels == 0 {
            self.refresh_compressed_chain(image.id, image.kind, image.address)?;
        }
        Ok(())
    }

    pub(super) fn store_compressed(
        &mut self,
        id: WebGlTextureId,
        kind: TextureKind,
        levels: i32,
        format: BlockFormat,
        [width, height, depth]: [i32; 3],
    ) -> Result<(), WebGlError> {
        if kind == TextureKind::Texture3D {
            return Err(WebGlError::InvalidOperation);
        }
        let [width, height] = self.image_size(0, [width, height])?;
        if levels <= 0
            || width == 0
            || height == 0
            || depth <= 0
            || (kind == TextureKind::TextureCube && width != height)
            || (kind == TextureKind::Texture2DArray
                && depth as u32 > self.canvas.device.limits().max_texture_array_layers)
        {
            return Err(WebGlError::InvalidValue);
        }
        if levels as u32 > width.max(height).ilog2() + 1 {
            return Err(WebGlError::InvalidOperation);
        }
        let extent = [width, height, depth as u32];
        validate_compressed_mip_size(extent, 0)?;
        let texture = self.allocate_compressed(format, kind, extent, levels as u32, true)?;
        self.textures.insert(id, texture);
        self.texture_levels.remove(&id);
        Ok(())
    }

    fn allocate_compressed(
        &self,
        format: BlockFormat,
        kind: TextureKind,
        [width, height, depth]: [u32; 3],
        mip_levels: u32,
        immutable: bool,
    ) -> Result<TextureObject, WebGlError> {
        let row = FormatRow::compressed(format.gl, format.native);
        let layers = if kind == TextureKind::TextureCube {
            6
        } else {
            depth
        };
        let gpu = if width == 0 || height == 0 || layers == 0 {
            None
        } else {
            let usage = row.storage_usage(&self.canvas.device)?;
            let texture = self.canvas.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("WebGL compressed image"),
                size: wgpu::Extent3d {
                    width: width.next_multiple_of(BLOCK_SIDE),
                    height: height.next_multiple_of(BLOCK_SIDE),
                    depth_or_array_layers: layers,
                },
                mip_level_count: mip_levels,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: format.native,
                usage,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(match kind {
                    TextureKind::Texture2D => wgpu::TextureViewDimension::D2,
                    TextureKind::TextureCube => wgpu::TextureViewDimension::Cube,
                    TextureKind::Texture2DArray => wgpu::TextureViewDimension::D2Array,
                    TextureKind::Texture3D => unreachable!(),
                }),
                ..Default::default()
            });
            Some(TextureGpu { texture, view })
        };
        Ok(TextureObject {
            gpu,
            row,
            kind,
            size: (width, height),
            depth_or_layers: layers,
            renderable: false,
            immutable_levels: if immutable { mip_levels } else { 0 },
        })
    }

    fn unpack_blocks<'a>(
        &'a self,
        source: &'a BlockSource,
        format: BlockFormat,
        [width, height, depth]: [u32; 3],
    ) -> Result<Cow<'a, [u8]>, WebGlError> {
        let block_bytes = format
            .native
            .block_copy_size(None)
            .expect("known block format");
        let required = u64::from(width.div_ceil(BLOCK_SIDE))
            * u64::from(height.div_ceil(BLOCK_SIDE))
            * u64::from(depth)
            * u64::from(block_bytes);
        let invalid = WebGlError::InvalidValue;
        match source {
            BlockSource::Client(source) => {
                if self.bound_pixel_unpack_buffer.is_some() {
                    return Err(WebGlError::InvalidOperation);
                }
                let bytes = client_byte_range(source)?;
                if bytes.len() as u64 != required {
                    return Err(invalid);
                }
                Ok(Cow::Borrowed(bytes))
            },
            BlockSource::Buffer {
                offset,
                byte_length,
            } => {
                let offset = u64::try_from(*offset).map_err(|_| invalid)?;
                let length = u64::try_from(*byte_length).map_err(|_| invalid)?;
                if length != required {
                    return Err(invalid);
                }
                let id = self
                    .bound_pixel_unpack_buffer
                    .ok_or(WebGlError::InvalidOperation)?;
                let buffer = self.buffers.get(&id).ok_or(WebGlError::InvalidOperation)?;
                let end = offset
                    .checked_add(length)
                    .ok_or(WebGlError::InvalidOperation)?;
                if let Some(bytes) = buffer.cpu_bytes(&self.canvas, offset..end)? {
                    return Ok(bytes);
                }
                let len = usize::try_from(length).map_err(|_| WebGlError::OutOfMemory)?;
                let mut zero = Vec::new();
                zero.try_reserve_exact(len)
                    .map_err(|_| WebGlError::OutOfMemory)?;
                zero.resize(len, 0);
                Ok(Cow::Owned(zero))
            },
        }
    }

    pub(in crate::webgl) fn generate_mipmap(&self, target: u32) -> Result<Reply, WebGlError> {
        let kind = self.texture_binding_kind(target)?;
        self.bound_image_texture(kind)?;
        // These formats are supplied as authored blocks, not GPU blend
        // targets; WebGL forbids automatic generation of their mipmaps.
        Err(WebGlError::InvalidOperation)
    }
}

fn validate_compressed_mip_size(
    [width, height, _]: [u32; 3],
    level: u32,
) -> Result<(), WebGlError> {
    if !(width << level).is_multiple_of(BLOCK_SIDE) || !(height << level).is_multiple_of(BLOCK_SIDE)
    {
        return Err(WebGlError::InvalidOperation);
    }
    Ok(())
}

fn write_blocks(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    level: u32,
    [x, y, z]: [u32; 3],
    [width, height, depth]: [u32; 3],
    data: &[u8],
) {
    let bytes = texture
        .format()
        .block_copy_size(None)
        .expect("known block format");
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: level,
            origin: wgpu::Origin3d { x, y, z },
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width.div_ceil(BLOCK_SIDE) * bytes),
            rows_per_image: Some(height.div_ceil(BLOCK_SIDE)),
        },
        wgpu::Extent3d {
            width: width.next_multiple_of(BLOCK_SIDE),
            height: height.next_multiple_of(BLOCK_SIDE),
            depth_or_array_layers: depth,
        },
    );
}
