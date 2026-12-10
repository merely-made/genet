// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::mem::size_of;

use super::pipeline::f32_slice_to_bytes;
use super::*;
use webgl_api::Command;

struct UniformElement {
    offset: usize,
    size: usize,
    matrix_stride: Option<usize>,
    remaining: Option<usize>,
}

impl WebGlContext {
    pub(super) fn dispatch_float_uniform(&mut self, command: Command) -> Result<(), WebGlError> {
        use Command::*;
        use UniformKind::*;
        match command {
            Uniform1f { location, value } => {
                self.set_float_uniform(location, Float32, &[value], 1, 1, false)
            },
            Uniform2f { location, values } => {
                self.set_float_uniform(location, Float32x2, &values, 2, 1, false)
            },
            Uniform3f { location, values } => {
                self.set_float_uniform(location, Float32x3, &values, 3, 1, false)
            },
            Uniform4f { location, values } => {
                self.set_float_uniform(location, Float32x4, &values, 4, 1, false)
            },
            Uniform1fv { location, values } => {
                self.set_float_uniform(location, Float32, &values, 1, 1, false)
            },
            Uniform2fv { location, values } => {
                self.set_float_uniform(location, Float32x2, &values, 2, 1, false)
            },
            Uniform3fv { location, values } => {
                self.set_float_uniform(location, Float32x3, &values, 3, 1, false)
            },
            Uniform4fv { location, values } => {
                self.set_float_uniform(location, Float32x4, &values, 4, 1, false)
            },
            UniformMatrix2fv {
                location,
                transpose,
                values,
            } => self.set_float_uniform(location, Matrix2, &values, 2, 2, transpose),
            UniformMatrix3fv {
                location,
                transpose,
                values,
            } => self.set_float_uniform(location, Matrix3, &values, 3, 3, transpose),
            UniformMatrix4fv {
                location,
                transpose,
                values,
            } => self.set_float_uniform(location, Matrix4, &values, 4, 4, transpose),
            _ => unreachable!("only the float uniform command family reaches this dispatcher"),
        }
    }

    fn set_float_uniform(
        &mut self,
        handle: ObjectId,
        kind: UniformKind,
        values: &[f32],
        rows: usize,
        columns: usize,
        transpose: bool,
    ) -> Result<(), WebGlError> {
        let Some(location) = self.checked_uniform(handle)? else {
            return Ok(());
        };
        if transpose || values.is_empty() || !values.len().is_multiple_of(rows * columns) {
            return Err(WebGlError::InvalidValue);
        }
        let bytes = f32_slice_to_bytes(values);
        self.write_block_member_with(location, kind, &bytes, |block, member, bytes| {
            let row_bytes = rows * size_of::<f32>();
            let element_bytes = row_bytes * columns;
            let array_count = bytes.len() / element_bytes;
            let count = match member.remaining {
                Some(remaining) => array_count.min(remaining),
                None if array_count == 1 => 1,
                None => return false,
            };
            let matrix_stride = member.matrix_stride.unwrap_or(row_bytes);
            let used_size = (columns - 1) * matrix_stride + row_bytes;
            if count == 0
                || used_size > member.size
                || member.offset + (count - 1) * member.size + used_size > block.len()
            {
                return false;
            }
            for element in 0..count {
                for column in 0..columns {
                    let input = element * element_bytes + column * row_bytes;
                    let output = member.offset + element * member.size + column * matrix_stride;
                    block[output..output + row_bytes]
                        .copy_from_slice(&bytes[input..input + row_bytes]);
                }
            }
            true
        });
        Ok(())
    }

    pub fn uniform1f(&mut self, location: WebGlUniformLocation, x: f32) {
        self.write_block_member(location, UniformKind::Float32, &x.to_ne_bytes());
    }

    pub fn uniform2f(&mut self, location: WebGlUniformLocation, x: f32, y: f32) {
        let bytes = [x.to_ne_bytes(), y.to_ne_bytes()].concat();
        self.write_block_member(location, UniformKind::Float32x2, &bytes);
    }

    pub fn uniform3f(&mut self, location: WebGlUniformLocation, x: f32, y: f32, z: f32) {
        let bytes = [x.to_ne_bytes(), y.to_ne_bytes(), z.to_ne_bytes()].concat();
        self.write_block_member(location, UniformKind::Float32x3, &bytes);
    }

    pub fn uniform4f(&mut self, location: WebGlUniformLocation, x: f32, y: f32, z: f32, w: f32) {
        let bytes = [
            x.to_ne_bytes(),
            y.to_ne_bytes(),
            z.to_ne_bytes(),
            w.to_ne_bytes(),
        ]
        .concat();
        self.write_block_member(location, UniformKind::Float32x4, &bytes);
    }

    pub fn uniform2fv(&mut self, location: WebGlUniformLocation, value: &[f32; 2]) {
        self.write_block_member(location, UniformKind::Float32x2, &f32_slice_to_bytes(value));
    }

    pub fn uniform3fv(&mut self, location: WebGlUniformLocation, value: &[f32; 3]) {
        self.write_block_member(location, UniformKind::Float32x3, &f32_slice_to_bytes(value));
    }

    pub fn uniform4fv(&mut self, location: WebGlUniformLocation, value: &[f32; 4]) {
        self.write_block_member(location, UniformKind::Float32x4, &f32_slice_to_bytes(value));
    }

    /// Column-major mat3. Caller passes 9 floats in column-major order;
    /// the reflected WGSL column stride determines where each column lands.
    pub fn uniform_matrix3fv(&mut self, location: WebGlUniformLocation, value: &[f32; 9]) {
        let bytes = f32_slice_to_bytes(value);
        self.write_matrix_member(location, UniformKind::Matrix3, &bytes, 3, 3);
    }

    /// Column-major mat4. Caller passes 16 floats in column-major order.
    pub fn uniform_matrix4fv(&mut self, location: WebGlUniformLocation, value: &[f32; 16]) {
        let bytes = f32_slice_to_bytes(value);
        self.write_matrix_member(location, UniformKind::Matrix4, &bytes, 4, 4);
    }

    fn write_block_member(
        &mut self,
        location: WebGlUniformLocation,
        expected_kind: UniformKind,
        bytes: &[u8],
    ) {
        self.write_block_member_with(location, expected_kind, bytes, |buffer, uniform, bytes| {
            let offset = uniform.offset;
            let size = uniform.size;
            let Some(end) = offset.checked_add(bytes.len()) else {
                return false;
            };
            if bytes.len() > size || end > buffer.len() {
                return false;
            }
            buffer[offset..end].copy_from_slice(bytes);
            true
        });
    }

    fn write_matrix_member(
        &mut self,
        location: WebGlUniformLocation,
        expected_kind: UniformKind,
        bytes: &[u8],
        columns: usize,
        rows: usize,
    ) {
        self.write_block_member_with(location, expected_kind, bytes, |buffer, uniform, bytes| {
            let Some(stride) = uniform.matrix_stride else {
                return false;
            };
            let Some(column_bytes) = rows.checked_mul(std::mem::size_of::<f32>()) else {
                return false;
            };
            let Some(member_bytes) = stride.checked_mul(columns) else {
                return false;
            };
            let Some(payload_bytes) = column_bytes.checked_mul(columns) else {
                return false;
            };
            if stride < column_bytes || bytes.len() != payload_bytes || member_bytes > uniform.size
            {
                return false;
            }
            let offset = uniform.offset;
            let Some(member_end) = offset.checked_add(member_bytes) else {
                return false;
            };
            if member_end > buffer.len() {
                return false;
            }
            for column in 0..columns {
                let source_start = column * column_bytes;
                let destination_start = offset + column * stride;
                buffer[destination_start..destination_start + column_bytes]
                    .copy_from_slice(&bytes[source_start..source_start + column_bytes]);
            }
            true
        });
    }

    fn write_block_member_with(
        &mut self,
        location: WebGlUniformLocation,
        expected_kind: UniformKind,
        bytes: &[u8],
        writer: impl FnOnce(&mut [u8], UniformElement, &[u8]) -> bool,
    ) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if self.current_program != Some(location.program) {
            self.record_error(WebGlError::InvalidOperation);
            return;
        }
        let UniformSlot::BlockMember { index, element } = location.slot else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(program) = self.programs.get_mut(&location.program) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(reflection) = program.reflection.as_ref() else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(uniform) = reflection.uniforms.get(index as usize) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        if uniform.kind != expected_kind || element >= uniform.array_length.unwrap_or(1) {
            self.record_error(WebGlError::InvalidOperation);
            return;
        }
        let stride = uniform.array_stride.unwrap_or(0) as usize;
        let element = UniformElement {
            offset: uniform.block_offset as usize + element as usize * stride,
            size: uniform.array_stride.unwrap_or(uniform.block_size) as usize,
            matrix_stride: uniform.matrix_stride.map(|stride| stride as usize),
            remaining: uniform
                .array_length
                .map(|length| (length - element) as usize),
        };
        if !writer(&mut program.uniform_block_bytes, element, bytes) {
            self.record_error(WebGlError::InvalidOperation);
        }
    }

    pub fn uniform1i(&mut self, location: WebGlUniformLocation, value: i32) {
        if matches!(location.slot, UniformSlot::BlockMember { .. }) {
            self.write_block_member(location, UniformKind::Int, &value.to_ne_bytes());
            return;
        }
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if self.current_program != Some(location.program) {
            self.record_error(WebGlError::InvalidOperation);
            return;
        }
        if value < 0 || value as usize >= MAX_TEXTURE_IMAGE_UNITS {
            self.record_error(WebGlError::InvalidValue);
            return;
        }
        let UniformSlot::Sampler { index } = location.slot else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(program) = self.programs.get_mut(&location.program) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(reflection) = program.reflection.as_ref() else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(sampler) = reflection.samplers.get(index as usize) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        if sampler.kind != UniformKind::Sampler2D && sampler.kind != UniformKind::SamplerCube {
            self.record_error(WebGlError::InvalidOperation);
            return;
        }
        let Some(slot) = program.sampler_texture_units.get_mut(index as usize) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        *slot = Some(value as u32);
    }
}
