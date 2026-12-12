// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::formats::FormatRow;
use super::*;
use webgl_api::{Command, RenderbufferCommand, Reply};

mod blit;
mod buffers;
pub(super) use buffers::draw_buffer_limit;
mod parameters;
mod targets;
pub(super) use buffers::BufferSelection;
pub(super) use parameters::color_bits;

const FRAMEBUFFER: u32 = 0x8d40;
const DRAW_FRAMEBUFFER: u32 = 0x8ca9;
const READ_FRAMEBUFFER: u32 = 0x8ca8;
const COLOR_ATTACHMENT0: u32 = 0x8ce0;
const DEPTH_ATTACHMENT: u32 = 0x8d00;
const STENCIL_ATTACHMENT: u32 = 0x8d20;
const DEPTH_STENCIL_ATTACHMENT: u32 = 0x821a;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum FramebufferAttachment {
    Texture(TextureAttachment),
    Renderbuffer(WebGlRenderbufferId),
}

#[derive(Default)]
pub(super) struct FramebufferObject {
    colors: Vec<Option<FramebufferAttachment>>,
    buffers: BufferSelection,
    depth: Option<FramebufferAttachment>,
    stencil: Option<FramebufferAttachment>,
    combined: Option<FramebufferAttachment>,
    was_bound: bool,
}

impl FramebufferObject {
    pub(super) fn attachments(&self) -> impl Iterator<Item = FramebufferAttachment> {
        self.colors.iter().copied()
            .chain([self.depth, self.stencil, self.combined])
            .flatten()
    }

    fn color(&self, index: usize) -> Option<FramebufferAttachment> {
        self.colors.get(index).copied().flatten()
    }

    fn detach_matching(&mut self, matches: &impl Fn(FramebufferAttachment) -> bool) {
        for slot in self.colors.iter_mut().chain([&mut self.depth, &mut self.stencil, &mut self.combined]) {
            if slot.is_some_and(matches) {
                *slot = None;
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct TextureAttachment {
    pub id: WebGlTextureId,
    pub kind: TextureKind,
    pub level: i32,
    pub layer: u32,
}

pub(super) struct ColorAttachment<'a> {
    pub texture: &'a wgpu::Texture,
    pub size: (u32, u32),
    pub level: u32,
    pub layer: u32,
    pub row: Option<FormatRow>,
    pub internal_format: u32,
    pub implicit_alpha: bool,
}

impl ColorAttachment<'_> {
    fn view(&self) -> ColorTarget {
        ColorTarget {
            view: image_view(self.texture, self.level, self.layer, wgpu::TextureAspect::All),
            format: self.texture.format(),
            size: self.size,
            depth_slice: (self.texture.dimension() == wgpu::TextureDimension::D3)
                .then_some(self.layer),
            implicit_alpha: self.implicit_alpha,
            sample_count: self.texture.sample_count(),
        }
    }
}

fn image_view(
    texture: &wgpu::Texture,
    level: u32,
    layer: u32,
    aspect: wgpu::TextureAspect,
) -> wgpu::TextureView {
    let volume = texture.dimension() == wgpu::TextureDimension::D3;
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(if volume {
            wgpu::TextureViewDimension::D3
        } else {
            wgpu::TextureViewDimension::D2
        }),
        aspect,
        base_mip_level: level,
        mip_level_count: Some(1),
        base_array_layer: if volume { 0 } else { layer },
        array_layer_count: (!volume).then_some(1),
        ..Default::default()
    })
}

pub(super) struct ColorTarget {
    pub(super) view: wgpu::TextureView,
    pub(super) format: wgpu::TextureFormat,
    pub(super) size: (u32, u32),
    pub(super) depth_slice: Option<u32>,
    pub(super) implicit_alpha: bool,
    pub(super) sample_count: u32,
}

impl ColorTarget {
    pub(super) fn load(&self) -> wgpu::RenderPassColorAttachment<'_> {
        wgpu::RenderPassColorAttachment {
            view: &self.view,
            depth_slice: self.depth_slice,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            },
        }
    }
}

pub(super) struct DepthStencilTarget {
    pub(super) view: wgpu::TextureView,
    pub(super) format: wgpu::TextureFormat,
    pub(super) size: (u32, u32),
    pub(super) depth: bool,
    pub(super) stencil: bool,
    pub(super) sample_count: u32,
}

pub(super) fn physical_y(image_rows: bool, height: i64, bottom: i64, top: i64) -> i64 {
    if image_rows { bottom } else { height - top }
}

#[derive(Clone, Copy)]
enum FramebufferTarget {
    Both,
    Draw,
    Read,
}

impl WebGlContext {
    pub(super) fn framebuffer_command(&mut self, command: Command) -> Result<Reply, WebGlError> {
        match command {
            Command::CreateFramebuffer => Ok(Reply::Object(ObjectId(self.create_framebuffer().0))),
            Command::BindFramebuffer {
                target,
                framebuffer,
            } => {
                let target = self.framebuffer_target(target)?;
                let id = self
                    .optional_object(framebuffer, ObjectKind::Framebuffer)?
                    .map(WebGlFramebufferId);
                self.set_framebuffer_binding(target, id)?;
                Ok(Reply::None)
            },
            Command::CheckFramebufferStatus(target) => {
                let id = self.framebuffer_binding(self.framebuffer_target(target)?);
                Ok(Reply::Int(match self.framebuffer_status(id) {
                    WebGlFramebufferStatus::Complete => 0x8cd5,
                    WebGlFramebufferStatus::IncompleteAttachment => 0x8cd6,
                    WebGlFramebufferStatus::IncompleteMissingAttachment => 0x8cd7,
                    WebGlFramebufferStatus::IncompleteDimensions => 0x8cd9,
                    WebGlFramebufferStatus::IncompleteMultisample => 0x8d56,
                    WebGlFramebufferStatus::Unsupported => 0x8cdd,
                }))
            },
            Command::FramebufferTexture2D {
                target,
                attachment,
                texture_target,
                texture,
                level,
            } => {
                let target = self.framebuffer_target(target)?;
                let (kind, layer) = texture_images::image_target(texture_target)?;
                // With no image being attached, WebGL 2 does not use the
                // mip-level selector. WebGL 1 validates it even on detach.
                if texture != ObjectId::NULL || self.profile == Profile::WebGl1 {
                    self.validate_attachment_level(kind, level)?;
                }
                let texture = self
                    .optional_object(texture, ObjectKind::Texture)?
                    .map(|id| TextureAttachment {
                        id: WebGlTextureId(id),
                        kind,
                        level,
                        layer,
                    });
                self.set_texture_attachment(target, attachment, texture)?;
                Ok(Reply::None)
            },
            Command::FramebufferTextureLayer {
                target,
                attachment,
                texture,
                level,
                layer,
            } => {
                if self.profile != Profile::WebGl2 {
                    return Err(WebGlError::InvalidOperation);
                }
                let target = self.framebuffer_target(target)?;
                if level < 0 || layer < 0 {
                    return Err(WebGlError::InvalidValue);
                }
                let texture =
                    if let Some(id) = self.optional_object(texture, ObjectKind::Texture)? {
                        let id = WebGlTextureId(id);
                        let Some(&kind @ (TextureKind::Texture3D | TextureKind::Texture2DArray)) =
                            self.texture_targets.get(&id)
                        else {
                            return Err(WebGlError::InvalidOperation);
                        };
                        self.validate_attachment_level(kind, level)?;
                        let limits = self.canvas.device.limits();
                        let max_layers = match kind {
                            TextureKind::Texture3D => limits.max_texture_dimension_3d >> level,
                            _ => limits.max_texture_array_layers,
                        };
                        if layer as u32 >= max_layers {
                            return Err(WebGlError::InvalidValue);
                        }
                        Some(TextureAttachment {
                            id,
                            kind,
                            level,
                            layer: layer as u32,
                        })
                    } else {
                        None
                    };
                self.set_texture_attachment(target, attachment, texture)?;
                Ok(Reply::None)
            },
            _ => unreachable!(),
        }
    }

    pub(super) fn renderbuffer_attachment_command(
        &mut self,
        command: RenderbufferCommand,
    ) -> Result<Reply, WebGlError> {
        match command {
            RenderbufferCommand::Attach {
                target,
                attachment,
                renderbuffer_target,
                renderbuffer,
            } => {
                let target = self.framebuffer_target(target)?;
                renderbuffers::validate_target(renderbuffer_target)?;
                let renderbuffer = self.optional_object(renderbuffer, ObjectKind::Renderbuffer)?;
                if renderbuffer.is_some_and(|id| !self.is_renderbuffer(ObjectId(id))) {
                    return Err(WebGlError::InvalidOperation);
                }
                self.set_framebuffer_attachment(
                    target,
                    attachment,
                    renderbuffer
                        .map(|id| FramebufferAttachment::Renderbuffer(WebGlRenderbufferId(id))),
                )?;
                Ok(Reply::None)
            },
            RenderbufferCommand::AttachmentParameter {
                target,
                attachment,
                pname,
            } => {
                let id = self.framebuffer_binding(self.framebuffer_target(target)?);
                self.attachment_parameter(id, attachment, pname)
            },
            _ => unreachable!("only renderbuffer attachment commands enter this path"),
        }
    }

    fn framebuffer_target(&self, target: u32) -> Result<FramebufferTarget, WebGlError> {
        match target {
            FRAMEBUFFER => Ok(FramebufferTarget::Both),
            DRAW_FRAMEBUFFER if self.profile == Profile::WebGl2 => Ok(FramebufferTarget::Draw),
            READ_FRAMEBUFFER if self.profile == Profile::WebGl2 => Ok(FramebufferTarget::Read),
            _ => Err(WebGlError::InvalidEnum),
        }
    }

    fn framebuffer_binding(&self, target: FramebufferTarget) -> Option<WebGlFramebufferId> {
        match target {
            FramebufferTarget::Both | FramebufferTarget::Draw => self.bound_framebuffer,
            FramebufferTarget::Read => self.read_framebuffer,
        }
    }

    fn set_framebuffer_binding(
        &mut self,
        target: FramebufferTarget,
        id: Option<WebGlFramebufferId>,
    ) -> Result<(), WebGlError> {
        if let Some(id) = id {
            self.framebuffers
                .get_mut(&id)
                .ok_or(WebGlError::InvalidOperation)?
                .was_bound = true;
        }
        if !matches!(target, FramebufferTarget::Read) {
            self.bound_framebuffer = id;
        }
        if !matches!(target, FramebufferTarget::Draw) {
            self.read_framebuffer = id;
        }
        Ok(())
    }

    pub fn bind_framebuffer(&mut self, framebuffer: Option<WebGlFramebufferId>) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
        } else if let Err(error) =
            self.set_framebuffer_binding(FramebufferTarget::Both, framebuffer)
        {
            self.record_error(error);
        }
    }

    pub(super) fn is_framebuffer(&self, object: ObjectId) -> bool {
        self.objects.get(&object) == Some(&ObjectKind::Framebuffer)
            && self
                .framebuffers
                .get(&WebGlFramebufferId(object.0))
                .is_some_and(|fbo| fbo.was_bound)
    }

    pub(super) fn unbind_deleted_framebuffer(&mut self, id: WebGlFramebufferId) {
        if self.bound_framebuffer == Some(id) {
            self.bound_framebuffer = None;
        }
        if self.read_framebuffer == Some(id) {
            self.read_framebuffer = None;
        }
    }

    fn validate_attachment_level(&self, kind: TextureKind, level: i32) -> Result<(), WebGlError> {
        let limits = self.canvas.device.limits();
        let max_side = if kind == TextureKind::Texture3D {
            limits.max_texture_dimension_3d
        } else {
            limits.max_texture_dimension_2d
        };
        if level < 0
            || level as u32 > max_side.ilog2()
            || (self.profile == Profile::WebGl1
                && level != 0
                && !self.extensions.has(extensions::FBO_RENDER_MIPMAP))
        {
            return Err(WebGlError::InvalidValue);
        }
        Ok(())
    }

    fn set_texture_attachment(
        &mut self,
        target: FramebufferTarget,
        attachment: u32,
        texture: Option<TextureAttachment>,
    ) -> Result<(), WebGlError> {
        if texture
            .is_some_and(|texture| self.texture_targets.get(&texture.id) != Some(&texture.kind))
        {
            return Err(WebGlError::InvalidOperation);
        }
        self.set_framebuffer_attachment(
            target,
            attachment,
            texture.map(FramebufferAttachment::Texture),
        )
    }

    fn set_framebuffer_attachment(
        &mut self,
        target: FramebufferTarget,
        attachment: u32,
        image: Option<FramebufferAttachment>,
    ) -> Result<(), WebGlError> {
        let color = self.color_attachment_index(attachment);
        let id = self
            .framebuffer_binding(target)
            .ok_or(WebGlError::InvalidOperation)?;
        let fbo = self
            .framebuffers
            .get_mut(&id)
            .ok_or(WebGlError::InvalidOperation)?;
        match attachment {
            _ if let Some(index) = color => {
                if index >= fbo.colors.len() {
                    fbo.colors.resize(index + 1, None);
                }
                fbo.colors[index] = image;
            },
            DEPTH_ATTACHMENT => fbo.depth = image,
            STENCIL_ATTACHMENT => fbo.stencil = image,
            DEPTH_STENCIL_ATTACHMENT if self.profile == Profile::WebGl1 => fbo.combined = image,
            DEPTH_STENCIL_ATTACHMENT => {
                fbo.depth = image;
                fbo.stencil = image;
            },
            _ => return Err(WebGlError::InvalidEnum),
        }
        self.collect_retired_objects();
        Ok(())
    }

    pub fn framebuffer_texture_2d(&mut self, texture: Option<WebGlTextureId>) {
        let result = if self.lost {
            Err(WebGlError::ContextLostWebgl)
        } else {
            let texture = texture.map(|id| TextureAttachment {
                id,
                kind: TextureKind::Texture2D,
                level: 0,
                layer: 0,
            });
            self.set_texture_attachment(FramebufferTarget::Both, COLOR_ATTACHMENT0, texture)
        };
        if let Err(error) = result {
            self.record_error(error);
        }
    }

    pub fn framebuffer_renderbuffer(&mut self, renderbuffer: Option<WebGlRenderbufferId>) {
        let result = if self.lost {
            Err(WebGlError::ContextLostWebgl)
        } else if renderbuffer.is_some_and(|id| !self.renderbuffers.contains_key(&id)) {
            Err(WebGlError::InvalidOperation)
        } else {
            self.set_framebuffer_attachment(
                FramebufferTarget::Both,
                COLOR_ATTACHMENT0,
                renderbuffer.map(FramebufferAttachment::Renderbuffer),
            )
        };
        if let Err(error) = result {
            self.record_error(error);
        }
    }

    pub fn check_framebuffer_status(&mut self) -> WebGlFramebufferStatus {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return WebGlFramebufferStatus::IncompleteAttachment;
        }
        self.current_framebuffer_status()
    }

    pub(super) fn detach_deleted_renderbuffer(&mut self, renderbuffer: WebGlRenderbufferId) {
        if self.bound_renderbuffer == Some(renderbuffer) {
            self.bound_renderbuffer = None;
        }
        self.detach_bound_images(|image| image == FramebufferAttachment::Renderbuffer(renderbuffer));
    }

    pub(super) fn detach_deleted_texture(&mut self, id: WebGlTextureId) {
        for binding in [
            &mut self.bound_texture_2d_units,
            &mut self.bound_texture_cube_units,
            &mut self.bound_texture_3d_units,
            &mut self.bound_texture_array_units,
        ]
        .into_iter()
        .flatten()
        {
            if *binding == Some(id) {
                *binding = None;
            }
        }
        self.detach_bound_images(
            |image| matches!(image, FramebufferAttachment::Texture(texture) if texture.id == id),
        );
    }

    fn detach_bound_images(&mut self, matches: impl Fn(FramebufferAttachment) -> bool) {
        // Other framebuffers still hold their images until detached or destroyed.
        for id in [self.bound_framebuffer, self.read_framebuffer]
            .into_iter()
            .flatten()
        {
            if let Some(fbo) = self.framebuffers.get_mut(&id) {
                fbo.detach_matching(&matches);
            }
        }
    }

    fn renderbuffer_image(
        &self,
        id: WebGlRenderbufferId,
    ) -> Option<&renderbuffers::RenderbufferImage> {
        self.renderbuffers.get(&id)?.image.as_ref()
    }

    pub(super) fn raster_front_face(&self) -> wgpu::FrontFace {
        use wgpu::FrontFace::{Ccw, Cw};
        match (self.bound_framebuffer.is_some(), self.front_face) {
            (false, face) => face,
            (true, Ccw) => Cw,
            (true, Cw) => Ccw,
        }
    }
}
