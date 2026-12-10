/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::*;

impl WebGlContext {
    pub fn get_error(&mut self) -> WebGlError {
        let error = self.pending_error;
        self.pending_error = WebGlError::NoError;
        error
    }

    /// `gl.enable(DEPTH_TEST)` / `gl.disable(DEPTH_TEST)`
    /// equivalent. Records `InvalidOperation` if depth-test is
    /// enabled on a canvas that wasn't built with `depth = true`
    /// — there's no attachment to test against. Toggling rebakes
    /// the pipeline on next draw (the depth state is part of the
    /// pipeline cache key).
    pub fn set_depth_test_enabled(&mut self, enabled: bool) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if enabled && !self.canvas.has_depth() {
            self.record_error(WebGlError::InvalidOperation);
            return;
        }
        self.depth_test_enabled = enabled;
    }

    /// `gl.colorMask(r, g, b, a)` — per-channel write enable. Affects both
    /// subsequent draws and `clear`. Default is all-true.
    pub fn set_color_mask(&mut self, r: bool, g: bool, b: bool, a: bool) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        self.color_mask = [r, g, b, a];
    }

    /// The current `gl.colorMask` state (R, G, B, A).
    pub fn color_mask(&self) -> [bool; 4] {
        self.color_mask
    }

    /// `gl.depthFunc(func)`. Default is `Less`.
    pub fn set_depth_func(&mut self, func: DepthFunc) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        self.depth_func = func;
    }

    /// `gl.clearDepth(d)` — set the depth value used on the
    /// next `clear_depth_buffer` call. Clamped to [0, 1].
    pub fn set_clear_depth(&mut self, depth: f32) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        self.depth_clear_value = if depth.is_nan() {
            0.0
        } else {
            depth.clamp(0.0, 1.0)
        };
    }

    /// `gl.clear(DEPTH_BUFFER_BIT)` equivalent. No-ops with
    /// `InvalidOperation` if the canvas was built without a
    /// depth attachment.
    pub fn clear_depth_buffer(&mut self) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if self.current_framebuffer_status() != WebGlFramebufferStatus::Complete {
            self.record_error(WebGlError::InvalidFramebufferOperation);
            return;
        }
        if !self.canvas.has_depth() {
            self.record_error(WebGlError::InvalidOperation);
            return;
        }
        self.clear_default_depth(self.depth_clear_value);
    }

    pub(super) fn initialize_default_depth(&self) {
        self.clear_default_depth(1.0);
    }

    fn clear_default_depth(&self, clear: f32) {
        let Some(view) = self.canvas.depth_view() else {
            return;
        };
        let mut encoder =
            self.canvas
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("webgl-wgpu depth clear encoder"),
                });
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("webgl-wgpu depth clear"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        self.canvas.queue.submit([encoder.finish()]);
    }

    pub fn lose_context(&mut self) {
        self.lost = true;
        self.pending_syncs.clear();
        self.record_error(WebGlError::ContextLostWebgl);
    }

    pub fn restore_context(&mut self) -> Result<(), WebGlCanvasError> {
        let (width, height) = self.canvas.output.size;
        self.canvas.resize(width, height)?;
        self.buffers.clear();
        self.textures.clear();
        self.texture_targets.clear();
        self.texture_levels.clear();
        self.framebuffers.clear();
        self.renderbuffers.clear();
        self.shaders.clear();
        self.programs.clear();
        self.objects.clear();
        self.retired_objects.clear();
        self.pending_syncs.clear();
        self.uniform_locations.clear();
        self.translated_programs.clear();
        self.reset_vertex_arrays();
        self.bound_array_buffer = None;
        self.bound_texture_2d_units = [None; MAX_TEXTURE_IMAGE_UNITS];
        self.bound_texture_cube_units = [None; MAX_TEXTURE_IMAGE_UNITS];
        self.bound_texture_3d_units = [None; MAX_TEXTURE_IMAGE_UNITS];
        self.bound_texture_array_units = [None; MAX_TEXTURE_IMAGE_UNITS];
        self.active_texture_unit = 0;
        self.unpack_alignment = 4;
        self.unpack_row_length = 0;
        self.unpack_skip_pixels = 0;
        self.unpack_skip_rows = 0;
        self.unpack_image_height = 0;
        self.unpack_skip_images = 0;
        self.pack_alignment = 4;
        self.unpack_flip_y = false;
        self.unpack_premultiply_alpha = false;
        self.unpack_color_conversion = 0x9244;
        self.color_mask = [true; 4];
        self.bound_framebuffer = None;
        self.bound_renderbuffer = None;
        self.current_program = None;
        self.viewport = [0, 0, width as i32, height as i32];
        self.scissor_box = [0, 0, width as i32, height as i32];
        self.clear_color = [0.0; 4];
        self.dither_enabled = true;
        self.blend_enabled = false;
        self.blend = wgpu::BlendState::REPLACE;
        self.cull_enabled = false;
        self.cull_face = Some(wgpu::Face::Back);
        self.front_face = wgpu::FrontFace::Ccw;
        self.scissor_test_enabled = false;
        self.stencil = stencil::Stencil::default();
        self.lost = false;
        Ok(())
    }

    pub(super) fn bound_buffer_for_target(&self, target: BufferTarget) -> Option<WebGlBufferId> {
        match target {
            BufferTarget::ArrayBuffer => self.bound_array_buffer,
            BufferTarget::ElementArrayBuffer => self.vertex_array().element_buffer,
        }
    }

    pub(super) fn current_color_target_view(
        &self,
    ) -> Option<(wgpu::TextureView, wgpu::TextureFormat, (u32, u32))> {
        let Some(framebuffer_id) = self.bound_framebuffer else {
            return Some((
                self.canvas.output.create_view(),
                self.canvas.output.format,
                self.canvas.output.size,
            ));
        };
        let framebuffer = self.framebuffers.get(&framebuffer_id)?;
        if let Some(texture_id) = framebuffer.color_texture {
            let texture = self.textures.get(&texture_id)?;
            let gpu = texture.gpu.as_ref()?;
            return Some((
                gpu.texture.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    mip_level_count: Some(1),
                    array_layer_count: Some(1),
                    ..Default::default()
                }),
                gpu.texture.format(),
                texture.size,
            ));
        }
        if let Some(renderbuffer_id) = framebuffer.color_renderbuffer {
            let renderbuffer = self.renderbuffers.get(&renderbuffer_id)?;
            return Some((
                renderbuffer
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default()),
                renderbuffer.format,
                renderbuffer.size,
            ));
        }
        None
    }

    pub(super) fn current_framebuffer_status(&self) -> WebGlFramebufferStatus {
        let Some(framebuffer_id) = self.bound_framebuffer else {
            return WebGlFramebufferStatus::Complete;
        };
        let Some(framebuffer) = self.framebuffers.get(&framebuffer_id) else {
            return WebGlFramebufferStatus::IncompleteAttachment;
        };
        match (framebuffer.color_texture, framebuffer.color_renderbuffer) {
            (None, None) => WebGlFramebufferStatus::IncompleteMissingAttachment,
            (Some(texture_id), None) => {
                if self
                    .textures
                    .get(&texture_id)
                    .is_some_and(|texture| texture.renderable)
                {
                    WebGlFramebufferStatus::Complete
                } else {
                    WebGlFramebufferStatus::IncompleteAttachment
                }
            },
            (None, Some(renderbuffer_id)) => {
                if self.renderbuffers.contains_key(&renderbuffer_id) {
                    WebGlFramebufferStatus::Complete
                } else {
                    WebGlFramebufferStatus::IncompleteAttachment
                }
            },
            (Some(_), Some(_)) => WebGlFramebufferStatus::IncompleteAttachment,
        }
    }

    pub(super) fn current_readback_texture(&self) -> Option<(&wgpu::Texture, (u32, u32))> {
        let Some(framebuffer_id) = self.bound_framebuffer else {
            return Some((&self.canvas.output.texture, self.canvas.output.size));
        };
        let framebuffer = self.framebuffers.get(&framebuffer_id)?;
        if let Some(texture_id) = framebuffer.color_texture {
            let texture = self.textures.get(&texture_id)?;
            return Some((&texture.gpu.as_ref()?.texture, texture.size));
        }
        if let Some(renderbuffer_id) = framebuffer.color_renderbuffer {
            let renderbuffer = self.renderbuffers.get(&renderbuffer_id)?;
            return Some((&renderbuffer.texture, renderbuffer.size));
        }
        None
    }

    pub(super) fn record_error(&mut self, error: WebGlError) {
        if self.pending_error == WebGlError::NoError {
            self.pending_error = error;
        }
    }

    pub(super) fn set_program_link_failure(&mut self, program: WebGlProgramId, message: &str) {
        let Some(program) = self.programs.get_mut(&program) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        program.translated = None;
        program.reflection = None;
        program.attribute_locations.clear();
        program.pipelines.clear();
        program.uniform_block_bytes.clear();
        program.sampler_texture_units.clear();
        program.link_status = false;
        program.info_log = message.to_string();
    }

    pub(super) fn draw_scissor(&self, extent: (u32, u32)) -> [u32; 4] {
        if !self.scissor_test_enabled {
            return [0, 0, extent.0, extent.1];
        }
        let [x, y, width, height] = self.scissor_box.map(i64::from);
        let (target_width, target_height) = (i64::from(extent.0), i64::from(extent.1));
        let left = x.clamp(0, target_width);
        let right = (x + width).clamp(0, target_width);
        let bottom = y.clamp(0, target_height);
        let top = (y + height).clamp(0, target_height);
        [
            left as u32,
            (target_height - top) as u32,
            (right - left) as u32,
            (top - bottom) as u32,
        ]
    }

    pub(super) fn apply_draw_state(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        extent: (u32, u32),
    ) -> bool {
        let [x, y, width, height] = self.viewport.map(i64::from);
        let (target_width, target_height) = (i64::from(extent.0), i64::from(extent.1));
        let [sx, sy, sw, sh] = self.draw_scissor(extent);
        if x >= target_width
            || x + width <= 0
            || y >= target_height
            || y + height <= 0
            || width == 0
            || height == 0
            || sw == 0
            || sh == 0
        {
            return false;
        }
        pass.set_viewport(
            x as f32,
            (target_height - y - height) as f32,
            width as f32,
            height as f32,
            0.0,
            1.0,
        );
        pass.set_scissor_rect(sx, sy, sw, sh);
        true
    }
}

pub(super) fn blend_component(
    src: u32,
    dst: u32,
    alpha: bool,
) -> Result<wgpu::BlendComponent, WebGlError> {
    use wgpu::BlendFactor as F;
    let factor = |value| match value {
        0 => Ok(F::Zero),
        1 => Ok(F::One),
        0x0300 => Ok(if alpha { F::SrcAlpha } else { F::Src }),
        0x0301 => Ok(if alpha {
            F::OneMinusSrcAlpha
        } else {
            F::OneMinusSrc
        }),
        0x0302 => Ok(F::SrcAlpha),
        0x0303 => Ok(F::OneMinusSrcAlpha),
        0x0304 => Ok(F::DstAlpha),
        0x0305 => Ok(F::OneMinusDstAlpha),
        0x0306 => Ok(if alpha { F::DstAlpha } else { F::Dst }),
        0x0307 => Ok(if alpha {
            F::OneMinusDstAlpha
        } else {
            F::OneMinusDst
        }),
        0x0308 if !alpha => Ok(F::SrcAlphaSaturated),
        0x0308 => Ok(F::One),
        _ => Err(WebGlError::InvalidEnum),
    };
    Ok(wgpu::BlendComponent {
        src_factor: factor(src)?,
        dst_factor: factor(dst)?,
        operation: wgpu::BlendOperation::Add,
    })
}
