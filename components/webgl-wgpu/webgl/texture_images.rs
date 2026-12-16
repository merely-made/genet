// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::formats::{self, FormatRow};
use super::framebuffers::{ColorAttachment, TextureAttachment};
use super::*;
use webgl_api::{Command, PixelSource, Reply};

const TEXTURE_2D: u32 = 0x0de1;
const TEXTURE_CUBE_MAP: u32 = 0x8513;
const FIRST_CUBE_FACE: u32 = 0x8515;

#[cfg(test)]
mod catalog_tests;
mod compressed;
mod copy;
mod cube;
mod depth_upload;
mod image_io;
pub(super) use image_io::image_target;
use image_io::write_region;
mod mipmap;
#[cfg(test)]
mod tests;
mod unpack;
mod volume;

#[derive(Clone, Copy)]
struct Region {
    offset: [u32; 2],
    size: [u32; 2],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(super) struct ImageAddress {
    pub(super) level: u32,
    pub(super) face: Option<u32>,
}

struct ImageView<'a> {
    object: &'a TextureObject,
    gpu_level: u32,
    gpu_layer: u32,
    size: [u32; 2],
}

impl Region {
    fn at(offset: [i32; 2], size: [i32; 2]) -> Result<Self, WebGlError> {
        let [x, y] = offset;
        let [width, height] = size;
        if x < 0 || y < 0 || width < 0 || height < 0 {
            return Err(WebGlError::InvalidValue);
        }
        Ok(Self {
            offset: [x as u32, y as u32],
            size: [width as u32, height as u32],
        })
    }

    fn fits(self, size: [u32; 2]) -> bool {
        self.offset[0].saturating_add(self.size[0]) <= size[0]
            && self.offset[1].saturating_add(self.size[1]) <= size[1]
    }
}

impl WebGlContext {
    pub(super) fn texture_image_command(&mut self, command: Command) -> Result<Reply, WebGlError> {
        match command {
            Command::GetTexParameter { target, pname } => {
                return self.texture_parameter(target, pname);
            },
            Command::SetTexParameter {
                target,
                pname,
                value,
            } => {
                let kind = self.texture_binding_kind(target)?;
                let id = self.bound_image_texture(kind)?;
                if matches!(pname, 0x813c | 0x813d) {
                    self.sampling_views.invalidate(id);
                }
                self.texture_sampling.entry(id).or_default().set(
                    self.profile,
                    &self.extensions,
                    pname,
                    value,
                )?;
            },
            Command::TexImage2D {
                target,
                level,
                internal_format,
                width,
                height,
                border,
                format,
                ty,
                pixels,
            } => {
                self.tex_image_2d_checked(
                    target,
                    level,
                    [width, height],
                    border,
                    [internal_format, format, ty],
                    pixels.as_ref(),
                )?;
            },
            Command::TexSubImage2D {
                target,
                level,
                x_offset,
                y_offset,
                width,
                height,
                format,
                ty,
                pixels,
            } => {
                let region = Region::at([x_offset, y_offset], [width, height])?;
                self.tex_sub_image_2d_checked(
                    target,
                    level,
                    region,
                    [format, ty],
                    pixels.as_ref(),
                )?;
            },
            Command::TexStorage2D {
                target,
                levels,
                internal_format,
                width,
                height,
            } => {
                self.tex_storage_2d(target, levels, internal_format, [width, height])?;
            },
            Command::CopyTexImage2D {
                target,
                level,
                internal_format,
                x,
                y,
                width,
                height,
                border,
            } => {
                self.copy_tex_image_2d(
                    target,
                    level,
                    internal_format,
                    [x, y],
                    [width, height],
                    border,
                )?;
            },
            Command::CopyTexSubImage2D {
                target,
                level,
                x_offset,
                y_offset,
                x,
                y,
                width,
                height,
            } => {
                let region = Region::at([x_offset, y_offset], [width, height])?;
                self.copy_tex_sub_image_2d(target, level, [x, y], region)?;
            },
            _ => unreachable!("only texture image commands reach this dispatcher"),
        }
        Ok(Reply::None)
    }

    pub(super) fn bound_image_texture(
        &self,
        kind: TextureKind,
    ) -> Result<WebGlTextureId, WebGlError> {
        self.texture_units(kind)[self.active_texture_unit as usize]
            .ok_or(WebGlError::InvalidOperation)
    }

    pub(super) fn texture_binding_kind(&self, target: u32) -> Result<TextureKind, WebGlError> {
        match target {
            TEXTURE_2D => Ok(TextureKind::Texture2D),
            TEXTURE_CUBE_MAP => Ok(TextureKind::TextureCube),
            0x806f if self.profile == Profile::WebGl2 => Ok(TextureKind::Texture3D),
            0x8c1a if self.profile == Profile::WebGl2 => Ok(TextureKind::Texture2DArray),
            _ => Err(WebGlError::InvalidEnum),
        }
    }

    fn require_mutable_texture(&self, id: WebGlTextureId) -> Result<(), WebGlError> {
        if self
            .textures
            .get(&id)
            .is_some_and(|texture| texture.immutable_levels != 0)
        {
            Err(WebGlError::InvalidOperation)
        } else {
            Ok(())
        }
    }

    fn image_size(&self, level: i32, size: [i32; 2]) -> Result<[u32; 2], WebGlError> {
        let limit = self.canvas.device.limits().max_texture_dimension_2d;
        if level < 0 || level as u32 >= limit.ilog2() + 1 {
            return Err(WebGlError::InvalidValue);
        }
        if size
            .into_iter()
            .any(|value| value < 0 || value as u32 > limit >> level)
        {
            return Err(WebGlError::InvalidValue);
        }
        Ok(size.map(|value| value as u32))
    }

    // Applies to image definitions, not subimage rectangles or lookups.
    fn validate_image_definition(
        &self,
        kind: TextureKind,
        level: u32,
        [width, height]: [u32; 2],
    ) -> Result<(), WebGlError> {
        if (kind == TextureKind::TextureCube && width != height)
            || (self.profile == Profile::WebGl1
                && level != 0
                && [width, height].iter().any(|&n| n != 0 && !n.is_power_of_two()))
        {
            return Err(WebGlError::InvalidValue);
        }
        Ok(())
    }

    fn tex_image_2d_checked(
        &mut self,
        target: u32,
        level: i32,
        size: [i32; 2],
        border: i32,
        tuple: [u32; 3],
        pixels: Option<&PixelSource>,
    ) -> Result<(), WebGlError> {
        let (kind, layer) = image_target(target)?;
        let id = self.texture_for_write(kind)?;
        self.require_mutable_texture(id)?;
        if border != 0 {
            return Err(WebGlError::InvalidValue);
        }
        let legacy_depth = if self.has_legacy_depth_textures() {
            formats::legacy_depth_format(tuple)?
        } else {
            None
        };
        if legacy_depth.is_some()
            && (kind != TextureKind::Texture2D || level != 0 || pixels.is_some())
        {
            return Err(WebGlError::InvalidOperation);
        }
        let size = self.image_size(level, size)?;
        self.validate_image_definition(kind, level as u32, size)?;
        let [internal_format, format, ty] = tuple;
        if self.extensions.block_format(internal_format).is_some() {
            return Err(WebGlError::InvalidOperation);
        }
        let row = match legacy_depth {
            Some(row) => row,
            None => self.image_upload_format(internal_format, format, ty)?,
        };
        self.validate_unpacked_null(pixels)?;
        let pixels = pixels
            .map(|source| self.unpack_texture(row, size, source))
            .transpose()?;
        let address = ImageAddress {
            level: level as u32,
            face: (kind == TextureKind::TextureCube).then_some(layer),
        };
        self.define_mutable_image(id, address, row, size, pixels.as_deref())
    }

    pub(super) fn define_mutable_2d(
        &mut self,
        id: WebGlTextureId,
        level: u32,
        row: FormatRow,
        size: [u32; 2],
        pixels: Option<&[u8]>,
    ) -> Result<(), WebGlError> {
        self.define_mutable_image(id, ImageAddress { level, face: None }, row, size, pixels)
    }

    fn define_mutable_image(
        &mut self,
        id: WebGlTextureId,
        address: ImageAddress,
        row: FormatRow,
        size: [u32; 2],
        pixels: Option<&[u8]>,
    ) -> Result<(), WebGlError> {
        self.require_mutable_texture(id)?;
        let image = self.allocate_image(row, TextureKind::Texture2D, size, 0, pixels.is_none())?;
        if let (Some(pixels), Some(gpu)) = (pixels, &image.gpu) {
            self.write_image_pixels(
                row,
                &gpu.texture,
                [0, 0],
                Region {
                    offset: [0, 0],
                    size,
                },
                pixels,
            )?;
        }
        if address.level == 0 && address.face.is_none() {
            self.textures.insert(id, image);
        } else {
            self.texture_levels
                .entry(id)
                .or_default()
                .insert(address, image);
        }
        if let Some(kind) = self
            .textures
            .get(&id)
            .filter(|texture| texture.row.storage.block_dimensions() != (1, 1))
            .map(|texture| texture.kind)
        {
            return self.refresh_compressed_chain(id, kind, address);
        }
        self.refresh_mutable_cube_base(id, address.level, address.face)
    }

    fn tex_storage_2d(
        &mut self,
        target: u32,
        levels: i32,
        internal_format: u32,
        size: [i32; 2],
    ) -> Result<(), WebGlError> {
        if self.profile != Profile::WebGl2 {
            return Err(WebGlError::InvalidOperation);
        }
        let kind = match target {
            TEXTURE_2D => TextureKind::Texture2D,
            TEXTURE_CUBE_MAP => TextureKind::TextureCube,
            _ => return Err(WebGlError::InvalidEnum),
        };
        let id = self.texture_for_write(kind)?;
        self.require_mutable_texture(id)?;
        if let Some(format) = self.extensions.block_format(internal_format) {
            return self.store_compressed(id, kind, levels, format, [size[0], size[1], 1]);
        }
        let row = formats::sized_format(internal_format).ok_or(WebGlError::InvalidEnum)?;
        let size = self.image_size(0, size)?;
        if levels <= 0
            || size.contains(&0)
            || (kind == TextureKind::TextureCube && size[0] != size[1])
        {
            return Err(WebGlError::InvalidValue);
        }
        if levels as u32 > size[0].max(size[1]).ilog2() + 1 {
            return Err(WebGlError::InvalidOperation);
        }
        let image = self.allocate_image(row, kind, size, levels as u32, true)?;
        self.textures.insert(id, image);
        self.texture_levels.remove(&id);
        Ok(())
    }

    fn tex_sub_image_2d_checked(
        &mut self,
        target: u32,
        level: i32,
        region: Region,
        format_type: [u32; 2],
        pixels: Option<&PixelSource>,
    ) -> Result<(), WebGlError> {
        let (kind, layer) = image_target(target)?;
        let id = self.texture_for_write(kind)?;
        let [external, ty] = format_type;
        if self.has_legacy_depth_textures() && formats::is_legacy_depth_format(external) {
            return Err(WebGlError::InvalidOperation);
        }
        let image = self.image_at_level(id, kind, level, layer)?;
        if self.profile == Profile::WebGl1 && image.object.row.is_depth() {
            return Err(WebGlError::InvalidOperation);
        }
        if !region.fits(image.size) {
            return Err(WebGlError::InvalidValue);
        }
        if self.profile == Profile::WebGl1 && ty != image.object.row.source_type() {
            return Err(WebGlError::InvalidOperation);
        }
        let row = self.image_upload_format(image.object.row.internal_format(), external, ty)?;
        if row.storage != image.object.row.storage {
            return Err(WebGlError::InvalidOperation);
        }
        self.validate_unpacked_null(pixels)?;
        let source = pixels.ok_or(WebGlError::InvalidValue)?;
        let pixels = self.unpack_texture(row, region.size, source)?;
        if !region.size.contains(&0) {
            let gpu = image
                .object
                .gpu
                .as_ref()
                .ok_or(WebGlError::InvalidOperation)?;
            self.write_image_pixels(
                row,
                &gpu.texture,
                [image.gpu_level, image.gpu_layer],
                region,
                &pixels,
            )?;
        }
        self.refresh_mutable_cube_base(
            id,
            level as u32,
            (kind == TextureKind::TextureCube).then_some(layer),
        )
    }

    pub(super) fn texture_attachment(
        &self,
        attachment: TextureAttachment,
    ) -> Option<ColorAttachment<'_>> {
        let TextureAttachment {
            id,
            kind,
            level,
            layer,
        } = attachment;
        let (object, gpu_level, gpu_layer, size) = match kind {
            TextureKind::Texture3D | TextureKind::Texture2DArray => {
                let image = self.volume_at_level(id, kind, level).ok()?;
                if layer >= image.size[2] {
                    return None;
                }
                (
                    image.object,
                    image.gpu_level,
                    layer,
                    [image.size[0], image.size[1]],
                )
            },
            TextureKind::Texture2D | TextureKind::TextureCube => {
                let image = self.image_at_level(id, kind, level, layer).ok()?;
                (image.object, image.gpu_level, image.gpu_layer, image.size)
            },
        };
        if let Some(internal) = object.row.float_attachment_format()
            && !self.float_color_enabled(internal)
        {
            return None;
        }
        let gpu = object.gpu.as_ref().filter(|_| object.renderable)?;
        Some(ColorAttachment {
            // RGB and RGB_INTEGER can use RGBA backing. The spare channel
            // stays one across clears, draws, blits and readback.
            implicit_alpha: matches!(object.row.external_format(), 0x1907 | 0x8d98),
            texture: &gpu.texture,
            size: (size[0], size[1]),
            level: gpu_level,
            layer: gpu_layer,
            row: Some(object.row),
            internal_format: object.row.effective_color_format(),
        })
    }

    fn image_at_level(
        &self,
        id: WebGlTextureId,
        kind: TextureKind,
        level: i32,
        layer: u32,
    ) -> Result<ImageView<'_>, WebGlError> {
        self.image_size(level, [0, 0])?;
        let level = level as u32;
        let base = self.textures.get(&id);
        if let Some(base) = base.filter(|base| base.immutable_levels != 0) {
            if level >= base.immutable_levels || kind != base.kind {
                return Err(WebGlError::InvalidOperation);
            }
            let size = [(base.size.0 >> level).max(1), (base.size.1 >> level).max(1)];
            return Ok(ImageView {
                object: base,
                gpu_level: level,
                gpu_layer: layer,
                size,
            });
        }
        let levels = self.texture_levels.get(&id);
        let address = ImageAddress {
            level,
            face: (kind == TextureKind::TextureCube).then_some(layer),
        };
        let (object, gpu_layer) = match kind {
            TextureKind::Texture2D if level == 0 => (base.filter(|object| object.kind == kind), 0),
            TextureKind::Texture2D => (levels.and_then(|levels| levels.get(&address)), 0),
            TextureKind::TextureCube => match levels {
                Some(levels) => (levels.get(&address), 0),
                // The typed compatibility entry point allocates all six faces together.
                None if level == 0 => (base.filter(|object| object.kind == kind), layer),
                _ => (None, 0),
            },
            TextureKind::Texture3D | TextureKind::Texture2DArray => {
                return Err(WebGlError::InvalidEnum);
            },
        };
        let object = object.ok_or(WebGlError::InvalidOperation)?;
        Ok(ImageView {
            object,
            gpu_level: 0,
            gpu_layer,
            size: [object.size.0, object.size.1],
        })
    }

    fn allocate_image(
        &self,
        row: FormatRow,
        kind: TextureKind,
        size: [u32; 2],
        immutable_levels: u32,
        initialize: bool,
    ) -> Result<TextureObject, WebGlError> {
        let usage = row.storage_usage(&self.canvas.device)?;
        let layers = if kind == TextureKind::TextureCube {
            6
        } else {
            1
        };
        let (width, height) = (size[0], size[1]);
        let gpu = if size.contains(&0) {
            None
        } else {
            let texture = allocation::texture(
                &self.canvas.device,
                &wgpu::TextureDescriptor {
                    label: Some("WebGL texture image"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: layers,
                    },
                    mip_level_count: immutable_levels.max(1),
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: row.storage,
                    usage,
                    view_formats: &[],
                },
            )?;
            // Wgpu zeroes every native component. Expanded RGB needs opaque
            // alpha instead, including storage which has never been uploaded.
            if initialize {
                for level in 0..immutable_levels.max(1) {
                    let level_size = [(width >> level).max(1), (height >> level).max(1)];
                    if let Some(zeros) = row.zero_pixels(level_size[0], level_size[1])? {
                        let region = Region {
                            offset: [0, 0],
                            size: level_size,
                        };
                        for layer in 0..layers {
                            write_region(
                                &self.canvas.queue,
                                &texture,
                                level,
                                layer,
                                region,
                                &zeros,
                            );
                        }
                    }
                }
            }
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(if layers == 6 {
                    wgpu::TextureViewDimension::Cube
                } else {
                    wgpu::TextureViewDimension::D2
                }),
                ..Default::default()
            });
            Some(TextureGpu { texture, view })
        };
        Ok(TextureObject {
            renderable: gpu.is_some()
                && (kind == TextureKind::Texture2D || immutable_levels != 0 || row.is_depth())
                && usage.contains(wgpu::TextureUsages::RENDER_ATTACHMENT),
            row,
            gpu,
            kind,
            size: (width, height),
            depth_or_layers: layers,
            immutable_levels,
        })
    }
}
