/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::samplers::{SamplerView, integer_class, sample_type, view_dimension};
use super::uniform_buffers::UniformBlockResource;
use super::*;
use webgl_essl::ast::SamplerClass;

pub(super) fn f32_slice_to_bytes(values: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(values.len() * 4);
    for value in values {
        bytes.extend_from_slice(&value.to_ne_bytes());
    }
    bytes
}

pub(super) fn u16_slice_to_bytes(values: &[u16]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(values.len() * 2);
    for value in values {
        bytes.extend_from_slice(&value.to_ne_bytes());
    }
    bytes
}

pub(super) fn vertex_format(kind: VertexAttributeKind) -> wgpu::VertexFormat {
    match kind {
        VertexAttributeKind::Float32 => wgpu::VertexFormat::Float32,
        VertexAttributeKind::Float32x2 => wgpu::VertexFormat::Float32x2,
        VertexAttributeKind::Float32x3 => wgpu::VertexFormat::Float32x3,
        VertexAttributeKind::Float32x4 => wgpu::VertexFormat::Float32x4,
        VertexAttributeKind::Sint32 => wgpu::VertexFormat::Sint32,
        VertexAttributeKind::Sint32x2 => wgpu::VertexFormat::Sint32x2,
        VertexAttributeKind::Sint32x3 => wgpu::VertexFormat::Sint32x3,
        VertexAttributeKind::Sint32x4 => wgpu::VertexFormat::Sint32x4,
        VertexAttributeKind::Uint32 => wgpu::VertexFormat::Uint32,
        VertexAttributeKind::Uint32x2 => wgpu::VertexFormat::Uint32x2,
        VertexAttributeKind::Uint32x3 => wgpu::VertexFormat::Uint32x3,
        VertexAttributeKind::Uint32x4 => wgpu::VertexFormat::Uint32x4,
    }
}

pub(super) fn vertex_stride(kind: VertexAttributeKind) -> u64 {
    vertex_format(kind).size()
}

impl ProgramObject {
    pub(super) fn cache_render_pipeline(
        &mut self,
        key: &VertexPipelineKey,
        pipeline: PipelineObject,
    ) {
        // A page may change depth range every draw. Retain only the current
        // specialization, while sharing its ordinary format/state variants.
        if let Some(points) = key.point_raster {
            self.pipelines.retain(|old, _| old.point_raster.is_none_or(|p| p.viewport == points.viewport));
        }
        if key.depth_range.is_some() {
            self.pipelines
                .retain(|old, _| old.depth_range == key.depth_range);
        }
        // Keep unbiased pipelines, but only one page-selected bias per program.
        if let Some(state) = key.depth_stencil.as_ref().filter(|state| state.bias.is_enabled()) {
            self.pipelines.retain(|old, _| {
                old.depth_stencil.as_ref().is_none_or(|old| {
                    !old.bias.is_enabled() || old.bias == state.bias
                })
            });
        }
        self.pipelines.insert(key.clone(), pipeline);
    }
}

pub(super) fn build_render_pipeline(
    device: &wgpu::Device,
    translated: &TranslatedProgram,
    reflection: &ProgramReflection,
    pipeline_key: &VertexPipelineKey,
) -> PipelineObject {
    let vertex_buffer_layouts: Vec<_> = pipeline_key
        .attribute_layouts
        .iter()
        .map(|layout| {
            Some(wgpu::VertexBufferLayout {
                array_stride: layout.stride,
                step_mode: if layout.per_instance {
                    wgpu::VertexStepMode::Instance
                } else {
                    wgpu::VertexStepMode::Vertex
                },
                attributes: &layout.attributes,
            })
        })
        .collect();

    let vertex_source = if pipeline_key.image_rows {
        &translated.image_vertex_wgsl
    } else {
        &translated.vertex_wgsl
    };
    let vertex_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("webgl-wgpu vertex shader"),
        source: wgpu::ShaderSource::Wgsl(vertex_source.as_str().into()),
    });
    // Keep GLSL depth reads and writes, but omit the pipeline export in a
    // pass with no active depth attachment (including stencil-only passes).
    let fragment_source = if pipeline_key.fragment_depth_attached {
        translated.fragment_wgsl.as_str()
    } else {
        translated
            .fragment_without_depth_wgsl
            .as_deref()
            .unwrap_or(&translated.fragment_wgsl)
    };
    let fragment_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("webgl-wgpu fragment shader"),
        source: wgpu::ShaderSource::Wgsl(fragment_source.into()),
    });

    let group_zero_layout = (reflection.uniform_block_size > 0
        || !reflection.samplers.is_empty()
        || !reflection.uniform_blocks.is_empty())
    .then(|| {
        program_binding_layout(
            device,
            reflection,
            wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            &pipeline_key.filterable_samplers,
        )
    });
    let bind_group_layouts: Vec<Option<&wgpu::BindGroupLayout>> = group_zero_layout
        .as_ref()
        .map(|l| vec![Some(l)])
        .unwrap_or_default();
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("webgl-wgpu pipeline layout"),
        bind_group_layouts: &bind_group_layouts,
        immediate_size: 0,
    });
    let mut fragment_constants = Vec::new();
    if translated.fragment_window.y_scale {
        let y_scale = if pipeline_key.image_rows { 1.0 } else { -1.0 };
        fragment_constants.push((webgl_essl::FragmentWindow::Y_SCALE_KEY, y_scale));
    }
    if translated.fragment_window.y_bias {
        let y_bias = f64::from(pipeline_key.fragment_window_height.unwrap_or(0));
        fragment_constants.push((webgl_essl::FragmentWindow::Y_BIAS_KEY, y_bias));
    }
    let depth_constants = pipeline_key
        .depth_range
        .map(|range| webgl_essl::DepthRangeOverrides::constants(range.map(f32::from_bits)));
    if translated.depth_range.fragment {
        fragment_constants.extend(depth_constants.expect("fragment depth range specialization"));
    }
    let mut vertex_constants = Vec::new();
    if translated.depth_range.vertex {
        vertex_constants.extend(depth_constants.expect("vertex depth range specialization"));
    }
    if let Some(points) = pipeline_key.point_raster {
        vertex_constants.extend(webgl_essl::lower::points::constants(
            points.viewport, points.direct, device.limits().max_texture_dimension_2d,
        ));
    }
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("webgl-wgpu render pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &vertex_shader,
            entry_point: Some("main"),
            buffers: &vertex_buffer_layouts,
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &vertex_constants,
                ..Default::default()
            },
        },
        fragment: Some(wgpu::FragmentState {
            module: &fragment_shader,
            entry_point: Some("main"),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &fragment_constants,
                ..Default::default()
            },
            targets: &pipeline_key.color_targets,
        }),
        primitive: wgpu::PrimitiveState {
            topology: pipeline_key.topology,
            strip_index_format: pipeline_key.strip_index_format,
            front_face: pipeline_key.front_face,
            cull_mode: pipeline_key.cull_face,
            polygon_mode: pipeline_key.polygon_mode,
            unclipped_depth: pipeline_key.unclipped_depth,
            ..Default::default()
        },
        depth_stencil: pipeline_key.depth_stencil.clone(),
        multisample: pipeline_key.multisample,
        multiview_mask: None,
        cache: None,
    });
    PipelineObject {
        pipeline,
        group_zero_layout,
    }
}

pub(super) fn program_binding_layout(
    device: &wgpu::Device,
    reflection: &ProgramReflection,
    visibility: wgpu::ShaderStages,
    filterable_samplers: &[bool],
) -> wgpu::BindGroupLayout {
    // Group zero is part of the linked ESSL interface and is shared by both
    // raster stages and the separate vertex-capture compute entry point.
    debug_assert_eq!(reflection.samplers.len(), filterable_samplers.len());
    let mut entries = Vec::new();
    if reflection.uniform_block_size > 0 {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    let mut integer_table = false;
    for (sampler, &filterable_float) in reflection.samplers.iter().zip(filterable_samplers) {
        let [vertex, fragment] = sampler.stages;
        let mut stages = wgpu::ShaderStages::empty();
        stages.set(
            wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::COMPUTE,
            vertex,
        );
        stages.set(wgpu::ShaderStages::FRAGMENT, fragment);
        let stages = stages & visibility;
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: sampler.image_binding,
            visibility: stages,
            ty: wgpu::BindingType::Texture {
                sample_type: sample_type(sampler.kind.class, filterable_float),
                view_dimension: view_dimension(sampler.kind),
                multisampled: false,
            },
            count: None,
        });
        let integer = integer_class(sampler.kind.class);
        if integer && integer_table {
            continue;
        }
        integer_table |= integer;
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: sampler.sampler_binding,
            visibility: if integer { visibility } else { stages },
            ty: if integer {
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                }
            } else {
                wgpu::BindingType::Sampler(if sampler.kind.class == SamplerClass::Depth {
                    wgpu::SamplerBindingType::Comparison
                } else if filterable_float {
                    wgpu::SamplerBindingType::Filtering
                } else {
                    wgpu::SamplerBindingType::NonFiltering
                })
            },
            count: None,
        });
    }
    if let Some(table) = &reflection.mip_sizes {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: table.binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    for block in &reflection.uniform_blocks {
        let stages = if visibility == wgpu::ShaderStages::COMPUTE {
            block.referenced_by_vertex.then_some(visibility)
        } else {
            let mut stages = wgpu::ShaderStages::empty();
            stages.set(wgpu::ShaderStages::VERTEX, block.referenced_by_vertex);
            stages.set(wgpu::ShaderStages::FRAGMENT, block.referenced_by_fragment);
            Some(stages & visibility)
        };
        if let Some(stages) = stages {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: block.shader_binding,
                visibility: stages,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: std::num::NonZeroU64::new(u64::from(block.byte_size)),
                },
                count: None,
            });
        }
    }
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("WebGL program resource layout"),
        entries: &entries,
    })
}

#[derive(Clone, Copy)]
pub(super) struct GroupZeroResources<'a> {
    pub(super) samplers: &'a [SamplerView],
    pub(super) uniform_blocks: &'a [UniformBlockResource],
}

// Sizes and binding numbers are fixed until relink. Queue writes precede the
// next submission, so capture and raster can share one copy of each block.
struct Uniform {
    buffer: allocation::Buffer,
    uploaded: Vec<u8>,
}

impl Uniform {
    fn new(canvas: &WebGlCanvas, bytes: &[u8]) -> Result<Self, WebGlError> {
        let buffer = allocation::buffer(
            &canvas.device,
            "WebGL program uniform",
            bytes.len() as u64,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        )?;
        let mut result = Self {
            buffer,
            uploaded: Vec::new(),
        };
        result.update(canvas, bytes)?;
        Ok(result)
    }

    fn update(&mut self, canvas: &WebGlCanvas, bytes: &[u8]) -> Result<(), WebGlError> {
        if self.uploaded != bytes {
            canvas.queue.uniform(&self.buffer, bytes)?;
            self.uploaded.clear();
            self.uploaded.extend_from_slice(bytes);
        }
        Ok(())
    }
}

enum SamplerCompanion {
    Native(wgpu::Sampler),
    Integer,
}

#[derive(Default)]
pub(super) struct Bindings {
    uniform: Option<Uniform>,
    companions: Vec<SamplerCompanion>,
    integer: Option<(u32, Uniform)>,
    mip_sizes: Option<(u32, Uniform)>,
    samplers: Vec<SamplerView>,
    blocks: Vec<UniformBlockResource>,
    groups: [Option<(wgpu::BindGroupLayout, wgpu::BindGroup)>; 2],
}

impl Bindings {
    pub(super) fn release_buffer(&mut self, buffer: &wgpu::Buffer) {
        if self.blocks.iter().any(|block| *block.buffer == *buffer) {
            self.blocks.clear();
            self.groups = [None, None];
        }
    }

    pub(super) fn release_texture(&mut self, id: WebGlTextureId) {
        if self.samplers.iter().any(|view| view.texture == Some(id)) {
            self.forget_resources();
        }
    }

    fn forget_resources(&mut self) {
        self.groups = [None, None];
        self.samplers.clear();
        self.blocks.clear();
        self.companions.clear();
    }

    pub(super) fn group(
        &mut self,
        canvas: &WebGlCanvas,
        layout: &wgpu::BindGroupLayout,
        default_uniforms: &[u8],
        resources: GroupZeroResources<'_>,
        capture: bool,
    ) -> Result<wgpu::BindGroup, WebGlError> {
        let device = &canvas.device;
        if let Some(uniform) = &mut self.uniform {
            uniform.update(canvas, default_uniforms)?;
        } else if !default_uniforms.is_empty() {
            self.uniform = Some(Uniform::new(canvas, default_uniforms)?);
        }

        let slot = usize::from(capture);
        if self.samplers != resources.samplers || self.blocks != resources.uniform_blocks {
            self.groups = [None, None];
            // If a driver allocation fails, discard partial updates so that a
            // retry can't pair old descriptors with newly installed handles.
            if let Err(error) = self.refresh(canvas, resources) {
                self.forget_resources();
                return Err(error);
            }
        }
        if let Some((previous, group)) = &self.groups[slot]
            && previous == layout
        {
            return Ok(group.clone());
        }
        let mut entries: Vec<wgpu::BindGroupEntry> = Vec::new();
        if let Some(buffer) = self.uniform.as_ref() {
            entries.push(wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.buffer.as_entire_binding(),
            });
        }
        for (view, companion) in resources.samplers.iter().zip(&self.companions) {
            entries.push(wgpu::BindGroupEntry {
                binding: view.image_binding,
                resource: wgpu::BindingResource::TextureView(&view.view),
            });
            if let SamplerCompanion::Native(sampler) = companion {
                entries.push(wgpu::BindGroupEntry {
                    binding: view.sampler_binding,
                    resource: wgpu::BindingResource::Sampler(sampler),
                });
            }
        }
        if let Some((binding, buffer)) = &self.integer {
            entries.push(wgpu::BindGroupEntry {
                binding: *binding,
                resource: buffer.buffer.as_entire_binding(),
            });
        }
        if let Some((binding, buffer)) = &self.mip_sizes {
            entries.push(wgpu::BindGroupEntry {
                binding: *binding,
                resource: buffer.buffer.as_entire_binding(),
            });
        }
        for block in resources
            .uniform_blocks
            .iter()
            .filter(|block| !capture || block.vertex)
        {
            entries.push(wgpu::BindGroupEntry {
                binding: block.binding,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &block.buffer,
                    offset: block.offset,
                    size: Some(block.size),
                }),
            });
        }
        let bind_group = allocation::checked(device, || {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("webgl-wgpu group(0) bind group"),
                layout,
                entries: &entries,
            })
        })?;

        self.groups[slot] = Some((layout.clone(), bind_group.clone()));
        Ok(bind_group)
    }

    fn refresh(
        &mut self,
        canvas: &WebGlCanvas,
        resources: GroupZeroResources<'_>,
    ) -> Result<(), WebGlError> {
        let mut integer_bytes = Vec::new();
        let mut integer_binding = None;
        for (index, view) in resources.samplers.iter().enumerate() {
            if let Some(words) = view.integer_state {
                integer_binding.get_or_insert(view.sampler_binding);
                integer_bytes.extend(words.into_iter().flat_map(u32::to_le_bytes));
                if index == self.companions.len() {
                    self.companions.push(SamplerCompanion::Integer);
                }
            } else if self
                .samplers
                .get(index)
                .is_none_or(|old| old.native_sampler != view.native_sampler)
            {
                let sampler =
                    SamplerCompanion::Native(allocation::checked(&canvas.device, || {
                        canvas.device.create_sampler(&view.native_sampler)
                    })?);
                if let Some(old) = self.companions.get_mut(index) {
                    *old = sampler;
                } else {
                    self.companions.push(sampler);
                }
            }
        }
        if let Some(binding) = integer_binding {
            if let Some((_, buffer)) = &mut self.integer {
                buffer.update(canvas, &integer_bytes)?;
            } else {
                self.integer = Some((binding, Uniform::new(canvas, &integer_bytes)?));
            }
        }
        let mut tables = resources
            .samplers
            .iter()
            .filter_map(|view| view.mip_sizes.as_ref());
        if let Some(first) = tables.next() {
            let bytes: Vec<u8> = std::iter::once(first)
                .chain(tables)
                .flat_map(|table| table.extents.iter().flatten())
                .flat_map(|word| word.to_le_bytes())
                .collect();
            if let Some((_, buffer)) = &mut self.mip_sizes {
                buffer.update(canvas, &bytes)?;
            } else {
                self.mip_sizes = Some((first.binding, Uniform::new(canvas, &bytes)?));
            }
        }
        resources.samplers.clone_into(&mut self.samplers);
        resources.uniform_blocks.clone_into(&mut self.blocks);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
