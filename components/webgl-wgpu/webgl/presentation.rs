// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{WebGlCanvasTexture, create_canvas_texture};
use webgl_api::Reply;

impl WebGlContext {
    pub(super) fn initialize_drawing_buffer(&mut self) {
        if !self.context_options.alpha {
            self.canvas.clear(wgpu::Color::BLACK);
        }
        self.initialize_default_depth();
    }

    /// Hand a visible canvas image to the same-device compositor. A retained
    /// color copy lets it paint the composed contents even after the default
    /// framebuffer has been initialized for future GL commands.
    pub fn present_drawing_buffer(&mut self) -> Option<(&WebGlCanvasTexture, bool)> {
        if self.lost {
            return None;
        }
        self.canvas.queue.flush();
        let changed = self.canvas.output.damage.is_some();
        if self.context_options.preserve_drawing_buffer {
            self.canvas.output.damage = None;
            return Some((&self.canvas.output, changed));
        }
        if !changed {
            return self
                .canvas
                .presented
                .as_ref()
                .map(|presented| (presented, false));
        }
        let output = &self.canvas.output;
        let (width, height) = output.size;
        if self.canvas.presented.is_none() {
            let descriptor = WebGlCanvasDescriptor::new(width, height)
                .with_format(output.format)
                .with_alpha_mode(output.alpha_mode);
            match create_canvas_texture(&self.canvas.device, descriptor, output.generation) {
                Ok(texture) => self.canvas.presented = Some(texture),
                Err(error) => {
                    self.record_error(if error == WebGlCanvasError::OutOfMemory {
                        WebGlError::OutOfMemory
                    } else {
                        WebGlError::InvalidOperation
                    });
                    return None;
                },
            }
        }
        let presented = self.canvas.presented.as_ref()?;
        let device = &self.canvas.device;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("WebGL canvas presentation"),
        });
        encoder.copy_texture_to_texture(
            output.texture.as_image_copy(),
            presented.texture.as_image_copy(),
            output.texture.size(),
        );
        self.submit_default_discard(encoder);
        self.canvas
            .presented
            .as_ref()
            .map(|presented| (presented, true))
    }

    /// A transferred canvas publishes a retained CPU frame to its placeholder
    /// instead of registering the GPU view. Snapshot before discarding.
    pub(super) fn present_canvas_pixels(&mut self) -> Reply {
        if self.canvas.output.damage.is_none() {
            return Reply::None;
        }
        let reply = self.snapshot_canvas();
        if matches!(reply, Reply::Bytes(_)) {
            self.canvas.output.damage = None;
            if !self.context_options.preserve_drawing_buffer {
                let encoder =
                    self.canvas
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("WebGL placeholder presentation"),
                        });
                self.submit_default_discard(encoder);
            }
        }
        reply
    }

    fn submit_default_discard(&mut self, mut encoder: wgpu::CommandEncoder) {
        let blank = if self.context_options.alpha {
            wgpu::Color::TRANSPARENT
        } else {
            wgpu::Color::BLACK
        };
        let view = self.canvas.output.create_view();
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("WebGL default framebuffer initialization after presentation"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: renderbuffers::clear_to(blank),
                })],
                depth_stencil_attachment: self.canvas.depth_view().map(|view| {
                    wgpu::RenderPassDepthStencilAttachment {
                        view,
                        depth_ops: self
                            .canvas
                            .has_depth()
                            .then(|| renderbuffers::clear_to(1.0)),
                        stencil_ops: self
                            .canvas
                            .has_stencil()
                            .then(|| renderbuffers::clear_to(0)),
                    }
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        self.canvas.queue.submit([encoder.finish()]);
        self.canvas.output.damage = None;
        self.readback = None;
        self.finished = false;
    }
}
