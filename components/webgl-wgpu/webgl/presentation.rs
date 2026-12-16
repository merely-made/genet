// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{WebGlCanvasTexture, create_canvas_texture};
use webgl_api::Reply;

impl WebGlContext {
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), WebGlCanvasError> {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return Ok(());
        }
        let previous_height = self.canvas.descriptor.size.1;
        if let Err(error) = self.canvas.resize(width, height) {
            if self.canvas.output.is_none() {
                self.lose_context();
            }
            return Err(error);
        }
        self.invalidate_fragment_window_pipelines(previous_height);
        self.initialize_drawing_buffer();
        self.readback = None;
        self.finished = false;
        // Drawing-buffer storage changes, but viewport and scissor are GL
        // state and keep their caller-established values.
        Ok(())
    }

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
        if self.context_options.preserve_drawing_buffer {
            let output = self.canvas.output.as_mut()?;
            let changed = output.damage.take().is_some();
            return Some((output, changed));
        }
        let output = self.canvas.output.as_ref()?;
        if output.damage.is_none() {
            return self
                .canvas
                .presented
                .as_ref()
                .map(|presented| (presented, false));
        }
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
        if self
            .canvas
            .output
            .as_ref()
            .is_none_or(|output| output.damage.is_none())
        {
            return Reply::None;
        }
        let reply = self.snapshot_canvas();
        if matches!(reply, Reply::Bytes(_)) {
            if let Some(output) = &mut self.canvas.output {
                output.damage = None;
            }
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
        let Some(output) = &self.canvas.output else {
            return;
        };
        let view = output.create_view();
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
        if let Some(output) = &mut self.canvas.output {
            output.damage = None;
        }
        self.readback = None;
        self.finished = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WebGlDevice;
    use crate::webgl::test_support::make_device_with_features;
    use webgl_api::{Command, ContextAttributes, ContextRequest};

    #[test]
    fn replacing_a_presented_canvas_at_exact_budget_and_losing_on_partial_failure() {
        let (device, queue) = make_device_with_features(wgpu::Features::empty());
        let device = WebGlDevice::from(device);
        assert!(device.limit() >= 2 << 30);
        for profile in [Profile::WebGl1, Profile::WebGl2] {
            device.set_limit(512);
            let mut gl = WebGlContext::create(
                device.clone(),
                queue.clone(),
                ContextRequest {
                    width: 4,
                    height: 4,
                    profile,
                    attributes: ContextAttributes {
                        stencil: true,
                        ..Default::default()
                    },
                },
            )
            .unwrap();
            gl.present_drawing_buffer().unwrap();
            assert_eq!(device.live_bytes(), 192);
            gl.resize(8, 8).unwrap();
            assert_eq!(device.live_bytes(), 512);
            assert_eq!(gl.texture().generation, 1);
            assert!(gl.canvas.has_stencil());
            assert!(gl.canvas.has_depth());
            assert_eq!(gl.resize(0, 8), Err(WebGlCanvasError::EmptySize));
            assert_eq!(gl.texture().size, (8, 8));
            assert_eq!(device.live_bytes(), 512);

            // Enough room for color but not depth/stencil. Even the partial
            // replacement must be gone, and all lost replies must be safe.
            device.set_limit(256);
            assert_eq!(gl.resize(8, 8), Err(WebGlCanvasError::OutOfMemory));
            assert_eq!(device.live_bytes(), 0);
            assert!(gl.canvas.live_texture().is_none());
            assert!(gl.present_drawing_buffer().is_none());
            assert_eq!(gl.dispatch(Command::GetError), Reply::Int(0x9242));
            assert_eq!(gl.dispatch(Command::GetError), Reply::Int(0));
            assert_eq!(gl.restore_context(), Err(WebGlCanvasError::OutOfMemory));
            assert!(gl.is_lost());
            assert_eq!(device.live_bytes(), 0);
            device.set_limit(512);
            gl.restore_context().unwrap();
            assert!(!gl.is_lost());
            assert_eq!(gl.texture().generation, 2);
            assert_eq!(gl.texture().size, (8, 8));
            assert!(gl.canvas.has_stencil());
            drop(gl);
            assert_eq!(device.live_bytes(), 0);
        }
    }

    #[test]
    fn two_placements_hold_one_old_generation_through_resize_and_loss() {
        let (device, queue) = make_device_with_features(wgpu::Features::empty());
        let device = WebGlDevice::from(device);
        let mut gl = WebGlContext::create(
            device.clone(),
            queue,
            ContextRequest {
                width: 4,
                height: 4,
                profile: Profile::WebGl1,
                attributes: ContextAttributes {
                    preserve_drawing_buffer: true,
                    ..Default::default()
                },
            },
        )
        .unwrap();
        let (image, _) = gl.present_drawing_buffer().unwrap();
        let a = image.staged_view();
        let b = image.staged_view();
        gl.resize(8, 8).unwrap();
        assert_eq!(device.live_bytes(), 512 + 64);
        gl.lose_context();
        assert_eq!(device.live_bytes(), 64);
        drop(a);
        assert_eq!(device.live_bytes(), 64);
        drop(b);
        assert_eq!(device.live_bytes(), 0);
    }
}
