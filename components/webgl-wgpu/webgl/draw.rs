/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::pipeline::{build_group_zero_bind_group, build_render_pipeline};
use super::*;
use webgl_api::{Command, Reply};

impl WebGlContext {
    pub(super) fn execute_draw_command(&mut self, command: Command) -> Result<Reply, WebGlError> {
        use Command::*;
        let reply = match command {
            DrawArrays { mode, first, count } => {
                let mode = primitive(mode)?;
                if first < 0 || count < 0 {
                    return Err(WebGlError::InvalidValue);
                }
                self.draw_arrays(mode, first as u32, count as u32);
                Reply::None
            },
            DrawArraysInstanced {
                mode,
                first,
                count,
                instances,
            } => {
                let mode = primitive(mode)?;
                if first < 0 || count < 0 || instances < 0 {
                    return Err(WebGlError::InvalidValue);
                }
                self.draw_array_instances(mode, first as u32, count as u32, instances as u32);
                Reply::None
            },
            DrawElements {
                mode,
                count,
                ty,
                offset,
            } => {
                let mode = primitive(mode)?;
                let index_type = match ty {
                    0x1401 => IndexType::UnsignedByte,
                    0x1403 => IndexType::UnsignedShort,
                    0x1405 if self.profile == Profile::WebGl2 => IndexType::UnsignedInt,
                    _ => return Err(WebGlError::InvalidEnum),
                };
                if count < 0 || offset < 0 {
                    return Err(WebGlError::InvalidValue);
                }
                self.draw_elements(mode, count as u32, index_type, offset as u64);
                Reply::None
            },
            _ => unreachable!("only this command family reaches the dispatcher"),
        };
        Ok(reply)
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
        let Some((view, target_format, extent, depth_slice)) = self.current_color_target_view()
        else {
            self.record_error(WebGlError::InvalidFramebufferOperation);
            return;
        };
        let integer_color = match compatible_fragment_output(&reflection, target_format) {
            Ok(integer) => integer,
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
            color_write_mask: color_mask_bits(self.color_mask),
            blend: (self.blend_enabled && !integer_color).then_some(self.blend),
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
        if let Some(active) = self.feedback.capturing()
            && let Err(error) = self.capture_draw_arrays(
                active,
                mode,
                first..end,
                instances,
                &uniform_block_bytes,
                &sampler_views,
            )
        {
            self.record_error(error);
            return;
        }
        if self.feedback.discard {
            return;
        }

        let needs_pipeline = self.programs.get(&program_id).map_or(true, |program| {
            !program.pipelines.contains_key(&pipeline_key)
        });
        if needs_pipeline {
            let pipeline = build_render_pipeline(
                &self.canvas.device,
                target_format,
                &translated,
                &reflection,
                &pipeline_key,
            );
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
                if uniform_block_bytes.is_empty() {
                    None
                } else {
                    Some(uniform_block_bytes.as_slice())
                },
                &sampler_views,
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
                    label: Some("webgl-wgpu draw encoder"),
                });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("webgl-wgpu draw pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment,
                timestamp_writes: None,
                occlusion_query_set: query.as_ref().map(queries::OcclusionDraw::query_set),
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline.pipeline);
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
            pass.draw(first..end, 0..instances);
            if query.is_some() {
                pass.end_occlusion_query();
            }
        }
        if let Some(query) = query {
            query.resolve(&mut encoder);
        }
        self.canvas.queue.submit([encoder.finish()]);
        if self.bound_framebuffer.is_none() {
            self.canvas.output.damage =
                Some([0, 0, self.canvas.output.size.0, self.canvas.output.size.1]);
        }
    }

    pub fn draw_elements(
        &mut self,
        mode: PrimitiveMode,
        count: u32,
        index_type: IndexType,
        offset: u64,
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
        if count == 0 {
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
            1,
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
        let Some((view, target_format, extent, depth_slice)) = self.current_color_target_view()
        else {
            self.record_error(WebGlError::InvalidFramebufferOperation);
            return;
        };
        let integer_color = match compatible_fragment_output(&reflection, target_format) {
            Ok(integer) => integer,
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
            color_write_mask: color_mask_bits(self.color_mask),
            blend: (self.blend_enabled && !integer_color).then_some(self.blend),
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
            let pipeline = build_render_pipeline(
                &self.canvas.device,
                target_format,
                &translated,
                &reflection,
                &pipeline_key,
            );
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
                if uniform_block_bytes.is_empty() {
                    None
                } else {
                    Some(uniform_block_bytes.as_slice())
                },
                &sampler_views,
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
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment,
                timestamp_writes: None,
                occlusion_query_set: query.as_ref().map(queries::OcclusionDraw::query_set),
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline.pipeline);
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
            index_input.draw(&mut pass);
            if query.is_some() {
                pass.end_occlusion_query();
            }
        }
        if let Some(query) = query {
            query.resolve(&mut encoder);
        }
        self.canvas.queue.submit([encoder.finish()]);
        if self.bound_framebuffer.is_none() {
            self.canvas.output.damage =
                Some([0, 0, self.canvas.output.size.0, self.canvas.output.size.1]);
        }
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

fn primitive(mode: u32) -> Result<PrimitiveMode, WebGlError> {
    match mode {
        0x0000 => Ok(PrimitiveMode::Points),
        0x0001 => Ok(PrimitiveMode::Lines),
        0x0003 => Ok(PrimitiveMode::LineStrip),
        0x0004 => Ok(PrimitiveMode::Triangles),
        0x0005 => Ok(PrimitiveMode::TriangleStrip),
        _ => Err(WebGlError::InvalidEnum),
    }
}

impl PrimitiveMode {
    fn topology(self) -> wgpu::PrimitiveTopology {
        match self {
            Self::Points => wgpu::PrimitiveTopology::PointList,
            Self::Lines => wgpu::PrimitiveTopology::LineList,
            Self::LineStrip => wgpu::PrimitiveTopology::LineStrip,
            Self::Triangles => wgpu::PrimitiveTopology::TriangleList,
            Self::TriangleStrip => wgpu::PrimitiveTopology::TriangleStrip,
        }
    }
}
