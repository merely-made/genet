// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use framebuffers::ColorTarget;
use webgl_api::{ClearBufferValue, UniformList};
use wgpu::TextureSampleType;

const COLOR_BUFFER_BIT: u32 = 0x4000;
const DEPTH_BUFFER_BIT: u32 = 0x0100;
const STENCIL_BUFFER_BIT: u32 = 0x0400;

#[derive(Default)]
pub(super) struct Pipelines {
    pub(super) color: HashMap<(wgpu::TextureFormat, u32, [bool; 4]), wgpu::RenderPipeline>,
    pub(super) depth: HashMap<(wgpu::TextureFormat, u32), wgpu::RenderPipeline>,
    pub(super) stencil: HashMap<(wgpu::TextureFormat, u32, u32), wgpu::RenderPipeline>,
}

impl WebGlContext {
    pub(super) fn clear_buffers(&mut self, mask: u32) -> Result<(), WebGlError> {
        self.invalidate_draw_images();
        if mask & !(COLOR_BUFFER_BIT | DEPTH_BUFFER_BIT | STENCIL_BUFFER_BIT) != 0 {
            return Err(WebGlError::InvalidValue);
        }
        if self.current_framebuffer_status() != WebGlFramebufferStatus::Complete {
            return Err(WebGlError::InvalidFramebufferOperation);
        }
        if mask & COLOR_BUFFER_BIT != 0 {
            let [r, g, b, a] = self.clear_color.map(f64::from);
            self.clear_color_targets(wgpu::Color { r, g, b, a })?;
        }
        if mask & DEPTH_BUFFER_BIT != 0
            && self
                .current_depth_stencil_target()
                .is_some_and(|target| target.depth)
        {
            self.clear_depth_buffer();
        }
        if mask & STENCIL_BUFFER_BIT != 0 {
            self.clear_stencil_buffer()?;
        }
        Ok(())
    }

    pub fn clear(&mut self, color: wgpu::Color) {
        self.invalidate_draw_images();
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if self.current_framebuffer_status() != WebGlFramebufferStatus::Complete {
            self.record_error(WebGlError::InvalidFramebufferOperation);
            return;
        }
        if let Err(error) = self.clear_color_targets(color) {
            self.record_error(error);
        }
    }

    fn clear_color_targets(&mut self, color: wgpu::Color) -> Result<(), WebGlError> {
        let targets = self.draw_color_targets();
        if targets
            .iter()
            .flatten()
            .any(|target| integer_format(target.format))
        {
            return Err(WebGlError::InvalidOperation);
        }
        for target in targets.into_iter().flatten() {
            self.clear_color_target(target, color);
        }
        Ok(())
    }

    pub(super) fn clear_typed_buffer(
        &mut self,
        buffer: u32,
        draw_buffer: i32,
        value: ClearBufferValue,
    ) -> Result<(), WebGlError> {
        const COLOR: u32 = 0x1800;
        const DEPTH: u32 = 0x1801;
        const STENCIL: u32 = 0x1802;
        const DEPTH_STENCIL: u32 = 0x84f9;
        let index = usize::try_from(draw_buffer).map_err(|_| WebGlError::InvalidValue)?;
        if (buffer == COLOR && index >= self.color_slot_limit()) || (buffer != COLOR && index != 0)
        {
            return Err(WebGlError::InvalidValue);
        }
        if self.current_framebuffer_status() != WebGlFramebufferStatus::Complete {
            return Err(WebGlError::InvalidFramebufferOperation);
        }
        let (expected_kind, channels) = match (buffer, value) {
            (COLOR, ClearBufferValue::Float(list)) => (
                TextureSampleType::Float { filterable: false },
                values::<_, 4>(&list)?.map(f64::from),
            ),
            (COLOR, ClearBufferValue::Signed(list)) => (
                TextureSampleType::Sint,
                values::<_, 4>(&list)?.map(f64::from),
            ),
            (COLOR, ClearBufferValue::Unsigned(list)) => (
                TextureSampleType::Uint,
                values::<_, 4>(&list)?.map(f64::from),
            ),
            (DEPTH, ClearBufferValue::Float(list)) => {
                self.clear_individual_depth(values::<_, 1>(&list)?[0]);
                return Ok(());
            },
            (STENCIL, ClearBufferValue::Signed(list)) => {
                return self.clear_stencil_to(values::<_, 1>(&list)?[0]);
            },
            (DEPTH_STENCIL, ClearBufferValue::DepthStencil { depth, stencil }) => {
                self.clear_individual_depth(depth);
                return self.clear_stencil_to(stencil);
            },
            _ => return Err(WebGlError::InvalidEnum),
        };
        let Some(target) = self.draw_color_target(index) else {
            return Ok(());
        };
        let kind = match target.format.sample_type(None, None) {
            Some(TextureSampleType::Float { .. }) => TextureSampleType::Float { filterable: false },
            Some(kind) => kind,
            None => return Err(WebGlError::InvalidOperation),
        };
        if kind != expected_kind {
            return Err(WebGlError::InvalidOperation);
        }
        let [r, g, b, a] = channels;
        self.clear_color_target(target, wgpu::Color { r, g, b, a });
        Ok(())
    }

    fn clear_individual_depth(&mut self, value: f32) {
        if self
            .current_depth_stencil_target()
            .is_some_and(|target| target.depth)
        {
            self.clear_depth_to(depth::clamp_depth(value));
        }
    }

    fn clear_color_target(&mut self, target: ColorTarget, mut color: wgpu::Color) {
        if self.feedback.discard || self.color_mask == [false; 4] {
            return;
        }
        if target.implicit_alpha {
            color.a = 1.0;
        }
        // A partial color mask can't go through `LoadOp::Clear` (wgpu clears
        // all channels regardless of mask). Emulate it with a full-viewport
        // quad that writes the clear color through the masked channels only,
        // preserving the rest.
        // A 3D load-clear can mark the entire mip initialized despite
        // touching only one slice. Load first to preserve zeroed neighbours.
        if self.color_mask != [true; 4] || self.scissor_test_enabled || target.depth_slice.is_some()
        {
            let scissor = self.draw_scissor(target.size);
            if scissor[2] == 0 || scissor[3] == 0 {
                return;
            }
            if let Err(error) = self.masked_clear(&target, color, scissor) {
                self.record_error(error);
                return;
            }
            self.mark_canvas_drawn();
            return;
        }
        let mut encoder =
            self.canvas
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("webgl-wgpu context clear encoder"),
                });
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("webgl-wgpu context clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.view,
                    depth_slice: target.depth_slice,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        self.canvas.queue.submit([encoder.finish()]);
        self.mark_canvas_drawn();
    }

    /// Emulate a color-masked `clear` by drawing a full-viewport solid-color
    /// quad with the pipeline `write_mask` set to the enabled channels and
    /// `LoadOp::Load` (preserve). The clear color rides in a uniform buffer.
    fn masked_clear(
        &mut self,
        target: &ColorTarget,
        color: wgpu::Color,
        scissor: [u32; 4],
    ) -> Result<(), WebGlError> {
        let device = &self.canvas.device;
        let format = target.format;
        let values = [color.r, color.g, color.b, color.a];
        let (fragment, words) = match format.sample_type(None, None) {
            Some(TextureSampleType::Sint) => {
                ("clear_signed", values.map(|value| value as i32 as u32))
            },
            Some(TextureSampleType::Uint) => ("clear_unsigned", values.map(|value| value as u32)),
            _ => ("clear_float", values.map(|value| (value as f32).to_bits())),
        };
        let mut mask = self.color_mask;
        if target.implicit_alpha {
            mask[3] = false;
        }
        let key = (format, target.sample_count, mask);
        if let std::collections::hash_map::Entry::Vacant(entry) = self.clears.color.entry(key) {
            let pipeline = allocation::checked(device, || {
                let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("webgl-wgpu masked-clear shader"),
                    source: wgpu::ShaderSource::Wgsl(MASKED_CLEAR_WGSL.into()),
                });
                let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("webgl-wgpu masked-clear bgl"),
                    entries: &[wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    }],
                });
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("webgl-wgpu masked-clear layout"),
                    bind_group_layouts: &[Some(&bgl)],
                    immediate_size: 0,
                });
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("webgl-wgpu masked-clear pipeline"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_main"),
                        buffers: &[],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(fragment),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: None,
                            write_mask: color_writes_from_mask(mask),
                        })],
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        ..Default::default()
                    },
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState {
                        count: target.sample_count,
                        ..Default::default()
                    },
                    multiview_mask: None,
                    cache: None,
                })
            })?;
            entry.insert(pipeline);
        }
        let pipeline = &self.clears.color[&key];
        let bgl = pipeline.get_bind_group_layout(0);
        let mut raw = Vec::with_capacity(16);
        for c in words {
            raw.extend_from_slice(&c.to_ne_bytes());
        }
        let buffer = allocation::initialized(
            device,
            "WebGL masked-clear color",
            &raw,
            wgpu::BufferUsages::UNIFORM,
        )?;
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("webgl-wgpu masked-clear bind group"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        let mut encoder =
            self.canvas
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("webgl-wgpu masked-clear encoder"),
                });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("webgl-wgpu masked-clear pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.view,
                    depth_slice: target.depth_slice,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
            pass.draw(0..3, 0..1);
        }
        self.canvas.queue.submit([encoder.finish()]);
        Ok(())
    }
}

fn values<T: Copy, const N: usize>(list: &UniformList<T>) -> Result<[T; N], WebGlError> {
    let offset = usize::try_from(list.src_offset).map_err(|_| WebGlError::InvalidValue)?;
    list.values
        .get(offset..)
        .and_then(|values| values.first_chunk::<N>())
        .copied()
        .ok_or(WebGlError::InvalidValue)
}

fn integer_format(format: wgpu::TextureFormat) -> bool {
    matches!(
        format.sample_type(None, None),
        Some(TextureSampleType::Sint | TextureSampleType::Uint)
    )
}

/// Full-viewport solid-color shader for masked clears. The vertex stage emits
/// a single oversized triangle covering the viewport; the fragment stage
/// outputs the uniform clear color (the pipeline's `write_mask` restricts it
/// to the enabled channels).
const MASKED_CLEAR_WGSL: &str = r#"
@group(0) @binding(0) var<uniform> clear_color: vec4<u32>;

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    var p = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    return vec4<f32>(p[vi], 0.0, 1.0);
}

@fragment
fn clear_float() -> @location(0) vec4<f32> {
    return bitcast<vec4<f32>>(clear_color);
}

@fragment
fn clear_signed() -> @location(0) vec4<i32> {
    return bitcast<vec4<i32>>(clear_color);
}

@fragment
fn clear_unsigned() -> @location(0) vec4<u32> {
    return clear_color;
}
"#;
