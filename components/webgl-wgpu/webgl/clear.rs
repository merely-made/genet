// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

const COLOR_BUFFER_BIT: u32 = 0x4000;
const DEPTH_BUFFER_BIT: u32 = 0x0100;
const STENCIL_BUFFER_BIT: u32 = 0x0400;

impl WebGlContext {
    pub(super) fn clear_buffers(&mut self, mask: u32) -> Result<(), WebGlError> {
        if mask & !(COLOR_BUFFER_BIT | DEPTH_BUFFER_BIT | STENCIL_BUFFER_BIT) != 0 {
            return Err(WebGlError::InvalidValue);
        }
        if self.current_framebuffer_status() != WebGlFramebufferStatus::Complete {
            return Err(WebGlError::InvalidFramebufferOperation);
        }
        if mask & COLOR_BUFFER_BIT != 0 {
            let [r, g, b, a] = self.clear_color.map(f64::from);
            self.clear(wgpu::Color { r, g, b, a });
        }
        if mask & DEPTH_BUFFER_BIT != 0
            && self.current_depth_stencil_target().is_some_and(|target| target.depth)
        {
            self.clear_depth_buffer();
        }
        if mask & STENCIL_BUFFER_BIT != 0 {
            self.clear_stencil_buffer()?;
        }
        Ok(())
    }

    pub fn clear(&mut self, mut color: wgpu::Color) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if self.current_framebuffer_status() != WebGlFramebufferStatus::Complete {
            self.record_error(WebGlError::InvalidFramebufferOperation);
            return;
        }
        let Some(target) = self.current_color_target_view() else {
            return;
        };
        if target.implicit_alpha {
            color.a = 1.0;
        }
        // A partial color mask can't go through `LoadOp::Clear` (wgpu clears
        // all channels regardless of mask). Emulate it with a full-viewport
        // quad that writes the clear color through the masked channels only,
        // preserving the rest.
        if self.color_mask != [true; 4] || self.scissor_test_enabled {
            let scissor = self.draw_scissor(target.size);
            if scissor[2] == 0 || scissor[3] == 0 {
                return;
            }
            self.masked_clear(
                &target.view,
                target.format,
                color,
                scissor,
                target.depth_slice,
            );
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
    /// Used only when `color_mask` is partial; an all-true mask takes the
    /// faster `LoadOp::Clear` path.
    fn masked_clear(
        &mut self,
        view: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        color: wgpu::Color,
        scissor: [u32; 4],
        depth_slice: Option<u32>,
    ) {
        let device = &self.canvas.device;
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
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: color_writes_from_mask(self.color_mask),
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let color_bytes: [f32; 4] = [
            color.r as f32,
            color.g as f32,
            color.b as f32,
            color.a as f32,
        ];
        let mut raw = Vec::with_capacity(16);
        for c in color_bytes {
            raw.extend_from_slice(&c.to_ne_bytes());
        }
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("webgl-wgpu masked-clear color"),
            size: raw.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: true,
        });
        buffer
            .slice(..)
            .get_mapped_range_mut()
            .expect("map range")
            .copy_from_slice(&raw);
        buffer.unmap();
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
                    view,
                    depth_slice,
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
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
            pass.draw(0..3, 0..1);
        }
        self.canvas.queue.submit([encoder.finish()]);
    }
}

/// Full-viewport solid-color shader for masked clears. The vertex stage emits
/// a single oversized triangle covering the viewport; the fragment stage
/// outputs the uniform clear color (the pipeline's `write_mask` restricts it
/// to the enabled channels).
const MASKED_CLEAR_WGSL: &str = r#"
@group(0) @binding(0) var<uniform> clear_color: vec4<f32>;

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
fn fs_main() -> @location(0) vec4<f32> {
    return clear_color;
}
"#;
