/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::*;

impl WebGlContext {
    pub fn get_error(&mut self) -> WebGlError {
        if self.pending_error == WebGlError::NoError {
            return self
                .canvas
                .queue
                .take_error()
                .unwrap_or(WebGlError::NoError);
        }
        let error = self.pending_error;
        self.pending_error = WebGlError::NoError;
        error
    }

    /// `gl.enable(DEPTH_TEST)` / `gl.disable(DEPTH_TEST)`
    /// equivalent for typed callers. Records `InvalidOperation` when
    /// enabling the test without an attached depth buffer.
    pub fn set_depth_test_enabled(&mut self, enabled: bool) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if enabled
            && !self.current_depth_stencil_target().is_some_and(|target| target.depth)
        {
            self.record_error(WebGlError::InvalidOperation);
            return;
        }
        self.depth.enabled = enabled;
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
        self.depth.compare = func;
    }

    /// `gl.clearDepth(d)` — set the depth value used on the
    /// next `clear_depth_buffer` call. Clamped to [0, 1].
    pub fn set_clear_depth(&mut self, depth: f32) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        self.depth.clear = depth::clamp_depth(depth);
    }

    /// `gl.clear(DEPTH_BUFFER_BIT)` equivalent for the bound draw target.
    pub fn clear_depth_buffer(&mut self) {
        self.clear_depth_to(self.depth.clear);
    }

    pub(super) fn clear_depth_to(&mut self, value: f32) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if self.current_framebuffer_status() != WebGlFramebufferStatus::Complete {
            self.record_error(WebGlError::InvalidFramebufferOperation);
            return;
        }
        let Some(target) = self
            .current_depth_stencil_target()
            .filter(|target| target.depth)
        else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        if self.feedback.discard || !self.depth.write {
            return;
        }
        if self.scissor_test_enabled {
            if let Err(error) = self.clear_scissored_depth(target, value) {
                self.record_error(error);
            }
        } else {
            self.clear_entire_depth_stencil(&target.view, Some(value), None);
        }
        self.finished = false;
    }

    pub(super) fn initialize_default_depth(&self) {
        if let Some(view) = self.canvas.depth_view() {
            let depth = self.canvas.has_depth().then_some(1.0);
            let stencil = self.canvas.has_stencil().then_some(0);
            self.clear_entire_depth_stencil(view, depth, stencil);
        }
    }

    fn clear_entire_depth_stencil(
        &self,
        view: &wgpu::TextureView,
        depth: Option<f32>,
        stencil: Option<u32>,
    ) {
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
                    depth_ops: depth.map(renderbuffers::clear_to),
                    stencil_ops: stencil.map(renderbuffers::clear_to),
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        self.canvas.queue.submit([encoder.finish()]);
    }

    pub(super) fn invalidate_fragment_window_pipelines(&mut self, previous_height: u32) {
        if self.canvas.descriptor.size.1 != previous_height {
            for program in self.programs.values_mut() {
                program
                    .pipelines
                    .retain(|key, _| key.fragment_window_height.is_none());
            }
        }
    }

    pub fn lose_context(&mut self) {
        if self.lost {
            return;
        }
        // A retained handler must still answer lost-context queries, but
        // it must not keep the previous object stores or queue upload alive.
        self.lost = true;
        self.pending_error = WebGlError::ContextLostWebgl;
        self.canvas.release_attachments();
        self.canvas.queue = queue::DrawQueue::new(
            self.canvas.device.clone(),
            (*self.canvas.queue).clone(),
        );
        let (width, height) = self.canvas.descriptor.size;
        self.buffers.clear();
        self.buffer_types.clear();
        self.textures.clear();
        self.incomplete_textures.clear();
        self.sampling_views = Default::default();
        self.gather = Default::default();
        self.texture_sampling.clear();
        self.texture_targets.clear();
        self.texture_levels.clear();
        self.framebuffers.clear();
        self.default_framebuffer_buffers = framebuffers::BufferSelection::default();
        self.renderbuffers.clear();
        self.shaders.clear();
        self.programs.clear();
        self.objects.clear();
        self.retired_objects.clear();
        self.extensions.reset();
        self.hints = hints::Hints::default();
        self.pending_syncs.clear();
        self.pending_uploads = false;
        self.finished = false;
        self.readback = None;
        self.feedback = feedback::FeedbackState::default();
        self.queries = queries::QueryState::default();
        self.uniform_locations.clear();
        self.translated_programs.clear();
        self.reset_vertex_arrays();
        self.bound_array_buffer = None;
        self.bound_pixel_unpack_buffer = None;
        self.bound_pixel_pack_buffer = None;
        self.uniform_buffers = uniform_buffers::UniformBuffers::default();
        self.bound_texture_2d_units = [None; MAX_TEXTURE_IMAGE_UNITS];
        self.bound_texture_cube_units = [None; MAX_TEXTURE_IMAGE_UNITS];
        self.bound_texture_3d_units = [None; MAX_TEXTURE_IMAGE_UNITS];
        self.bound_texture_array_units = [None; MAX_TEXTURE_IMAGE_UNITS];
        self.active_texture_unit = 0;
        self.sampler_objects.clear();
        self.bound_samplers.fill(None);
        self.unpack_alignment = 4;
        self.unpack_row_length = 0;
        self.unpack_skip_pixels = 0;
        self.unpack_skip_rows = 0;
        self.unpack_image_height = 0;
        self.unpack_skip_images = 0;
        self.pack_alignment = 4;
        self.pack_layout = readback::PackLayout::default();
        self.unpack_flip_y = false;
        self.unpack_premultiply_alpha = false;
        self.unpack_color_conversion = 0x9244;
        self.color_mask = [true; 4];
        self.bound_framebuffer = None;
        self.read_framebuffer = None;
        self.bound_renderbuffer = None;
        self.current_program = None;
        self.viewport = [0, 0, width as i32, height as i32];
        self.scissor_box = [0, 0, width as i32, height as i32];
        self.clears = Default::default();
        self.clear_color = [0.0; 4];
        self.dither_enabled = true;
        self.line_width = 1.0;
        self.blend = blend::BlendState::default();
        self.cull_enabled = false;
        self.cull_face = Some(wgpu::Face::Back);
        self.front_face = wgpu::FrontFace::Ccw;
        self.scissor_test_enabled = false;
        self.depth = depth::DepthState::default();
        self.stencil = stencil::Stencil::default();
        self.sample_coverage = multisample::SampleCoverage::default();
    }

    pub fn restore_context(&mut self) -> Result<(), WebGlCanvasError> {
        self.lose_context();
        let (width, height) = self.canvas.descriptor.size;
        self.canvas.resize(width, height)?;
        self.lost = false;
        self.pending_error = WebGlError::NoError;
        self.initialize_drawing_buffer();
        Ok(())
    }

    pub(super) fn bound_buffer_for_target(&self, target: BufferTarget) -> Option<WebGlBufferId> {
        match target {
            BufferTarget::ArrayBuffer => self.bound_array_buffer,
            BufferTarget::ElementArrayBuffer => self.vertex_array().element_buffer,
            BufferTarget::PixelUnpackBuffer => self.bound_pixel_unpack_buffer,
            BufferTarget::PixelPackBuffer => self.bound_pixel_pack_buffer,
            BufferTarget::TransformFeedbackBuffer => self.feedback.buffer,
            BufferTarget::UniformBuffer => self.uniform_buffers.generic,
            BufferTarget::CopyReadBuffer => self.feedback.copy_read,
            BufferTarget::CopyWriteBuffer => self.feedback.copy_write,
        }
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
        program.bindings = Default::default();
        program.feedback.install(None);
        program.uniform_block_bytes.clear();
        program.uniform_block_bindings.clear();
        program.sampler_texture_units.clear();
        program.link_status = false;
        program.validate_status = false;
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
            framebuffers::physical_y(self.bound_framebuffer.is_some(), target_height, bottom, top)
                as u32,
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
            framebuffers::physical_y(
                self.bound_framebuffer.is_some(),
                target_height,
                y,
                y + height,
            ) as f32,
            width as f32,
            height as f32,
            self.depth.range[0],
            self.depth.range[1],
        );
        pass.set_scissor_rect(sx, sy, sw, sh);
        true
    }
}
