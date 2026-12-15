// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::ColorBufferCommand;

const NONE: u32 = 0;
const BACK: u32 = 0x0405;
const READ_BUFFER: u32 = 0x0c02;
const DRAW_BUFFER0: u32 = 0x8825;

pub(in crate::webgl) struct BufferSelection {
    pub(super) draw: Vec<bool>,
    read: Option<usize>,
}

impl Default for BufferSelection {
    fn default() -> Self {
        Self {
            draw: vec![true],
            read: Some(0),
        }
    }
}

pub(in crate::webgl) fn draw_buffer_limit(device: &wgpu::Device) -> usize {
    let limits = device.limits();
    // Budget a full set of RGBA8 targets, including wgpu's per-pixel
    // attachment cost rather than just the number of color slots.
    let cost = wgpu::TextureFormat::Rgba8Unorm
        .target_pixel_byte_cost()
        .unwrap();
    limits
        .max_color_attachments
        .min(limits.max_color_attachment_bytes_per_sample / cost)
        .min(16) as usize
}

impl WebGlContext {
    pub(in crate::webgl) fn has_draw_buffers(&self) -> bool {
        self.profile == Profile::WebGl2 || self.extensions.has(extensions::WEBGL_DRAW_BUFFERS)
    }

    pub(in crate::webgl) fn color_slot_limit(&self) -> usize {
        if self.has_draw_buffers() {
            draw_buffer_limit(&self.canvas.device)
        } else {
            1
        }
    }

    pub(super) fn color_attachment_index(&self, attachment: u32) -> Option<usize> {
        let index = attachment.checked_sub(COLOR_ATTACHMENT0)? as usize;
        (index < self.color_slot_limit()).then_some(index)
    }

    pub(in crate::webgl) fn color_buffer_command(
        &mut self,
        command: ColorBufferCommand,
    ) -> Result<Reply, WebGlError> {
        if self.profile == Profile::WebGl1
            && (!self.has_draw_buffers() || !matches!(command, ColorBufferCommand::DrawBuffers(_)))
        {
            return Err(WebGlError::InvalidOperation);
        }
        match command {
            ColorBufferCommand::DrawBuffers(buffers) => self.set_draw_buffers(buffers)?,
            ColorBufferCommand::ReadBuffer(buffer) => self.set_read_buffer(buffer)?,
            ColorBufferCommand::InvalidateFramebuffer {
                target,
                attachments,
                rect,
            } => self.invalidate_framebuffer(target, &attachments, rect)?,
            ColorBufferCommand::BlitFramebuffer {
                source,
                destination,
                mask,
                filter,
            } => {
                self.invalidate_framebuffer_images();
                self.blit_framebuffer(source, destination, mask, filter)?;
            },
            ColorBufferCommand::ClearBuffer {
                buffer,
                draw_buffer,
                value,
            } => {
                self.invalidate_draw_images();
                self.clear_typed_buffer(buffer, draw_buffer, value)?;
            },
        }
        Ok(Reply::None)
    }

    fn invalidate_framebuffer(
        &self,
        target: u32,
        attachments: &[u32],
        rect: Option<[i32; 4]>,
    ) -> Result<(), WebGlError> {
        if rect.is_some_and(|[_, _, width, height]| width < 0 || height < 0) {
            return Err(WebGlError::InvalidValue);
        }
        let user = self.framebuffer_binding(self.framebuffer_target(target)?).is_some();
        let limit = COLOR_ATTACHMENT0 + self.color_slot_limit() as u32;
        for &attachment in attachments {
            match attachment {
                0x1800..=0x1802 if !user => (), // COLOR, DEPTH, STENCIL
                DEPTH_ATTACHMENT | STENCIL_ATTACHMENT | DEPTH_STENCIL_ATTACHMENT if user => (),
                COLOR_ATTACHMENT0..=0x8cff if user => {
                    if attachment >= limit {
                        return Err(WebGlError::InvalidOperation);
                    }
                },
                _ => return Err(WebGlError::InvalidEnum),
            }
        }
        // WebGL 2 permits ignoring discard hints. Even incomplete or absent
        // attachments are legal here; retain both storage and sampling views.
        Ok(())
    }

    fn set_draw_buffers(&mut self, buffers: Vec<u32>) -> Result<(), WebGlError> {
        if let Some(id) = self.bound_framebuffer {
            if buffers.len() > self.color_slot_limit() {
                return Err(WebGlError::InvalidValue);
            }
            for (index, &value) in buffers.iter().enumerate() {
                match value {
                    NONE => (),
                    _ if value == COLOR_ATTACHMENT0 + index as u32 => (),
                    BACK | COLOR_ATTACHMENT0..=0x8cff => return Err(WebGlError::InvalidOperation),
                    _ => return Err(WebGlError::InvalidEnum),
                }
            }
            self.framebuffers.get_mut(&id).unwrap().buffers.draw =
                buffers.into_iter().map(|value| value != NONE).collect();
        } else {
            let [buffer] = buffers.as_slice() else {
                return Err(WebGlError::InvalidOperation);
            };
            match *buffer {
                NONE | BACK => self.default_framebuffer_buffers.draw[0] = *buffer == BACK,
                _ if self.color_attachment_index(*buffer).is_some() => {
                    return Err(WebGlError::InvalidOperation);
                },
                _ => return Err(WebGlError::InvalidEnum),
            }
        }
        Ok(())
    }

    fn set_read_buffer(&mut self, buffer: u32) -> Result<(), WebGlError> {
        if let Some(id) = self.read_framebuffer {
            let read = match buffer {
                NONE => None,
                BACK => return Err(WebGlError::InvalidOperation),
                _ => Some(
                    self.color_attachment_index(buffer)
                        .ok_or(WebGlError::InvalidEnum)?,
                ),
            };
            self.framebuffers.get_mut(&id).unwrap().buffers.read = read;
        } else {
            self.default_framebuffer_buffers.read = match buffer {
                NONE => None,
                BACK => Some(0),
                _ if self.color_attachment_index(buffer).is_some() => {
                    return Err(WebGlError::InvalidOperation);
                },
                _ => return Err(WebGlError::InvalidEnum),
            };
        }
        Ok(())
    }

    fn buffer_selection(&self, binding: Option<WebGlFramebufferId>) -> &BufferSelection {
        match binding {
            Some(id) => &self.framebuffers[&id].buffers,
            None => &self.default_framebuffer_buffers,
        }
    }

    pub(in crate::webgl) fn color_buffer_parameter(&self, name: u32) -> Option<Reply> {
        if !self.has_draw_buffers() {
            return None;
        }
        let value = match name {
            0x8cdf | 0x8824 => self.color_slot_limit() as u32,
            READ_BUFFER if self.profile == Profile::WebGl2 => self
                .buffer_selection(self.read_framebuffer)
                .read
                .map_or(NONE, |index| {
                    if self.read_framebuffer.is_some() {
                        COLOR_ATTACHMENT0 + index as u32
                    } else {
                        BACK
                    }
                }),
            DRAW_BUFFER0..=0x8834 => {
                let index = (name - DRAW_BUFFER0) as usize;
                if index >= self.color_slot_limit() {
                    return None;
                }
                if !self
                    .buffer_selection(self.bound_framebuffer)
                    .draw
                    .get(index)
                    .copied()
                    .unwrap_or(false)
                {
                    NONE
                } else if self.bound_framebuffer.is_some() {
                    COLOR_ATTACHMENT0 + index as u32
                } else {
                    BACK
                }
            },
            _ => return None,
        };
        Some(Reply::Int(i64::from(value)))
    }

    pub(in crate::webgl) fn read_color_attachment(&self) -> Option<ColorAttachment<'_>> {
        let index = self.buffer_selection(self.read_framebuffer).read?;
        self.color_attachment(self.read_framebuffer, index)
    }

    pub(in crate::webgl) fn read_single_sample_color_attachment(
        &self,
    ) -> Option<ColorAttachment<'_>> {
        self.read_color_attachment()
            .filter(|image| image.texture.sample_count() == 1)
    }

    pub(in crate::webgl) fn read_attachment_object(&self) -> Option<FramebufferAttachment> {
        let id = self.read_framebuffer?;
        self.framebuffers[&id].color(self.buffer_selection(Some(id)).read?)
    }

    pub(in crate::webgl) fn draw_color_target(&self, index: usize) -> Option<ColorTarget> {
        self.draw_color_attachment(index).map(|color| color.view())
    }

    pub(in crate::webgl) fn draw_color_attachment(
        &self,
        index: usize,
    ) -> Option<ColorAttachment<'_>> {
        self.buffer_selection(self.bound_framebuffer)
            .draw
            .get(index)
            .copied()
            .unwrap_or(false)
            .then(|| self.color_attachment(self.bound_framebuffer, index))
            .flatten()
    }

    pub(in crate::webgl) fn has_draw_color(&self) -> bool {
        (0..self.buffer_selection(self.bound_framebuffer).draw.len())
            .any(|index| self.draw_color_attachment(index).is_some())
    }

    pub(in crate::webgl) fn framebuffer_samples_image(
        &self,
        texture: WebGlTextureId,
        levels: std::ops::RangeInclusive<u32>,
    ) -> bool {
        self.bound_framebuffer
            .and_then(|id| self.framebuffers.get(&id))
            .is_some_and(|framebuffer| {
                framebuffer.attachments().any(|attachment| {
                matches!(attachment, FramebufferAttachment::Texture(image) if image.id == texture
                    && levels.contains(&(image.level as u32)))
            })
            })
    }

    pub(in crate::webgl) fn draw_color_targets(&self) -> Vec<Option<ColorTarget>> {
        let mut targets: Vec<_> = (0..self.buffer_selection(self.bound_framebuffer).draw.len())
            .map(|index| self.draw_color_target(index))
            .collect();
        while targets.last().is_some_and(Option::is_none) {
            targets.pop();
        }
        targets
    }
}
