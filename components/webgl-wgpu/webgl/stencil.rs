// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::{Command, Reply};

pub(super) const STENCIL_TEST: u32 = 0x0b90;
const FRONT: u32 = 0x0404;
const BACK: u32 = 0x0405;
const BOTH: u32 = 0x0408;
const KEEP: u32 = 0x1e00;
const ALWAYS: u32 = 0x0207;
const MASK: u32 = 0xff;

pub(super) struct Stencil {
    pub(super) enabled: bool,
    pub(super) clear: i32,
    faces: [StencilFace; 2],
}

pub(super) struct DepthStencilDraw {
    pub(super) state: wgpu::DepthStencilState,
    pub(super) reference: u32,
    view: wgpu::TextureView,
    pub(super) depth: bool,
    stencil: bool,
}

impl DepthStencilDraw {
    pub(super) fn attachment(&self) -> wgpu::RenderPassDepthStencilAttachment<'_> {
        wgpu::RenderPassDepthStencilAttachment {
            view: &self.view,
            depth_ops: self.depth.then_some(wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: self.stencil.then_some(wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            }),
        }
    }
}

impl WebGlContext {
    pub(super) fn draw_depth_stencil(
        &self,
        mode: PrimitiveMode,
    ) -> Result<Option<DepthStencilDraw>, WebGlError> {
        let Some(target) = self.current_depth_stencil_target() else {
            return Ok(None);
        };
        let depth = self.depth.enabled && target.depth;
        let stencil_enabled = self.stencil.enabled && target.stencil;
        let depth_stencil_only = !self.has_draw_color();
        if !depth && !stencil_enabled && !depth_stencil_only {
            return Ok(None);
        }
        let (stencil, reference) = if stencil_enabled {
            self.stencil.draw_state()?
        } else {
            (wgpu::StencilState::default(), 0)
        };
        let has_depth = target.format.has_depth_aspect();
        Ok(Some(DepthStencilDraw {
            state: wgpu::DepthStencilState {
                format: target.format,
                depth_write_enabled: has_depth.then_some(depth && self.depth.write),
                depth_compare: has_depth.then_some(if depth {
                    self.depth.compare.to_wgpu()
                } else {
                    wgpu::CompareFunction::Always
                }),
                stencil,
                bias: if depth {
                    self.depth.polygon_bias(mode)
                } else {
                    wgpu::DepthBiasState::default()
                },
            },
            reference,
            view: target.view,
            depth: depth || (depth_stencil_only && target.depth),
            stencil: stencil_enabled || (depth_stencil_only && target.stencil),
        }))
    }

    pub(super) fn clear_stencil_buffer(&mut self) -> Result<(), WebGlError> {
        self.clear_stencil_to(self.stencil.clear)
    }

    pub(super) fn clear_stencil_to(&mut self, value: i32) -> Result<(), WebGlError> {
        if self.current_framebuffer_status() != WebGlFramebufferStatus::Complete {
            return Err(WebGlError::InvalidFramebufferOperation);
        }
        let Some(target) = self
            .current_depth_stencil_target()
            .filter(|target| target.stencil)
        else {
            return Ok(());
        };
        let value = value as u32 & MASK;
        let mask = self.stencil.faces[0].write_mask & MASK;
        let scissor = self.draw_scissor(target.size);
        if self.feedback.discard || mask == 0 || scissor[2] == 0 || scissor[3] == 0 {
            return Ok(());
        }
        let full_clear = mask == MASK && !self.scissor_test_enabled;
        let device = &self.canvas.device;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("WebGL stencil clear encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("WebGL stencil clear"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.view,
                    depth_ops: None,
                    stencil_ops: Some(wgpu::Operations {
                        load: if full_clear {
                            wgpu::LoadOp::Clear(value)
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    }),
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if !full_clear {
                let key = (target.format, target.sample_count, mask);
                if let std::collections::hash_map::Entry::Vacant(entry) =
                    self.clears.stencil.entry(key)
                {
                    let pipeline = allocation::checked(device, || {
                        masked_stencil_clear(device, target.format, target.sample_count, mask)
                    })?;
                    entry.insert(pipeline);
                }
                pass.set_pipeline(&self.clears.stencil[&key]);
                pass.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
                pass.set_stencil_reference(value);
                pass.draw(0..3, 0..1);
            }
        }
        self.canvas.queue.submit([encoder.finish()]);
        self.finished = false;
        Ok(())
    }
}

fn masked_stencil_clear(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    sample_count: u32,
    write_mask: u32,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("WebGL masked stencil clear vertex"),
        source: wgpu::ShaderSource::Wgsl(
            r#"
            @vertex fn vs_main(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
                let xy = vec2<f32>(f32((vertex << 1u) & 2u), f32(vertex & 2u)) * 2.0 - 1.0;
                return vec4<f32>(xy, 0.0, 1.0);
            }
        "#
            .into(),
        ),
    });
    let face = wgpu::StencilFaceState {
        compare: wgpu::CompareFunction::Always,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: wgpu::StencilOperation::Keep,
        pass_op: wgpu::StencilOperation::Replace,
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("WebGL masked stencil clear pipeline"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format,
            depth_write_enabled: format.has_depth_aspect().then_some(false),
            depth_compare: format
                .has_depth_aspect()
                .then_some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState {
                front: face,
                back: face,
                read_mask: MASK,
                write_mask,
            },
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState { count: sample_count, ..Default::default() },
        fragment: None,
        multiview_mask: None,
        cache: None,
    })
}

#[derive(Clone, Copy)]
struct StencilFace {
    compare: u32,
    reference: i32,
    read_mask: u32,
    write_mask: u32,
    fail: u32,
    depth_fail: u32,
    pass: u32,
}

impl Default for Stencil {
    fn default() -> Self {
        Self {
            enabled: false,
            clear: 0,
            faces: [StencilFace {
                compare: ALWAYS,
                reference: 0,
                read_mask: u32::MAX,
                write_mask: u32::MAX,
                fail: KEEP,
                depth_fail: KEEP,
                pass: KEEP,
            }; 2],
        }
    }
}

impl StencilFace {
    fn reference(&self) -> u32 {
        self.reference.clamp(0, MASK as i32) as u32
    }

    fn draw_state(&self) -> wgpu::StencilFaceState {
        wgpu::StencilFaceState {
            compare: compare(self.compare).expect("validated stencil comparison"),
            fail_op: operation(self.fail).expect("validated stencil operation"),
            depth_fail_op: operation(self.depth_fail).expect("validated stencil operation"),
            pass_op: operation(self.pass).expect("validated stencil operation"),
        }
    }
}

impl Stencil {
    pub(super) fn set(&mut self, command: Command) -> Result<Reply, WebGlError> {
        use Command::*;
        match command {
            ClearStencil(value) => self.clear = value,
            StencilMask(mask) => self.set_mask(BOTH, mask)?,
            StencilMaskSeparate { face, mask } => self.set_mask(face, mask)?,
            StencilFunc {
                func,
                reference,
                mask,
            } => self.set_func(BOTH, func, reference, mask)?,
            StencilFuncSeparate {
                face,
                func,
                reference,
                mask,
            } => {
                self.set_func(face, func, reference, mask)?;
            },
            StencilOp {
                fail,
                depth_fail,
                pass,
            } => self.set_op(BOTH, fail, depth_fail, pass)?,
            StencilOpSeparate {
                face,
                fail,
                depth_fail,
                pass,
            } => {
                self.set_op(face, fail, depth_fail, pass)?;
            },
            _ => unreachable!("only stencil commands reach this dispatcher"),
        }
        Ok(Reply::None)
    }

    fn selected_faces(&mut self, face: u32) -> Result<&mut [StencilFace], WebGlError> {
        match face {
            FRONT => Ok(&mut self.faces[..1]),
            BACK => Ok(&mut self.faces[1..]),
            BOTH => Ok(&mut self.faces),
            _ => Err(WebGlError::InvalidEnum),
        }
    }

    fn set_mask(&mut self, face: u32, mask: u32) -> Result<(), WebGlError> {
        for entry in self.selected_faces(face)? {
            entry.write_mask = mask;
        }
        Ok(())
    }

    fn set_func(
        &mut self,
        face: u32,
        func: u32,
        reference: i32,
        mask: u32,
    ) -> Result<(), WebGlError> {
        compare(func).ok_or(WebGlError::InvalidEnum)?;
        for entry in self.selected_faces(face)? {
            entry.compare = func;
            entry.reference = reference;
            entry.read_mask = mask;
        }
        Ok(())
    }

    fn set_op(
        &mut self,
        face: u32,
        fail: u32,
        depth_fail: u32,
        pass: u32,
    ) -> Result<(), WebGlError> {
        if [fail, depth_fail, pass]
            .into_iter()
            .any(|op| operation(op).is_none())
        {
            return Err(WebGlError::InvalidEnum);
        }
        for entry in self.selected_faces(face)? {
            entry.fail = fail;
            entry.depth_fail = depth_fail;
            entry.pass = pass;
        }
        Ok(())
    }

    pub(super) fn draw_state(&self) -> Result<(wgpu::StencilState, u32), WebGlError> {
        let [front, back] = self.faces;
        // WebGL checks the effective values at draw time. References are
        // clamped to the stencil range; masks use their low stencil bits.
        let reference = front.reference();
        let read_mask = front.read_mask & MASK;
        let write_mask = front.write_mask & MASK;
        if reference != back.reference()
            || read_mask != back.read_mask & MASK
            || write_mask != back.write_mask & MASK
        {
            return Err(WebGlError::InvalidOperation);
        }
        Ok((
            wgpu::StencilState {
                front: front.draw_state(),
                back: back.draw_state(),
                read_mask,
                write_mask,
            },
            reference,
        ))
    }

    pub(super) fn parameter(&self, name: u32, has_stencil: bool) -> Option<Reply> {
        let [front, back] = self.faces;
        let value = match name {
            0x0d57 => i64::from(if has_stencil { 8 } else { 0 }),
            0x0b91 => i64::from(self.clear),
            0x0b92 => i64::from(front.compare),
            0x0b93 => i64::from(front.read_mask),
            0x0b94 => i64::from(front.fail),
            0x0b95 => i64::from(front.depth_fail),
            0x0b96 => i64::from(front.pass),
            0x0b97 => i64::from(front.reference()),
            0x0b98 => i64::from(front.write_mask),
            0x8800 => i64::from(back.compare),
            0x8801 => i64::from(back.fail),
            0x8802 => i64::from(back.depth_fail),
            0x8803 => i64::from(back.pass),
            0x8ca3 => i64::from(back.reference()),
            0x8ca4 => i64::from(back.read_mask),
            0x8ca5 => i64::from(back.write_mask),
            _ => return None,
        };
        Some(Reply::Int(value))
    }
}

fn compare(value: u32) -> Option<wgpu::CompareFunction> {
    use wgpu::CompareFunction::*;
    Some(match value {
        0x0200 => Never,
        0x0201 => Less,
        0x0202 => Equal,
        0x0203 => LessEqual,
        0x0204 => Greater,
        0x0205 => NotEqual,
        0x0206 => GreaterEqual,
        ALWAYS => Always,
        _ => return None,
    })
}

fn operation(value: u32) -> Option<wgpu::StencilOperation> {
    use wgpu::StencilOperation::*;
    Some(match value {
        KEEP => Keep,
        0 => Zero,
        0x1e01 => Replace,
        0x1e02 => IncrementClamp,
        0x1e03 => DecrementClamp,
        0x150a => Invert,
        0x8507 => IncrementWrap,
        0x8508 => DecrementWrap,
        _ => return None,
    })
}
