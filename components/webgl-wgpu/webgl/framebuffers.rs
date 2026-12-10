// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::formats::FormatRow;
use super::*;
use webgl_api::{Command, Reply};

const FRAMEBUFFER: u32 = 0x8d40;
const DRAW_FRAMEBUFFER: u32 = 0x8ca9;
const READ_FRAMEBUFFER: u32 = 0x8ca8;
const COLOR_ATTACHMENT0: u32 = 0x8ce0;

#[derive(Clone, Copy)]
pub(super) enum FramebufferAttachment {
    Texture(TextureAttachment),
    Renderbuffer(WebGlRenderbufferId),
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
}

impl ColorAttachment<'_> {
    fn view(&self) -> (wgpu::TextureView, Option<u32>) {
        let volume = self.texture.dimension() == wgpu::TextureDimension::D3;
        let view = self.texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(if volume {
                wgpu::TextureViewDimension::D3
            } else {
                wgpu::TextureViewDimension::D2
            }),
            base_mip_level: self.level,
            mip_level_count: Some(1),
            base_array_layer: if volume { 0 } else { self.layer },
            array_layer_count: (!volume).then_some(1),
            ..Default::default()
        });
        (view, volume.then_some(self.layer))
    }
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
                self.validate_attachment_level(kind, level)?;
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
            || (self.profile == Profile::WebGl1 && level != 0)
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
        if attachment != COLOR_ATTACHMENT0 {
            return Err(WebGlError::InvalidEnum);
        }
        if texture
            .is_some_and(|texture| self.texture_targets.get(&texture.id) != Some(&texture.kind))
        {
            return Err(WebGlError::InvalidOperation);
        }
        self.set_framebuffer_color(target, texture.map(FramebufferAttachment::Texture))
    }

    fn set_framebuffer_color(
        &mut self,
        target: FramebufferTarget,
        color: Option<FramebufferAttachment>,
    ) -> Result<(), WebGlError> {
        let id = self
            .framebuffer_binding(target)
            .ok_or(WebGlError::InvalidOperation)?;
        self.framebuffers
            .get_mut(&id)
            .ok_or(WebGlError::InvalidOperation)?
            .color = color;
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
            self.set_framebuffer_color(
                FramebufferTarget::Both,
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

    fn framebuffer_status(&self, id: Option<WebGlFramebufferId>) -> WebGlFramebufferStatus {
        let Some(id) = id else {
            return WebGlFramebufferStatus::Complete;
        };
        let Some(framebuffer) = self.framebuffers.get(&id) else {
            return WebGlFramebufferStatus::IncompleteAttachment;
        };
        if framebuffer.color.is_none() {
            WebGlFramebufferStatus::IncompleteMissingAttachment
        } else if self.color_attachment(Some(id)).is_some() {
            WebGlFramebufferStatus::Complete
        } else {
            WebGlFramebufferStatus::IncompleteAttachment
        }
    }

    pub(super) fn current_framebuffer_status(&self) -> WebGlFramebufferStatus {
        self.framebuffer_status(self.bound_framebuffer)
    }

    pub(super) fn read_framebuffer_status(&self) -> WebGlFramebufferStatus {
        self.framebuffer_status(self.read_framebuffer)
    }

    pub(super) fn color_attachment(
        &self,
        id: Option<WebGlFramebufferId>,
    ) -> Option<ColorAttachment<'_>> {
        let Some(framebuffer) = id else {
            return Some(ColorAttachment {
                texture: &self.canvas.output.texture,
                size: self.canvas.output.size,
                level: 0,
                layer: 0,
                row: None,
            });
        };
        match self.framebuffers.get(&framebuffer)?.color? {
            FramebufferAttachment::Texture(attachment) => self.texture_attachment(attachment),
            FramebufferAttachment::Renderbuffer(id) => {
                let renderbuffer = self.renderbuffers.get(&id)?;
                Some(ColorAttachment {
                    texture: &renderbuffer.texture,
                    size: renderbuffer.size,
                    level: 0,
                    layer: 0,
                    row: None,
                })
            },
        }
    }

    pub(super) fn current_color_target_view(
        &self,
    ) -> Option<(
        wgpu::TextureView,
        wgpu::TextureFormat,
        (u32, u32),
        Option<u32>,
    )> {
        let color = self.color_attachment(self.bound_framebuffer)?;
        let (view, depth_slice) = color.view();
        Some((view, color.texture.format(), color.size, depth_slice))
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
