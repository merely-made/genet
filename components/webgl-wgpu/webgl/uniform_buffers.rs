// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::num::NonZeroU64;

use super::*;
use webgl_api::{Reply, UniformBlockCommand, UniformValue};
use webgl_essl::reflect::UniformBlockBinding;
use webgl_essl::validate::UniformVectorLimits;

pub(super) const TARGET: u32 = 0x8a11;
pub(super) const BUFFER_BINDING: u32 = 0x8a28;
pub(super) const BUFFER_START: u32 = 0x8a29;
pub(super) const BUFFER_SIZE: u32 = 0x8a2a;
pub(super) const ACTIVE_BLOCKS: u32 = 0x8a36;
const UNIFORM_TYPE: u32 = 0x8a37;
const UNIFORM_SIZE: u32 = 0x8a38;
const UNIFORM_BLOCK_INDEX: u32 = 0x8a3a;
const UNIFORM_OFFSET: u32 = 0x8a3b;
const UNIFORM_ARRAY_STRIDE: u32 = 0x8a3c;
const UNIFORM_MATRIX_STRIDE: u32 = 0x8a3d;
const UNIFORM_IS_ROW_MAJOR: u32 = 0x8a3e;
// Binding points are WebGL state, independent of shader descriptor numbers.
const BINDING_POINTS: u32 = 24;

#[derive(Default)]
pub(super) struct UniformBuffers {
    pub(super) generic: Option<WebGlBufferId>,
    indexed: HashMap<u32, IndexedBinding>,
}

#[derive(Clone, Copy)]
struct IndexedBinding {
    buffer: WebGlBufferId,
    range: Option<(u64, u64)>,
}

pub(super) struct UniformBlockResource {
    pub(super) binding: u32,
    pub(super) buffer: wgpu::Buffer,
    pub(super) offset: u64,
    pub(super) size: NonZeroU64,
    pub(super) vertex: bool,
}

impl UniformBuffers {
    pub(super) fn detach(&mut self, buffer: WebGlBufferId) {
        if self.generic == Some(buffer) {
            self.generic = None;
        }
        self.indexed.retain(|_, slot| slot.buffer != buffer);
    }

    pub(super) fn references(&self, buffer: WebGlBufferId) -> bool {
        self.generic == Some(buffer) || self.indexed.values().any(|slot| slot.buffer == buffer)
    }
}

fn default_block_budget(limits: &wgpu::Limits) -> u64 {
    limits
        .max_uniform_buffer_binding_size
        .min(limits.max_buffer_size)
        .min(u64::from(u32::MAX))
}

pub(super) fn default_uniform_limits(limits: &wgpu::Limits) -> UniformVectorLimits {
    // A logical vector may occupy four independent padded scalar-array
    // elements (16 bytes each). Both stages can fill their budget without
    // relying on any names being shared in their single linked block.
    let vectors_per_stage = (default_block_budget(limits) / (2 * 4 * 16)) as u32;
    UniformVectorLimits {
        vertex: vectors_per_stage,
        fragment: vectors_per_stage,
    }
}

fn stage_block_limit(limits: &wgpu::Limits) -> u32 {
    // A program can use its default uniform block alongside all these slots.
    // Integer sampler companions consume further physical slots at link time.
    limits
        .max_uniform_buffers_per_shader_stage
        .saturating_sub(1)
        .min(12)
}

fn block_size_limit(limits: &wgpu::Limits) -> u64 {
    limits.max_uniform_buffer_binding_size.min(64 * 1024)
}

fn combined_block_limit(limits: &wgpu::Limits) -> u32 {
    (stage_block_limit(limits) * 2).min(limits.max_bindings_per_bind_group)
}

pub(super) fn validate_uniform_blocks(
    device: &wgpu::Device,
    reflection: &ProgramReflection,
) -> Result<(), &'static str> {
    let limits = device.limits();
    if u64::from(reflection.uniform_block_size) > default_block_budget(&limits) {
        return Err("program link failed: default uniform block exceeds the device limit");
    }
    if reflection.uniform_blocks.is_empty() {
        return Ok(());
    }
    // Group zero already contains the default setter block and a uniform
    // companion for each integer sampler. Those also use physical stage slots.
    let reserved = usize::from(reflection.uniform_block_size != 0)
        + reflection
            .samplers
            .iter()
            .filter(|sampler| samplers::integer_class(sampler.kind.class))
            .count();
    let vertex = reflection
        .uniform_blocks
        .iter()
        .filter(|block| block.referenced_by_vertex)
        .count();
    let fragment = reflection
        .uniform_blocks
        .iter()
        .filter(|block| block.referenced_by_fragment)
        .count();
    if vertex.max(fragment) > stage_block_limit(&limits) as usize
        || vertex.max(fragment) + reserved > limits.max_uniform_buffers_per_shader_stage as usize
        || reflection.uniform_blocks.iter().any(|block| {
            block.shader_binding >= limits.max_bindings_per_bind_group
                || u64::from(block.byte_size) > block_size_limit(&limits)
        })
    {
        return Err("program link failed: uniform blocks exceed device limits");
    }
    Ok(())
}

impl WebGlContext {
    pub(super) fn uniform_buffer_parameter(&self, pname: u32) -> Option<Reply> {
        let limits = self.canvas.device.limits();
        let value = match pname {
            BUFFER_BINDING => {
                return Some(vertex_arrays::buffer_binding(self.uniform_buffers.generic));
            },
            0x8a2b | 0x8a2d => i64::from(stage_block_limit(&limits)),
            0x8a2e => i64::from(combined_block_limit(&limits)),
            0x8a2f => i64::from(BINDING_POINTS),
            0x8a30 => block_size_limit(&limits) as i64,
            0x8a34 => i64::from(limits.min_uniform_buffer_offset_alignment.max(4)),
            _ => return None,
        };
        Some(Reply::Int(value))
    }

    pub(super) fn bind_uniform_buffer(
        &mut self,
        index: u32,
        buffer: ObjectId,
        range: Option<(i64, i64)>,
    ) -> Result<(), WebGlError> {
        let limits = self.canvas.device.limits();
        if index >= BINDING_POINTS {
            return Err(WebGlError::InvalidValue);
        }
        let buffer = self
            .optional_object(buffer, ObjectKind::Buffer)?
            .map(WebGlBufferId);
        if let Some(buffer) = buffer {
            let range = range
                .map(|(offset, size)| {
                    let alignment = i64::from(limits.min_uniform_buffer_offset_alignment.max(4));
                    if offset < 0 || size <= 0 || offset % alignment != 0 {
                        return Err(WebGlError::InvalidValue);
                    }
                    let bytes = self
                        .buffers
                        .get(&buffer)
                        .map_or(0, |buffer| buffer.byte_len);
                    if offset
                        .checked_add(size)
                        .is_none_or(|end| end as u64 > bytes)
                    {
                        return Err(WebGlError::InvalidValue);
                    }
                    Ok((offset as u64, size as u64))
                })
                .transpose()?;
            self.set_buffer_type(BufferTarget::UniformBuffer, buffer)?;
            self.uniform_buffers
                .indexed
                .insert(index, IndexedBinding { buffer, range });
        } else {
            self.uniform_buffers.indexed.remove(&index);
        }
        self.uniform_buffers.generic = buffer;
        Ok(())
    }

    pub(super) fn indexed_uniform_parameter(
        &self,
        pname: u32,
        index: u32,
    ) -> Result<Reply, WebGlError> {
        if index >= BINDING_POINTS {
            return Err(WebGlError::InvalidValue);
        }
        let binding = self.uniform_buffers.indexed.get(&index);
        let (offset, size) = binding.and_then(|binding| binding.range).unwrap_or((0, 0));
        Ok(match pname {
            BUFFER_BINDING => vertex_arrays::buffer_binding(binding.map(|binding| binding.buffer)),
            BUFFER_START => Reply::Int(offset as i64),
            BUFFER_SIZE => Reply::Int(size as i64),
            _ => return Err(WebGlError::InvalidEnum),
        })
    }

    pub(super) fn resolve_uniform_blocks(
        &self,
        reflection: &ProgramReflection,
        bindings: &[u32],
    ) -> Result<Vec<UniformBlockResource>, WebGlError> {
        let invalid = WebGlError::InvalidOperation;
        reflection
            .uniform_blocks
            .iter()
            .zip(bindings)
            .map(|(block, slot)| {
                let binding = self.uniform_buffers.indexed.get(slot).ok_or(invalid)?;
                let buffer = self.buffers.get(&binding.buffer).ok_or(invalid)?;
                let (offset, length) = binding.range.unwrap_or((0, buffer.byte_len));
                let size = NonZeroU64::new(u64::from(block.byte_size)).ok_or(invalid)?;
                if self.feedback.bound_output(binding.buffer)
                    || length < size.get()
                    || offset
                        .checked_add(size.get())
                        .is_none_or(|end| end > buffer.byte_len)
                {
                    return Err(invalid);
                }
                Ok(UniformBlockResource {
                    binding: block.shader_binding,
                    buffer: buffer.buffer.clone(),
                    offset,
                    size,
                    vertex: block.referenced_by_vertex,
                })
            })
            .collect()
    }
}

impl WebGlContext {
    pub(super) fn uniform_block_command(
        &mut self,
        command: UniformBlockCommand,
    ) -> Result<Reply, WebGlError> {
        if self.profile != Profile::WebGl2 {
            return Err(WebGlError::InvalidOperation);
        }
        use UniformBlockCommand::*;
        let object = match &command {
            Indices { program, .. }
            | Uniforms { program, .. }
            | Index { program, .. }
            | Parameter { program, .. }
            | Name { program, .. }
            | Binding { program, .. } => *program,
        };
        let id = WebGlProgramId(self.require_object(object, ObjectKind::Program)?);
        let program = self
            .programs
            .get_mut(&id)
            .ok_or(WebGlError::InvalidOperation)?;
        let reflection = program
            .reflection
            .as_ref()
            .ok_or(WebGlError::InvalidOperation)?;
        Ok(match command {
            Indices { names, .. } => {
                let known = reflection
                    .active_uniforms
                    .iter()
                    .map(|uniform| &uniform.name)
                    .chain(
                        reflection
                            .block_uniforms
                            .iter()
                            .map(|uniform| &uniform.name),
                    );
                Reply::UIntList(
                    names
                        .iter()
                        .map(|name| matching_index(known.clone(), name))
                        .collect(),
                )
            },
            Uniforms { indices, pname, .. } => {
                active_uniform_parameters(reflection, &indices, pname)?
            },
            Index { name, .. } => Reply::Int(i64::from(matching_index(
                reflection.uniform_blocks.iter().map(|block| &block.name),
                &name,
            ))),
            Parameter { index, pname, .. } => {
                let block = uniform_block(reflection, index)?;
                let binding = program.uniform_block_bindings[index as usize];
                match pname {
                    0x8a3f => Reply::Int(i64::from(binding)),
                    0x8a40 => Reply::Int(i64::from(block.byte_size)),
                    0x8a42 => Reply::Int(block.uniform_indices.len() as i64),
                    0x8a43 => Reply::UIntList(block.uniform_indices.clone()),
                    0x8a44 => Reply::Bool(block.referenced_by_vertex),
                    0x8a46 => Reply::Bool(block.referenced_by_fragment),
                    _ => return Err(WebGlError::InvalidEnum),
                }
            },
            Name { index, .. } => Reply::Text(uniform_block(reflection, index)?.name.clone()),
            Binding { index, binding, .. } => {
                uniform_block(reflection, index)?;
                if binding >= BINDING_POINTS {
                    return Err(WebGlError::InvalidValue);
                }
                program.uniform_block_bindings[index as usize] = binding;
                Reply::None
            },
        })
    }
}

fn matching_index<'a>(mut known: impl Iterator<Item = &'a String>, name: &str) -> u32 {
    known
        .position(|item| item == name || item.strip_suffix("[0]") == Some(name))
        .map_or(u32::MAX, |index| index as u32)
}

fn uniform_block(
    reflection: &ProgramReflection,
    index: u32,
) -> Result<&UniformBlockBinding, WebGlError> {
    reflection
        .uniform_blocks
        .get(index as usize)
        .ok_or(WebGlError::InvalidValue)
}

fn active_uniform_parameters(
    reflection: &ProgramReflection,
    indices: &[u32],
    pname: u32,
) -> Result<Reply, WebGlError> {
    if !matches!(
        pname,
        UNIFORM_TYPE
            | UNIFORM_SIZE
            | UNIFORM_BLOCK_INDEX
            | UNIFORM_OFFSET
            | UNIFORM_ARRAY_STRIDE
            | UNIFORM_MATRIX_STRIDE
            | UNIFORM_IS_ROW_MAJOR
    ) {
        return Err(WebGlError::InvalidEnum);
    }
    let default_count = reflection.active_uniforms.len();
    let values = indices
        .iter()
        .map(|&index| {
            let index = index as usize;
            if let Some(uniform) = reflection.active_uniforms.get(index) {
                return Ok(match pname {
                    UNIFORM_TYPE => parameters::variable_type(uniform.kind)? as i32,
                    UNIFORM_SIZE => uniform.size as i32,
                    UNIFORM_IS_ROW_MAJOR => 0,
                    _ => -1,
                });
            }
            let uniform = reflection
                .block_uniforms
                .get(index - default_count)
                .ok_or(WebGlError::InvalidValue)?;
            Ok(match pname {
                UNIFORM_TYPE => parameters::variable_type(uniform.kind)? as i32,
                UNIFORM_SIZE => uniform.size as i32,
                UNIFORM_BLOCK_INDEX => uniform.block_index as i32,
                UNIFORM_OFFSET => uniform.byte_offset as i32,
                UNIFORM_ARRAY_STRIDE => uniform.array_stride.unwrap_or(0) as i32,
                UNIFORM_MATRIX_STRIDE => uniform.matrix_stride.unwrap_or(0) as i32,
                UNIFORM_IS_ROW_MAJOR => i32::from(uniform.row_major),
                _ => unreachable!("validated uniform parameter"),
            })
        })
        .collect::<Result<Vec<i32>, WebGlError>>()?;
    Ok(Reply::Uniform(if pname == UNIFORM_IS_ROW_MAJOR {
        UniformValue::Bool(values.into_iter().map(|value| value != 0).collect())
    } else {
        UniformValue::Int(values)
    }))
}
