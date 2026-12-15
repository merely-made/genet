/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::pipeline::{GroupZeroResources, build_render_pipeline};
use super::*;

mod commands;
mod colors;
mod points;
pub(super) use points::PointRaster;

impl WebGlContext {
    pub fn draw_arrays(&mut self, mode: PrimitiveMode, first: u32, count: u32) {
        self.draw_array_instances(mode, first, count, 1);
    }

    fn draw_array_instances(
        &mut self,
        mode: PrimitiveMode,
        first: u32,
        count: u32,
        instances: u32,
    ) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        self.invalidate_draw_images();
        let depth_stencil = match self.draw_depth_stencil(mode) {
            Ok(state) => state,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        if count == 0 || instances == 0 {
            return;
        }
        let Some(program_id) = self.current_program else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(program) = self.programs.get(&program_id) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(reflection) = program.reflection.as_ref().map(Arc::clone) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(translated) = program.translated.as_ref().map(Arc::clone) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let sampler_texture_units = program.sampler_texture_units.clone();
        let uniform_blocks =
            match self.resolve_uniform_blocks(&reflection, &program.uniform_block_bindings) {
                Ok(blocks) => blocks,
                Err(error) => {
                    self.record_error(error);
                    return;
                },
            };

        let Some(end) = first.checked_add(count) else {
            self.record_error(WebGlError::InvalidValue);
            return;
        };
        let point_raster = self.point_raster(mode, &translated, instances == 1);
        let repeat = point_raster.is_some_and(|point| !point.direct);
        if repeat && !self.feedback.discard && end.checked_mul(webgl_essl::lower::points::CORNERS).is_none() {
            self.record_error(WebGlError::OutOfMemory);
            return;
        }
        let max_vertex_index = u64::from(end - 1);
        let (attribute_layouts, resolutions) = match self.resolve_attribute_pipeline_inputs(
            &reflection,
            &program.attribute_locations,
            max_vertex_index,
            instances,
            repeat,
        ) {
            Ok(v) => v,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        if self.current_framebuffer_status() != WebGlFramebufferStatus::Complete {
            self.record_error(WebGlError::InvalidFramebufferOperation);
            return;
        }
        let colors = match self.prepare_draw_colors(&reflection, depth_stencil.is_some()) {
            Ok(colors) => colors,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        let sampler_views = match self.resolve_sampler_views(&reflection, &sampler_texture_units) {
            Ok(views) => views,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        let mut pipeline_key = VertexPipelineKey {
            point_raster,
            color_targets: colors.states.clone(),
            multisample: colors.multisample,
            image_rows: self.bound_framebuffer.is_some(),
            fragment_window_height: (translated.fragment_window.y_bias
                && self.bound_framebuffer.is_none())
            .then_some(self.canvas.descriptor.size.1),
            depth_range: self
                .depth
                .override_key(translated.depth_range.vertex || translated.depth_range.fragment),
            filterable_samplers: sampler_views.iter().map(|view| view.uses_filtering()).collect(),
            topology: mode.topology(),
            strip_index_format: None,
            attribute_layouts,
            depth_stencil: depth_stencil.as_ref().map(|target| target.state.clone()),
            fragment_depth_attached: depth_stencil.as_ref().is_some_and(|target| target.depth),
            unclipped_depth: self.depth.clamp,
            polygon_mode: if self.depth.line {
                wgpu::PolygonMode::Line
            } else {
                wgpu::PolygonMode::Fill
            },
            front_face: self.raster_front_face(),
            cull_face: if self.cull_enabled {
                self.cull_face
            } else {
                None
            },
        };

        let resources = GroupZeroResources {
            samplers: &sampler_views,
            uniform_blocks: &uniform_blocks,
        };
        if let Some(active) = self.feedback.capturing()
            && let Err(error) =
                self.capture_draw_arrays(active, mode, first..end, instances, resources)
        {
            self.record_error(error);
            return;
        }
        if self.feedback.discard {
            return;
        }
        let expanded = if mode.needs_index_expansion() {
            match self.expand_indices(mode, count, (first..end).map(Some)) {
                Ok(Some(input)) => Some(input),
                Ok(None) => return,
                Err(error) => {
                    self.record_error(error);
                    return;
                },
            }
        } else {
            None
        };

        self.configure_points(mode, &mut pipeline_key);
        let needs_pipeline = self.programs.get(&program_id).map_or(true, |program| {
            !program.pipelines.contains_key(&pipeline_key)
        });
        if needs_pipeline {
            let pipeline = match allocation::checked(&self.canvas.device, || {
                build_render_pipeline(&self.canvas.device, &translated, &reflection, &pipeline_key)
            }) {
                Ok(pipeline) => pipeline,
                Err(error) => {
                    self.record_error(error);
                    return;
                },
            };
            let Some(program) = self.programs.get_mut(&program_id) else {
                self.record_error(WebGlError::InvalidOperation);
                return;
            };
            program.cache_render_pipeline(&pipeline_key, pipeline);
        }
        let Some(program) = self.programs.get_mut(&program_id) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(pipeline) = program.pipelines.get(&pipeline_key) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };

        let group_zero = match pipeline
            .group_zero_layout
            .as_ref()
            .map(|layout| {
                program.bindings.group(
                    &self.canvas,
                    layout,
                    &program.uniform_block_bytes,
                    resources,
                    false,
                )
            })
            .transpose()
        {
            Ok(group) => group,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };

        let depth_stencil_attachment = depth_stencil
            .as_ref()
            .map(stencil::DepthStencilDraw::attachment);
        let query = self.queries.for_draw();
        let mut encoder =
            self.canvas
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("webgl-wgpu draw encoder"),
                });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("webgl-wgpu draw pass"),
                color_attachments: &colors.attachments(),
                depth_stencil_attachment,
                timestamp_writes: None,
                occlusion_query_set: query.as_ref().map(queries::OcclusionDraw::query_set),
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline.pipeline);
            if let Some(constant) = colors.blend_constant {
                pass.set_blend_constant(constant);
            }
            if let Some(target) = depth_stencil.as_ref() {
                pass.set_stencil_reference(target.reference);
            }
            if let Some(group) = group_zero.as_ref() {
                pass.set_bind_group(0, group, &[]);
            }
            if (mode != PrimitiveMode::Points && self.cull_enabled && self.cull_face.is_none())
                || !self.apply_draw_state(&mut pass, colors.extent)
            {
                return;
            }
            for (slot, resolution) in resolutions.iter().enumerate() {
                resolution.bind(slot, &mut pass);
            }
            if query.is_some() {
                pass.begin_occlusion_query(0);
            }
            if let Some(input) = &expanded {
                input.draw(&mut pass, instances);
            } else if let Some(points) = point_raster {
                points.draw(&mut pass, first, end, instances);
            } else {
                pass.draw(first..end, 0..instances);
            }
            if query.is_some() {
                pass.end_occlusion_query();
            }
        }
        if let Some(query) = query {
            query.resolve(&mut encoder);
        }
        self.canvas
            .queue
            .raster(encoder.finish(), resolutions, expanded, colors.scratch);
        self.mark_canvas_drawn();
    }

    pub fn draw_elements(
        &mut self,
        mode: PrimitiveMode,
        count: u32,
        index_type: IndexType,
        offset: u64,
    ) {
        self.draw_element_instances(mode, count, index_type, offset, 1);
    }

    fn draw_element_instances(
        &mut self,
        mode: PrimitiveMode,
        count: u32,
        index_type: IndexType,
        offset: u64,
        instances: u32,
    ) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if self.feedback.capturing().is_some() {
            self.record_error(WebGlError::InvalidOperation);
            return;
        }
        self.invalidate_draw_images();
        let depth_stencil = match self.draw_depth_stencil(mode) {
            Ok(state) => state,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        if count == 0 || instances == 0 {
            return;
        }
        let Some(program_id) = self.current_program else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(program) = self.programs.get(&program_id) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(reflection) = program.reflection.as_ref().map(Arc::clone) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(translated) = program.translated.as_ref().map(Arc::clone) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let sampler_texture_units = program.sampler_texture_units.clone();
        let uniform_blocks =
            match self.resolve_uniform_blocks(&reflection, &program.uniform_block_bindings) {
                Ok(blocks) => blocks,
                Err(error) => {
                    self.record_error(error);
                    return;
                },
            };
        let point_raster = self.point_raster(mode, &translated, false);
        let repeat = point_raster.is_some() && !self.feedback.discard;
        let index_input = match self.resolve_indexed_input(mode, index_type, count, offset, repeat) {
            Ok(Some(input)) => input,
            Ok(None) => return,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        let (attribute_layouts, resolutions) = match self.resolve_attribute_pipeline_inputs(
            &reflection,
            &program.attribute_locations,
            index_input.max_vertex,
            instances,
            repeat,
        ) {
            Ok(inputs) => inputs,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        let topology = mode.topology();
        if self.current_framebuffer_status() != WebGlFramebufferStatus::Complete {
            self.record_error(WebGlError::InvalidFramebufferOperation);
            return;
        }
        let colors = match self.prepare_draw_colors(&reflection, depth_stencil.is_some()) {
            Ok(colors) => colors,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        let sampler_views = match self.resolve_sampler_views(&reflection, &sampler_texture_units) {
            Ok(views) => views,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        let mut pipeline_key = VertexPipelineKey {
            point_raster,
            color_targets: colors.states.clone(),
            multisample: colors.multisample,
            image_rows: self.bound_framebuffer.is_some(),
            fragment_window_height: (translated.fragment_window.y_bias
                && self.bound_framebuffer.is_none())
            .then_some(self.canvas.descriptor.size.1),
            depth_range: self
                .depth
                .override_key(translated.depth_range.vertex || translated.depth_range.fragment),
            filterable_samplers: sampler_views.iter().map(|view| view.uses_filtering()).collect(),
            topology,
            strip_index_format: matches!(
                mode,
                PrimitiveMode::LineStrip | PrimitiveMode::TriangleStrip
            )
            .then_some(index_input.format),
            attribute_layouts,
            depth_stencil: depth_stencil.as_ref().map(|target| target.state.clone()),
            fragment_depth_attached: depth_stencil.as_ref().is_some_and(|target| target.depth),
            unclipped_depth: self.depth.clamp,
            polygon_mode: if self.depth.line {
                wgpu::PolygonMode::Line
            } else {
                wgpu::PolygonMode::Fill
            },
            front_face: self.raster_front_face(),
            cull_face: if self.cull_enabled {
                self.cull_face
            } else {
                None
            },
        };

        if self.feedback.discard {
            return;
        }

        self.configure_points(mode, &mut pipeline_key);
        let needs_pipeline = self.programs.get(&program_id).map_or(true, |program| {
            !program.pipelines.contains_key(&pipeline_key)
        });
        if needs_pipeline {
            let pipeline = match allocation::checked(&self.canvas.device, || {
                build_render_pipeline(&self.canvas.device, &translated, &reflection, &pipeline_key)
            }) {
                Ok(pipeline) => pipeline,
                Err(error) => {
                    self.record_error(error);
                    return;
                },
            };
            let Some(program) = self.programs.get_mut(&program_id) else {
                self.record_error(WebGlError::InvalidOperation);
                return;
            };
            program.cache_render_pipeline(&pipeline_key, pipeline);
        }
        let Some(program) = self.programs.get_mut(&program_id) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(pipeline) = program.pipelines.get(&pipeline_key) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };

        let group_zero = match pipeline
            .group_zero_layout
            .as_ref()
            .map(|layout| {
                program.bindings.group(
                    &self.canvas,
                    layout,
                    &program.uniform_block_bytes,
                    GroupZeroResources {
                        samplers: &sampler_views,
                        uniform_blocks: &uniform_blocks,
                    },
                    false,
                )
            })
            .transpose()
        {
            Ok(group) => group,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };

        let depth_stencil_attachment = depth_stencil
            .as_ref()
            .map(stencil::DepthStencilDraw::attachment);
        let query = self.queries.for_draw();
        let mut encoder =
            self.canvas
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("webgl-wgpu indexed draw encoder"),
                });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("webgl-wgpu indexed draw pass"),
                color_attachments: &colors.attachments(),
                depth_stencil_attachment,
                timestamp_writes: None,
                occlusion_query_set: query.as_ref().map(queries::OcclusionDraw::query_set),
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline.pipeline);
            if let Some(constant) = colors.blend_constant {
                pass.set_blend_constant(constant);
            }
            if let Some(target) = depth_stencil.as_ref() {
                pass.set_stencil_reference(target.reference);
            }
            if let Some(group) = group_zero.as_ref() {
                pass.set_bind_group(0, group, &[]);
            }
            if (mode != PrimitiveMode::Points && self.cull_enabled && self.cull_face.is_none())
                || !self.apply_draw_state(&mut pass, colors.extent)
            {
                return;
            }
            for (slot, resolution) in resolutions.iter().enumerate() {
                resolution.bind(slot, &mut pass);
            }
            if query.is_some() {
                pass.begin_occlusion_query(0);
            }
            index_input.draw(&mut pass, instances);
            if query.is_some() {
                pass.end_occlusion_query();
            }
        }
        if let Some(query) = query {
            query.resolve(&mut encoder);
        }
        self.canvas.queue.raster(
            encoder.finish(),
            resolutions,
            Some(index_input),
            colors.scratch,
        );
        self.mark_canvas_drawn();
    }
}

impl PrimitiveMode {
    fn topology(self) -> wgpu::PrimitiveTopology {
        match self {
            Self::Points => wgpu::PrimitiveTopology::PointList,
            Self::Lines | Self::LineLoop => wgpu::PrimitiveTopology::LineList,
            Self::LineStrip => wgpu::PrimitiveTopology::LineStrip,
            Self::Triangles | Self::TriangleFan => wgpu::PrimitiveTopology::TriangleList,
            Self::TriangleStrip => wgpu::PrimitiveTopology::TriangleStrip,
        }
    }
}
