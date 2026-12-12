// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::{Command, Reply};

pub(super) const POLYGON_OFFSET_FILL: u32 = 0x8037;

pub(super) struct DepthState {
    pub(super) enabled: bool,
    pub(super) compare: DepthFunc,
    pub(super) clear: f32,
    pub(super) write: bool,
    pub(super) range: [f32; 2],
    pub(super) clamp: bool,
    pub(super) line: bool,
    pub(super) polygon_offset_line: bool,
    pub(super) offset_clamp: f32,
    pub(super) polygon_offset_fill: bool,
    pub(super) polygon_offset: [f32; 2],
}

impl Default for DepthState {
    fn default() -> Self {
        Self {
            enabled: false,
            compare: DepthFunc::Less,
            clear: 1.0,
            write: true,
            range: [0.0, 1.0],
            clamp: false,
            line: false,
            polygon_offset_line: false,
            offset_clamp: 0.0,
            polygon_offset_fill: false,
            polygon_offset: [0.0, 0.0],
        }
    }
}

impl DepthState {
    pub(super) fn polygon_bias(&self, mode: PrimitiveMode) -> wgpu::DepthBiasState {
        let enabled = if self.line {
            self.polygon_offset_line
        } else {
            self.polygon_offset_fill
        };
        if !enabled
            || !matches!(
                mode,
                PrimitiveMode::Triangles
                    | PrimitiveMode::TriangleStrip
                    | PrimitiveMode::TriangleFan
            )
        {
            return wgpu::DepthBiasState::default();
        }
        let [factor, units] = self.polygon_offset;
        // WebGL stores a float, while wgpu accepts only whole native depth units.
        wgpu::DepthBiasState {
            constant: units.round() as i32,
            slope_scale: if factor.is_finite() { factor } else { 0.0 },
            clamp: self.offset_clamp,
        }
    }

    pub(super) fn override_key(&self, used: bool) -> Option<[u32; 2]> {
        used.then(|| self.range.map(f32::to_bits))
    }
}

pub(super) fn clamp_depth(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

impl DepthFunc {
    pub(super) fn from_enum(value: u32) -> Result<Self, WebGlError> {
        Ok(match value {
            0x0200 => Self::Never,
            0x0201 => Self::Less,
            0x0202 => Self::Equal,
            0x0203 => Self::LessOrEqual,
            0x0204 => Self::Greater,
            0x0205 => Self::NotEqual,
            0x0206 => Self::GreaterOrEqual,
            0x0207 => Self::Always,
            _ => return Err(WebGlError::InvalidEnum),
        })
    }
}

impl WebGlContext {
    pub(super) fn depth_command(&mut self, command: Command) -> Result<Reply, WebGlError> {
        match command {
            Command::ClearDepth(value) => self.set_clear_depth(value),
            Command::DepthFunc(value) => self.set_depth_func(DepthFunc::from_enum(value)?),
            Command::DepthMask(enabled) => self.depth.write = enabled,
            Command::DepthRange(range) => self.set_depth_range(range)?,
            Command::PolygonOffset(offset) => {
                self.depth.polygon_offset = offset;
                self.depth.offset_clamp = 0.0;
            },
            Command::PolygonOffsetClamp([factor, units, clamp]) => {
                if !self.extensions.has(extensions::OFFSET_CLAMP) {
                    return Err(WebGlError::InvalidOperation);
                }
                self.depth.polygon_offset = [factor, units];
                self.depth.offset_clamp = if clamp.is_finite() { clamp } else { 0.0 };
            },
            Command::PolygonMode([face, mode]) => {
                if !self.extensions.has(extensions::POLYGON_MODE) {
                    return Err(WebGlError::InvalidOperation);
                }
                if face != 0x0408 || !matches!(mode, 0x1b01 | 0x1b02) {
                    return Err(WebGlError::InvalidEnum);
                }
                self.depth.line = mode == 0x1b01;
            },
            _ => unreachable!("only depth commands enter this path"),
        }
        Ok(Reply::None)
    }

    fn set_depth_range(&mut self, [near, far]: [f32; 2]) -> Result<(), WebGlError> {
        if near > far {
            return Err(WebGlError::InvalidOperation);
        }
        let range = [clamp_depth(near), clamp_depth(far)];
        if range[0] > range[1] {
            return Err(WebGlError::InvalidOperation);
        }
        self.depth.range = range;
        Ok(())
    }

    pub(super) fn clear_scissored_depth(
        &mut self,
        target: framebuffers::DepthStencilTarget,
        value: f32,
    ) -> Result<(), WebGlError> {
        let [x, y, width, height] = self.draw_scissor(target.size);
        if width == 0 || height == 0 {
            return Ok(());
        }
        let device = &self.canvas.device;
        let key = (target.format, target.sample_count);
        if let std::collections::hash_map::Entry::Vacant(entry) = self.clears.depth.entry(key) {
            let pipeline = allocation::checked(device, || {
                let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("WebGL scissored depth clear"),
                    source: wgpu::ShaderSource::Wgsl(
                        r#"
@group(0) @binding(0) var<uniform> clear_value: vec4f;
@vertex fn main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let triangle = array<vec2f, 3>(vec2f(-1, -1), vec2f(3, -1), vec2f(-1, 3));
    return vec4f(triangle[index], clear_value.x, 1);
}
"#
                        .into(),
                    ),
                });
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("WebGL scissored depth clear"),
                    layout: None,
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("main"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: target.format,
                        depth_write_enabled: Some(true),
                        depth_compare: Some(wgpu::CompareFunction::Always),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: wgpu::MultisampleState {
                        count: target.sample_count,
                        ..Default::default()
                    },
                    fragment: None,
                    multiview_mask: None,
                    cache: None,
                })
            })?;
            entry.insert(pipeline);
        }
        let pipeline = &self.clears.depth[&key];
        let mut bytes = [0; 16];
        bytes[..4].copy_from_slice(&value.to_ne_bytes());
        let uniform = crate::webgl::allocation::initialized(
            device,
            "WebGL depth clear value",
            &bytes,
            wgpu::BufferUsages::UNIFORM,
        )?;
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("WebGL depth clear value"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("WebGL scissored depth clear"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("WebGL scissored depth clear"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.set_scissor_rect(x, y, width, height);
            pass.draw(0..3, 0..1);
        }
        self.canvas.queue.submit([encoder.finish()]);
        Ok(())
    }
}
