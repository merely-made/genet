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

        let Some(end) = first.checked_add(count) else {
            self.record_error(WebGlError::InvalidValue);
            return;
        };
        let max_vertex_index = u64::from(end - 1);
        let (attribute_layouts, resolutions) = match self.resolve_attribute_pipeline_inputs(
            &reflection,
            &program.attribute_locations,
            max_vertex_index,
        ) {
            Ok(v) => v,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        let topology = match mode {
            PrimitiveMode::Triangles => wgpu::PrimitiveTopology::TriangleList,
        };
        if topology != wgpu::PrimitiveTopology::TriangleList {
            self.record_error(WebGlError::InvalidEnum);
            return;
        }
        if self.current_framebuffer_status() != WebGlFramebufferStatus::Complete {
            self.record_error(WebGlError::InvalidFramebufferOperation);
            return;
        }
        let Some((view, target_format, extent)) = self.current_color_target_view() else {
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
            attribute_layouts: attribute_layouts.clone(),
            depth_stencil: depth_stencil.as_ref().map(|target| target.state.clone()),
            color_write_mask: color_mask_bits(self.color_mask),
            blend: (self.blend_enabled && !integer_color).then_some(self.blend),
            front_face: self.front_face,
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
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment,
                timestamp_writes: None,
                occlusion_query_set: None,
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
            pass.draw(first..end, 0..1);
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
        let index_input = match self.resolve_indexed_input(index_type, count, offset) {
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
        ) {
            Ok(inputs) => inputs,
            Err(error) => {
                self.record_error(error);
                return;
            },
        };
        let topology = match mode {
            PrimitiveMode::Triangles => wgpu::PrimitiveTopology::TriangleList,
        };
        if topology != wgpu::PrimitiveTopology::TriangleList {
            self.record_error(WebGlError::InvalidEnum);
            return;
        }
        if self.current_framebuffer_status() != WebGlFramebufferStatus::Complete {
            self.record_error(WebGlError::InvalidFramebufferOperation);
            return;
        }
        let Some((view, target_format, extent)) = self.current_color_target_view() else {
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
            attribute_layouts: attribute_layouts.clone(),
            depth_stencil: depth_stencil.as_ref().map(|target| target.state.clone()),
            color_write_mask: color_mask_bits(self.color_mask),
            blend: (self.blend_enabled && !integer_color).then_some(self.blend),
            front_face: self.front_face,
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
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment,
                timestamp_writes: None,
                occlusion_query_set: None,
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
            index_input.draw(&mut pass);
        }
        self.canvas.queue.submit([encoder.finish()]);
        if self.bound_framebuffer.is_none() {
            self.canvas.output.damage =
                Some([0, 0, self.canvas.output.size.0, self.canvas.output.size.1]);
        }
    }

    /// A sampler always gets a complete bind-group entry. An unbound or
    /// uninitialized GL texture samples opaque black.
    fn resolve_sampler_views(
        &mut self,
        reflection: &ProgramReflection,
        sampler_texture_units: &[Option<u32>],
    ) -> Result<Vec<(u32, u32, wgpu::TextureView)>, WebGlError> {
        let mut views = Vec::with_capacity(reflection.samplers.len());
        for (index, sampler) in reflection.samplers.iter().enumerate() {
            let unit = sampler_texture_units
                .get(index)
                .copied()
                .flatten()
                .ok_or(WebGlError::InvalidOperation)? as usize;
            let (kind, slots) = match sampler.kind {
                crate::shader::UniformKind::Sampler2D => {
                    (TextureKind::Texture2D, &self.bound_texture_2d_units)
                },
                crate::shader::UniformKind::SamplerCube => {
                    (TextureKind::TextureCube, &self.bound_texture_cube_units)
                },
                _ => return Err(WebGlError::InvalidOperation),
            };
            let id = slots.get(unit).ok_or(WebGlError::InvalidOperation)?;
            let texture = id.and_then(|id| self.textures.get(&id));
            if texture.is_some_and(|texture| texture.kind != kind) {
                return Err(WebGlError::InvalidOperation);
            }
            let view = match texture.and_then(|texture| texture.gpu.as_ref()) {
                Some(gpu) => {
                    match gpu
                        .texture
                        .format()
                        .sample_type(None, Some(self.canvas.device.features()))
                    {
                        Some(wgpu::TextureSampleType::Float { .. }) => gpu.view.clone(),
                        _ => return Err(WebGlError::InvalidOperation),
                    }
                },
                None => self
                    .incomplete_textures
                    .entry(kind)
                    .or_insert_with(|| {
                        incomplete_texture(&self.canvas.device, &self.canvas.queue, kind)
                    })
                    .clone(),
            };
            views.push((sampler.image_binding, sampler.sampler_binding, view));
        }
        Ok(views)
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

fn incomplete_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    kind: TextureKind,
) -> wgpu::TextureView {
    let layers = if kind == TextureKind::TextureCube {
        6
    } else {
        1
    };
    let size = wgpu::Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: layers,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("WebGL incomplete texture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        &[0, 0, 0, 255].repeat(layers as usize),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        size,
    );
    let dimension = if kind == TextureKind::TextureCube {
        wgpu::TextureViewDimension::Cube
    } else {
        wgpu::TextureViewDimension::D2
    };
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(dimension),
        ..Default::default()
    })
}

fn primitive(mode: u32) -> Result<PrimitiveMode, WebGlError> {
    match mode {
        0x0004 => Ok(PrimitiveMode::Triangles),
        _ => Err(WebGlError::InvalidEnum),
    }
}
