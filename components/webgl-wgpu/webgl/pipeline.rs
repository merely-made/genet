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

fn vertex_format(kind: VertexAttributeKind) -> wgpu::VertexFormat {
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
    // Each attribute lives in its own VertexBufferLayout — one
    // wgpu vertex buffer slot per attribute, matching the WebGL
    // model where `vertexAttribPointer(i, ...)` configures
    // location `i` independently. The `wgpu::VertexAttribute`
    // values must outlive the pipeline build call, so we
    // materialize them into a Vec before borrowing.
    let attribute_descriptors: Vec<[wgpu::VertexAttribute; 1]> = reflection
        .attributes
        .iter()
        .zip(pipeline_key.attribute_layouts.iter())
        .map(|(attribute, layout)| {
            [wgpu::VertexAttribute {
                format: vertex_format(layout.format),
                offset: layout.offset,
                shader_location: attribute.location,
            }]
        })
        .collect();
    // wgpu 30 allows gaps in `VertexState::buffers` (an unbound slot is
    // `None`), so the element type is `Option<VertexBufferLayout>`. Every
    // slot this builds is occupied, so each is wrapped in `Some`; the
    // slot-to-index correspondence is unchanged.
    let vertex_buffer_layouts: Vec<Option<wgpu::VertexBufferLayout>> = attribute_descriptors
        .iter()
        .zip(pipeline_key.attribute_layouts.iter())
        .map(|(attrs, layout)| {
            Some(wgpu::VertexBufferLayout {
                array_stride: layout.stride,
                step_mode: if layout.per_instance {
                    wgpu::VertexStepMode::Instance
                } else {
                    wgpu::VertexStepMode::Vertex
                },
                attributes: attrs,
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
    let vertex_constants: &[(&str, f64)] = if translated.depth_range.vertex {
        depth_constants
            .as_ref()
            .expect("vertex depth range specialization")
    } else {
        &[]
    };
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("webgl-wgpu render pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &vertex_shader,
            entry_point: Some("main"),
            buffers: &vertex_buffer_layouts,
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: vertex_constants,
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
    for (sampler, &filterable_float) in reflection.samplers.iter().zip(filterable_samplers) {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: sampler.image_binding,
            visibility,
            ty: wgpu::BindingType::Texture {
                sample_type: sample_type(sampler.kind.class, filterable_float),
                view_dimension: view_dimension(sampler.kind),
                multisampled: false,
            },
            count: None,
        });
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: sampler.sampler_binding,
            visibility,
            ty: if integer_class(sampler.kind.class) {
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: std::num::NonZeroU64::new(32),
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

/// Build the single `@group(0)` bind group for the current
/// draw. Pulls together (when present) the uniform Block buffer
/// + one (texture view, sampler or integer state) pair per declared sampler.
/// Returns the bind group plus any resources it owns
/// (`wgpu::Sampler` handles need to outlive the draw call).
pub(super) struct GroupZero {
    pub(super) bind_group: wgpu::BindGroup,
    #[allow(dead_code)]
    pub(super) uniform_buffer: Option<wgpu::Buffer>,
    #[allow(dead_code)]
    companions: Vec<SamplerCompanion>,
}

enum SamplerCompanion {
    Native(wgpu::Sampler),
    Integer(wgpu::Buffer),
}

#[derive(Clone, Copy)]
pub(super) struct GroupZeroResources<'a> {
    pub(super) default_uniforms: &'a [u8],
    pub(super) samplers: &'a [SamplerView],
    pub(super) uniform_blocks: &'a [UniformBlockResource],
}

pub(super) fn build_group_zero_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    resources: GroupZeroResources<'_>,
    capture: bool,
) -> GroupZero {
    let uniform_buffer = (!resources.default_uniforms.is_empty()).then(|| {
        let bytes = resources.default_uniforms;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("webgl-wgpu uniform Block buffer"),
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: true,
        });
        buffer
            .slice(..)
            .get_mapped_range_mut()
            .expect("map range")
            .copy_from_slice(bytes);
        buffer.unmap();
        buffer
    });
    let companions: Vec<_> = resources
        .samplers
        .iter()
        .map(|view| {
            if let Some(words) = view.integer_state {
                use wgpu::util::DeviceExt as _;
                let contents: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
                return SamplerCompanion::Integer(device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("WebGL integer sampler state"),
                        contents: &contents,
                        usage: wgpu::BufferUsages::UNIFORM,
                    },
                ));
            }
            SamplerCompanion::Native(device.create_sampler(&view.native_sampler))
        })
        .collect();
    let mut entries: Vec<wgpu::BindGroupEntry> = Vec::new();
    if let Some(buffer) = uniform_buffer.as_ref() {
        entries.push(wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        });
    }
    for (view, companion) in resources.samplers.iter().zip(&companions) {
        entries.push(wgpu::BindGroupEntry {
            binding: view.image_binding,
            resource: wgpu::BindingResource::TextureView(&view.view),
        });
        entries.push(wgpu::BindGroupEntry {
            binding: view.sampler_binding,
            resource: match companion {
                SamplerCompanion::Native(sampler) => wgpu::BindingResource::Sampler(sampler),
                SamplerCompanion::Integer(state) => state.as_entire_binding(),
            },
        });
    }
    let mut mip_tables = resources
        .samplers
        .iter()
        .filter_map(|view| view.mip_sizes.as_ref());
    let mip_sizes = mip_tables.next().map(|first| {
        use wgpu::util::DeviceExt as _;
        let bytes: Vec<u8> = std::iter::once(first)
            .chain(mip_tables)
            .flat_map(|table| table.extents.iter().flatten())
            .flat_map(|word| word.to_le_bytes())
            .collect();
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("WebGL texture mip dimensions"),
            contents: &bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        (first.binding, buffer)
    });
    if let Some((binding, buffer)) = &mip_sizes {
        entries.push(wgpu::BindGroupEntry {
            binding: *binding,
            resource: buffer.as_entire_binding(),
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
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("webgl-wgpu group(0) bind group"),
        layout,
        entries: &entries,
    });
    GroupZero {
        bind_group,
        uniform_buffer,
        companions,
    }
}
