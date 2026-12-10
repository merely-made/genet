/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::pipeline::{f32_slice_to_bytes, u16_slice_to_bytes};
use super::*;
use webgl_api::BufferData;
use wgpu::util::DeviceExt;

impl WebGlContext {
    pub fn create_buffer(&mut self) -> WebGlBufferId {
        WebGlBufferId(self.allocate_object(ObjectKind::Buffer).0)
    }

    pub fn create_texture(&mut self) -> WebGlTextureId {
        WebGlTextureId(self.allocate_object(ObjectKind::Texture).0)
    }

    pub fn create_framebuffer(&mut self) -> WebGlFramebufferId {
        let id = WebGlFramebufferId(self.allocate_object(ObjectKind::Framebuffer).0);
        self.framebuffers.insert(id, FramebufferObject::default());
        id
    }

    pub fn create_renderbuffer(&mut self) -> WebGlRenderbufferId {
        WebGlRenderbufferId(self.allocate_object(ObjectKind::Renderbuffer).0)
    }

    pub fn bind_buffer(&mut self, target: BufferTarget, buffer: Option<WebGlBufferId>) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        match target {
            BufferTarget::ArrayBuffer => self.bound_array_buffer = buffer,
            BufferTarget::ElementArrayBuffer => self.bound_element_array_buffer = buffer,
        }
    }

    pub fn bind_texture_2d(&mut self, texture: Option<WebGlTextureId>) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        self.bound_texture_2d_units[self.active_texture_unit as usize] = texture;
    }

    pub fn bind_texture_cube(&mut self, texture: Option<WebGlTextureId>) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        self.bound_texture_cube_units[self.active_texture_unit as usize] = texture;
    }

    pub fn active_texture(&mut self, unit: u32) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if unit as usize >= MAX_TEXTURE_IMAGE_UNITS {
            self.record_error(WebGlError::InvalidEnum);
            return;
        }
        self.active_texture_unit = unit;
    }

    pub fn bind_framebuffer(&mut self, framebuffer: Option<WebGlFramebufferId>) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if framebuffer.is_some_and(|id| !self.framebuffers.contains_key(&id)) {
            self.record_error(WebGlError::InvalidOperation);
            return;
        }
        self.bound_framebuffer = framebuffer;
    }

    pub fn bind_renderbuffer(&mut self, renderbuffer: Option<WebGlRenderbufferId>) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        self.bound_renderbuffer = renderbuffer;
    }

    pub fn tex_image_2d_rgba8(&mut self, width: u32, height: u32, pixels: &[u8]) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if width == 0 || height == 0 || pixels.len() != width as usize * height as usize * 4 {
            self.record_error(WebGlError::InvalidValue);
            return;
        }
        let Some(id) = self.bound_texture_2d_units[self.active_texture_unit as usize] else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        self.replace_texture_2d(
            id,
            width,
            height,
            wgpu::TextureFormat::Rgba8Unorm,
            true,
            Some(pixels),
        );
    }

    fn replace_texture_2d(
        &mut self,
        id: WebGlTextureId,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        renderable: bool,
        pixels: Option<&[u8]>,
    ) {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let mut usage = wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC;
        if renderable {
            usage |= wgpu::TextureUsages::RENDER_ATTACHMENT;
        }
        let texture = self.canvas.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("WebGL 2D texture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        });
        if let Some(pixels) = pixels {
            let pixel_bytes = format.block_copy_size(None).expect("known color format");
            self.canvas.queue.write_texture(
                texture.as_image_copy(),
                pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * pixel_bytes),
                    rows_per_image: Some(height),
                },
                size,
            );
        }
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.textures.insert(
            id,
            TextureObject {
                _texture: texture,
                view,
                kind: TextureKind::Texture2D,
                size: (width, height),
                renderable,
            },
        );
    }

    /// Upload one face of the cube texture bound to the active
    /// texture unit's `TEXTURE_CUBE_MAP` slot. If the texture
    /// doesn't exist yet, it's allocated at `width x height x 6`
    /// (all 6 layers zero-initialized — wgpu requires a complete
    /// cube view to be sample-able). Subsequent calls for other
    /// faces update their specific layer.
    pub fn tex_image_2d_cube_face(
        &mut self,
        face: CubeFace,
        width: u32,
        height: u32,
        pixels: &[u8],
    ) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if width == 0
            || height == 0
            || width != height
            || pixels.len() != width as usize * height as usize * 4
        {
            self.record_error(WebGlError::InvalidValue);
            return;
        }
        let Some(id) = self.bound_texture_cube_units[self.active_texture_unit as usize] else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        // Drop any 2D entry with this id that was sized wrong
        // for cube reuse.
        if let Some(existing) = self.textures.get(&id) {
            if existing.kind != TextureKind::TextureCube || existing.size != (width, height) {
                self.textures.remove(&id);
            }
        }
        if !self.textures.contains_key(&id) {
            let texture = self.canvas.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("webgl-wgpu cube texture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 6,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("webgl-wgpu cube texture view"),
                dimension: Some(wgpu::TextureViewDimension::Cube),
                ..Default::default()
            });
            self.textures.insert(
                id,
                TextureObject {
                    _texture: texture,
                    view,
                    kind: TextureKind::TextureCube,
                    renderable: true,
                    size: (width, height),
                },
            );
        }
        let texture_object = self.textures.get(&id).expect("texture just inserted");
        self.canvas.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture_object._texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: face.layer(),
                },
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }

    pub fn renderbuffer_storage_rgba8(&mut self, width: u32, height: u32) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if width == 0 || height == 0 {
            self.record_error(WebGlError::InvalidValue);
            return;
        }
        let Some(id) = self.bound_renderbuffer else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let texture = self.canvas.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("webgl-wgpu rgba8 renderbuffer"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        self.renderbuffers.insert(
            id,
            RenderbufferObject {
                texture,
                size: (width, height),
                format: wgpu::TextureFormat::Rgba8Unorm,
            },
        );
    }

    pub fn framebuffer_texture_2d(&mut self, texture: Option<WebGlTextureId>) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if texture.is_some_and(|texture| !self.textures.contains_key(&texture)) {
            self.record_error(WebGlError::InvalidOperation);
            return;
        }
        let Some(framebuffer_id) = self.bound_framebuffer else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(framebuffer) = self.framebuffers.get_mut(&framebuffer_id) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        framebuffer.color_texture = texture;
        framebuffer.color_renderbuffer = None;
    }

    pub fn framebuffer_renderbuffer(&mut self, renderbuffer: Option<WebGlRenderbufferId>) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if renderbuffer.is_some_and(|renderbuffer| !self.renderbuffers.contains_key(&renderbuffer))
        {
            self.record_error(WebGlError::InvalidOperation);
            return;
        }
        let Some(framebuffer_id) = self.bound_framebuffer else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(framebuffer) = self.framebuffers.get_mut(&framebuffer_id) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        framebuffer.color_texture = None;
        framebuffer.color_renderbuffer = renderbuffer;
    }

    pub fn check_framebuffer_status(&mut self) -> WebGlFramebufferStatus {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return WebGlFramebufferStatus::IncompleteAttachment;
        }
        self.current_framebuffer_status()
    }

    pub fn viewport(&mut self, x: u32, y: u32, width: u32, height: u32) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if let Err(error) = self.viewport_signed(x as i32, y as i32, width as i32, height as i32) {
            self.record_error(error);
        }
    }

    pub fn scissor(&mut self, x: u32, y: u32, width: u32, height: u32) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if let Err(error) = self.scissor_signed(x as i32, y as i32, width as i32, height as i32) {
            self.record_error(error);
        }
    }

    pub(super) fn viewport_signed(
        &mut self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Result<(), WebGlError> {
        if width < 0 || height < 0 {
            return Err(WebGlError::InvalidValue);
        }
        let limit = self.canvas.device.limits().max_texture_dimension_2d as i32;
        self.viewport = [x, y, width.min(limit), height.min(limit)];
        Ok(())
    }

    pub(super) fn scissor_signed(
        &mut self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Result<(), WebGlError> {
        if width < 0 || height < 0 {
            return Err(WebGlError::InvalidValue);
        }
        self.scissor_box = [x, y, width, height];
        Ok(())
    }

    pub(super) fn upload_base_texture(
        &mut self,
        format: formats::FormatRow,
        width: u32,
        height: u32,
        pixels: Option<&[u8]>,
    ) -> Result<(), WebGlError> {
        let limit = self.canvas.device.limits().max_texture_dimension_2d;
        if width > limit || height > limit {
            return Err(WebGlError::InvalidValue);
        }
        let id = self.bound_texture_2d_units[self.active_texture_unit as usize]
            .ok_or(WebGlError::InvalidOperation)?;
        if width == 0 || height == 0 {
            self.textures.remove(&id);
            return Ok(());
        }
        let pixels = match pixels {
            Some(bytes) => Some(format.unpack(
                bytes,
                width,
                height,
                self.unpack_alignment,
                self.unpack_flip_y,
                self.unpack_premultiply_alpha,
            )?),
            None => format.zero_pixels(width, height),
        };
        self.replace_texture_2d(
            id,
            width,
            height,
            format.storage,
            format.renderable,
            pixels.as_deref(),
        );
        Ok(())
    }

    pub(super) fn buffer_data_raw(
        &mut self,
        target: BufferTarget,
        data: BufferData,
    ) -> Result<(), WebGlError> {
        let id = self
            .bound_buffer_for_target(target)
            .ok_or(WebGlError::InvalidOperation)?;
        let byte_len = match &data {
            BufferData::Size(size) => u64::try_from(*size).map_err(|_| WebGlError::InvalidValue)?,
            BufferData::Bytes(data) => data.len() as u64,
        };
        let aligned = byte_len.checked_add(3).ok_or(WebGlError::InvalidValue)? & !3;
        if aligned > self.canvas.device.limits().max_buffer_size {
            return Err(WebGlError::InvalidValue);
        }
        let usage =
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST;
        let buffer = match &data {
            BufferData::Size(_) => self.canvas.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("WebGL buffer"),
                size: aligned,
                usage,
                mapped_at_creation: false,
            }),
            BufferData::Bytes(bytes) => {
                self.canvas
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("WebGL buffer"),
                        contents: bytes,
                        usage,
                    })
            },
        };
        let index_u16 = if target == BufferTarget::ElementArrayBuffer {
            Some(match data {
                BufferData::Size(_) => vec![0; byte_len as usize / 2],
                BufferData::Bytes(bytes) => bytes
                    .chunks_exact(2)
                    .map(|pair| u16::from_ne_bytes([pair[0], pair[1]]))
                    .collect(),
            })
        } else {
            None
        };
        self.buffers.insert(
            id,
            BufferObject {
                buffer,
                byte_len,
                index_u16,
            },
        );
        Ok(())
    }

    pub fn set_scissor_test_enabled(&mut self, enabled: bool) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        self.scissor_test_enabled = enabled;
    }

    pub fn buffer_data_f32(&mut self, target: BufferTarget, data: &[f32], _usage: BufferUsage) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        let Some(id) = self.bound_buffer_for_target(target) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let bytes = f32_slice_to_bytes(data);
        let buffer = self.canvas.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("webgl-wgpu array buffer"),
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: true,
        });
        buffer
            .slice(..)
            .get_mapped_range_mut()
            .expect("map range")
            .copy_from_slice(&bytes);
        buffer.unmap();
        self.buffers.insert(
            id,
            BufferObject {
                buffer,
                byte_len: bytes.len() as u64,
                index_u16: None,
            },
        );
    }

    pub fn buffer_data_u16(&mut self, target: BufferTarget, data: &[u16], _usage: BufferUsage) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if target != BufferTarget::ElementArrayBuffer {
            self.record_error(WebGlError::InvalidEnum);
            return;
        }
        let Some(id) = self.bound_buffer_for_target(target) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let bytes = u16_slice_to_bytes(data);
        let padded_size = bytes.len().div_ceil(4) * 4;
        let mut padded_bytes = vec![0u8; padded_size];
        padded_bytes[..bytes.len()].copy_from_slice(&bytes);
        let buffer = self.canvas.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("webgl-wgpu element array buffer"),
            size: padded_size as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: true,
        });
        buffer
            .slice(..)
            .get_mapped_range_mut()
            .expect("map range")
            .copy_from_slice(&padded_bytes);
        buffer.unmap();
        self.buffers.insert(
            id,
            BufferObject {
                buffer,
                byte_len: bytes.len() as u64,
                index_u16: Some(data.to_vec()),
            },
        );
    }
}
