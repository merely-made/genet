/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::pipeline::{GroupZeroResources, build_group_zero_bind_group, build_render_pipeline};
use super::*;

mod commands;

impl WebGlContext {
    fn draw_color_mask(&self, color: Option<&framebuffers::ColorTarget>) -> u8 {
        let mut mask = self.color_mask;
        if color.is_some_and(|target| target.implicit_alpha) {
            mask[3] = false;
        }
        color_mask_bits(mask)
    }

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
        let depth_stencil = match self.draw_depth_stencil() {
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
        let Some(reflection) = program.reflection.clone() else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(translated) = program.translated.clone() else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let uniform_block_bytes = program.uniform_block_bytes.clone();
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
        let max_vertex_index = u64::from(end - 1);
        let (attribute_layouts, resolutions) = match self.resolve_attribute_pipeline_inputs(
            &reflection,
            &program.attribute_locations,
            max_vertex_index,
            instances,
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
        let color = self.current_color_target_view();
        let Some(extent) = color
            .as_ref()
            .map(|target| target.size)
            .or_else(|| depth_stencil.as_ref().map(|target| target.size))
        else {
            self.record_error(WebGlError::InvalidFramebufferOperation);
            return;
        };
        let target_format = color.as_ref().map(|target| target.format);
        let integer_color = match target_format.map_or(Ok(false), |format| {
            compatible_fragment_output(&reflection, format)
        }) {
            Ok(integer) => integer,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        let blend = match self.draw_blend(target_format, integer_color) {
            Ok(blend) => blend,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        let pipeline_key = VertexPipelineKey {
            target_format,
            image_rows: self.bound_framebuffer.is_some(),
            topology: mode.topology(),
            strip_index_format: None,
            attribute_layouts: attribute_layouts.clone(),
            depth_stencil: depth_stencil.as_ref().map(|target| target.state.clone()),
            fragment_depth_attached: depth_stencil.as_ref().is_some_and(|target| target.depth),
            color_write_mask: self.draw_color_mask(color.as_ref()),
            blend: blend.map(|blend| blend.state),
            front_face: self.raster_front_face(),
            cull_face: if self.cull_enabled {
                self.cull_face
            } else {
                None
            },
        };

        let sampler_views = match self.resolve_sampler_views(&reflection, &sampler_texture_units) {
            Ok(v) => v,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        let resources = GroupZeroResources {
            default_uniforms: &uniform_block_bytes,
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

        let needs_pipeline = self.programs.get(&program_id).map_or(true, |program| {
            !program.pipelines.contains_key(&pipeline_key)
        });
        if needs_pipeline {
            let pipeline =
                build_render_pipeline(&self.canvas.device, &translated, &reflection, &pipeline_key);
            let Some(program) = self.programs.get_mut(&program_id) else {
                self.record_error(WebGlError::InvalidOperation);
                return;
            };
            program.pipelines.insert(pipeline_key.clone(), pipeline);
        }
        let Some(program) = self.programs.get(&program_id) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(pipeline) = program.pipelines.get(&pipeline_key) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };

        let group_zero = pipeline.group_zero_layout.as_ref().map(|layout| {
            build_group_zero_bind_group(&self.canvas.device, layout, resources, false)
        });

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
                color_attachments: &[color.as_ref().map(framebuffers::ColorTarget::load)],
                depth_stencil_attachment,
                timestamp_writes: None,
                occlusion_query_set: query.as_ref().map(queries::OcclusionDraw::query_set),
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline.pipeline);
            if let Some(constant) = blend.and_then(|blend| blend.constant) {
                pass.set_blend_constant(constant);
            }
            if let Some(target) = depth_stencil.as_ref() {
                pass.set_stencil_reference(target.reference);
            }
            if let Some(group) = group_zero.as_ref() {
                pass.set_bind_group(0, &group.bind_group, &[]);
            }
            if (self.cull_enabled && self.cull_face.is_none())
                || !self.apply_draw_state(&mut pass, extent)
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
        self.canvas.queue.submit([encoder.finish()]);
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
        let depth_stencil = match self.draw_depth_stencil() {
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
        let Some(reflection) = program.reflection.clone() else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(translated) = program.translated.clone() else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let uniform_block_bytes = program.uniform_block_bytes.clone();
        let sampler_texture_units = program.sampler_texture_units.clone();
        let uniform_blocks =
            match self.resolve_uniform_blocks(&reflection, &program.uniform_block_bindings) {
                Ok(blocks) => blocks,
                Err(error) => {
                    self.record_error(error);
                    return;
                },
            };
        let index_input = match self.resolve_indexed_input(mode, index_type, count, offset) {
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
        let color = self.current_color_target_view();
        let Some(extent) = color
            .as_ref()
            .map(|target| target.size)
            .or_else(|| depth_stencil.as_ref().map(|target| target.size))
        else {
            self.record_error(WebGlError::InvalidFramebufferOperation);
            return;
        };
        let target_format = color.as_ref().map(|target| target.format);
        let integer_color = match target_format.map_or(Ok(false), |format| {
            compatible_fragment_output(&reflection, format)
        }) {
            Ok(integer) => integer,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        let blend = match self.draw_blend(target_format, integer_color) {
            Ok(blend) => blend,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        let pipeline_key = VertexPipelineKey {
            target_format,
            image_rows: self.bound_framebuffer.is_some(),
            topology,
            strip_index_format: matches!(
                mode,
                PrimitiveMode::LineStrip | PrimitiveMode::TriangleStrip
            )
            .then_some(index_input.format),
            attribute_layouts: attribute_layouts.clone(),
            depth_stencil: depth_stencil.as_ref().map(|target| target.state.clone()),
            fragment_depth_attached: depth_stencil.as_ref().is_some_and(|target| target.depth),
            color_write_mask: self.draw_color_mask(color.as_ref()),
            blend: blend.map(|blend| blend.state),
            front_face: self.raster_front_face(),
            cull_face: if self.cull_enabled {
                self.cull_face
            } else {
                None
            },
        };

        let sampler_views = match self.resolve_sampler_views(&reflection, &sampler_texture_units) {
            Ok(v) => v,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };

        if self.feedback.discard {
            return;
        }

        let needs_pipeline = self.programs.get(&program_id).map_or(true, |program| {
            !program.pipelines.contains_key(&pipeline_key)
        });
        if needs_pipeline {
            let pipeline =
                build_render_pipeline(&self.canvas.device, &translated, &reflection, &pipeline_key);
            let Some(program) = self.programs.get_mut(&program_id) else {
                self.record_error(WebGlError::InvalidOperation);
                return;
            };
            program.pipelines.insert(pipeline_key.clone(), pipeline);
        }
        let Some(program) = self.programs.get(&program_id) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(pipeline) = program.pipelines.get(&pipeline_key) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };

        let group_zero = pipeline.group_zero_layout.as_ref().map(|layout| {
            build_group_zero_bind_group(
                &self.canvas.device,
                layout,
                GroupZeroResources {
                    default_uniforms: &uniform_block_bytes,
                    samplers: &sampler_views,
                    uniform_blocks: &uniform_blocks,
                },
                false,
            )
        });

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
                color_attachments: &[color.as_ref().map(framebuffers::ColorTarget::load)],
                depth_stencil_attachment,
                timestamp_writes: None,
                occlusion_query_set: query.as_ref().map(queries::OcclusionDraw::query_set),
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline.pipeline);
            if let Some(constant) = blend.and_then(|blend| blend.constant) {
                pass.set_blend_constant(constant);
            }
            if let Some(target) = depth_stencil.as_ref() {
                pass.set_stencil_reference(target.reference);
            }
            if let Some(group) = group_zero.as_ref() {
                pass.set_bind_group(0, &group.bind_group, &[]);
            }
            if (self.cull_enabled && self.cull_face.is_none())
                || !self.apply_draw_state(&mut pass, extent)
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
        self.canvas.queue.submit([encoder.finish()]);
        self.mark_canvas_drawn();
    }
}

fn compatible_fragment_output(
    reflection: &ProgramReflection,
    format: wgpu::TextureFormat,
) -> Result<bool, WebGlError> {
    use webgl_essl::ast::TypeKind as T;
    let output = reflection
        .fragment_outputs
        .iter()
        .find(|output| output.location == 0)
        .map(|output| output.kind);
    let signed = matches!(output, Some(T::Int | T::Ivec2 | T::Ivec3 | T::Ivec4));
    let unsigned = matches!(output, Some(T::Uint | T::Uvec2 | T::Uvec3 | T::Uvec4));
    match format.sample_type(None, None) {
        Some(wgpu::TextureSampleType::Sint) if signed => Ok(true),
        Some(wgpu::TextureSampleType::Uint) if unsigned => Ok(true),
        Some(wgpu::TextureSampleType::Float { .. }) if !signed && !unsigned => Ok(false),
        _ => Err(WebGlError::InvalidOperation),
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
