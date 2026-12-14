// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::mem::size_of;

use super::pipeline::f32_slice_to_bytes;
use super::*;
use crate::shader::UniformReflection;
use webgl_api::{Command, UniformList, UniformValue};

mod unsigned;

const FLOAT_KINDS: [UniformKind; 4] = [
    UniformKind::Float32,
    UniformKind::Float32x2,
    UniformKind::Float32x3,
    UniformKind::Float32x4,
];
const INT_KINDS: [UniformKind; 4] = [
    UniformKind::Int,
    UniformKind::Int2,
    UniformKind::Int3,
    UniformKind::Int4,
];
const BOOL_KINDS: [UniformKind; 4] = [
    UniformKind::Bool,
    UniformKind::Bool2,
    UniformKind::Bool3,
    UniformKind::Bool4,
];

struct UniformElement {
    kind: UniformKind,
    offset: usize,
    size: usize,
    matrix_stride: Option<usize>,
    remaining: Option<usize>,
}

impl UniformElement {
    fn at(uniform: &UniformReflection, element: u32) -> Option<Self> {
        if element >= uniform.array_length.unwrap_or(1) {
            return None;
        }
        let stride = uniform.array_stride.unwrap_or(0) as usize;
        Some(Self {
            kind: uniform.kind,
            offset: uniform.block_offset as usize + element as usize * stride,
            size: uniform.array_stride.unwrap_or(uniform.block_size) as usize,
            matrix_stride: uniform.matrix_stride.map(|stride| stride as usize),
            remaining: uniform
                .array_length
                .map(|length| (length - element) as usize),
        })
    }
}

impl WebGlContext {
    fn checked_uniform(&self, id: ObjectId) -> Result<Option<WebGlUniformLocation>, WebGlError> {
        if id == ObjectId::NULL {
            return Ok(None);
        }
        let location = self.live_uniform(id)?;
        if self.current_program != Some(location.program) {
            return Err(WebGlError::InvalidOperation);
        }
        Ok(Some(location))
    }

    pub(super) fn get_uniform(
        &self,
        program_id: WebGlProgramId,
        handle: ObjectId,
    ) -> Result<UniformValue, WebGlError> {
        let location = self.live_uniform(handle)?;
        if location.program != program_id {
            return Err(WebGlError::InvalidOperation);
        }
        let program = self.programs.get(&program_id).ok_or(WebGlError::InvalidOperation)?;
        let (index, element) = match location.slot {
            UniformSlot::BlockMember { index, element } => (index, element),
            UniformSlot::Sampler { index, .. } => {
                let unit = program
                    .sampler_texture_units
                    .get(index as usize)
                    .ok_or(WebGlError::InvalidOperation)?;
                return Ok(UniformValue::Int(vec![unit.unwrap_or(0) as i32]));
            },
        };
        let member = program
            .reflection
            .as_ref()
            .and_then(|reflection| reflection.uniforms.get(index as usize))
            .and_then(|member| UniformElement::at(member, element))
            .ok_or(WebGlError::InvalidOperation)?;
        let (rows, columns) = member.kind.block_shape();
        let row_bytes = rows as usize * size_of::<i32>();
        let stride = member.matrix_stride.unwrap_or(row_bytes);
        let mut words = Vec::with_capacity((rows * columns) as usize);
        for column in 0..columns as usize {
            let start = member.offset + column * stride;
            let bytes = program
                .uniform_block_bytes
                .get(start..start + row_bytes)
                .ok_or(WebGlError::InvalidOperation)?;
            words.extend_from_slice(bytes.as_chunks::<4>().0);
        }
        Ok(if BOOL_KINDS.contains(&member.kind) {
            UniformValue::Bool(
                words
                    .into_iter()
                    .map(|word| i32::from_ne_bytes(word) != 0)
                    .collect(),
            )
        } else if INT_KINDS.contains(&member.kind) {
            UniformValue::Int(words.into_iter().map(i32::from_ne_bytes).collect())
        } else if unsigned::UINT_KINDS.contains(&member.kind) {
            UniformValue::UInt(words.into_iter().map(u32::from_ne_bytes).collect())
        } else {
            UniformValue::Float(words.into_iter().map(f32::from_ne_bytes).collect())
        })
    }

    pub(super) fn dispatch_int_uniform(&mut self, command: Command) -> Result<(), WebGlError> {
        use Command::*;
        match command {
            Uniform1i { location, value } => self.set_int_uniform(location, 1, &[value]),
            Uniform2i { location, values } => self.set_int_uniform(location, 2, &values),
            Uniform3i { location, values } => self.set_int_uniform(location, 3, &values),
            Uniform4i { location, values } => self.set_int_uniform(location, 4, &values),
            Uniform1iv { location, data } => self.set_int_list(location, 1, data),
            Uniform2iv { location, data } => self.set_int_list(location, 2, data),
            Uniform3iv { location, data } => self.set_int_list(location, 3, data),
            Uniform4iv { location, data } => self.set_int_list(location, 4, data),
            _ => unreachable!("only signed integer uniform commands reach this dispatcher"),
        }
    }

    fn set_int_uniform(
        &mut self,
        handle: ObjectId,
        rows: usize,
        values: &[i32],
    ) -> Result<(), WebGlError> {
        if let Some(location) = self.checked_uniform(handle)? {
            self.store_int_values(location, rows, values)?;
        }
        Ok(())
    }

    fn set_int_list(
        &mut self,
        handle: ObjectId,
        rows: usize,
        data: UniformList<i32>,
    ) -> Result<(), WebGlError> {
        let Some(location) = self.checked_uniform(handle)? else {
            return Ok(());
        };
        self.store_int_values(location, rows, uniform_list_slice(&data)?)
    }

    fn store_int_values(
        &mut self,
        location: WebGlUniformLocation,
        rows: usize,
        values: &[i32],
    ) -> Result<(), WebGlError> {
        if values.is_empty() || !values.len().is_multiple_of(rows) {
            return Err(WebGlError::InvalidValue);
        }
        if let UniformSlot::Sampler { index, remaining } = location.slot {
            if rows != 1 || (remaining.is_none() && values.len() != 1) {
                return Err(WebGlError::InvalidOperation);
            }
            let values = &values[..values.len().min(remaining.unwrap_or(1) as usize)];
            if values.iter().any(|&v| v < 0 || v as u32 >= self.texture_image_units()) {
                return Err(WebGlError::InvalidValue);
            }
            for (offset, &v) in values.iter().enumerate() {
                let slot = UniformSlot::Sampler { index: index + offset as u32, remaining: None };
                self.uniform1i(WebGlUniformLocation { slot, ..location }, v);
            }
            return Ok(());
        }
        let bytes: Vec<u8> = values
            .iter()
            .flat_map(|value| value.to_ne_bytes())
            .collect();
        self.store_uniform_values(location, INT_KINDS[rows - 1], &bytes, rows, 1);
        Ok(())
    }

    pub(super) fn dispatch_float_uniform(&mut self, command: Command) -> Result<(), WebGlError> {
        use Command::*;
        use UniformKind::*;
        match command {
            Uniform1f { location, value } => self.set_float_uniform(location, Float32, &[value], 1),
            Uniform2f { location, values } => {
                self.set_float_uniform(location, Float32x2, &values, 2)
            },
            Uniform3f { location, values } => {
                self.set_float_uniform(location, Float32x3, &values, 3)
            },
            Uniform4f { location, values } => {
                self.set_float_uniform(location, Float32x4, &values, 4)
            },
            Uniform1fv { location, data } => self.set_float_list(location, Float32, data, false),
            Uniform2fv { location, data } => self.set_float_list(location, Float32x2, data, false),
            Uniform3fv { location, data } => self.set_float_list(location, Float32x3, data, false),
            Uniform4fv { location, data } => self.set_float_list(location, Float32x4, data, false),
            UniformMatrix2fv {
                location,
                transpose,
                data,
            } => self.set_float_list(location, Matrix2, data, transpose),
            UniformMatrix3fv {
                location,
                transpose,
                data,
            } => self.set_float_list(location, Matrix3, data, transpose),
            UniformMatrix4fv {
                location,
                transpose,
                data,
            } => self.set_float_list(location, Matrix4, data, transpose),
            UniformMatrix2x3fv {
                location,
                transpose,
                data,
            } => self.set_float_list(location, Matrix2x3, data, transpose),
            UniformMatrix2x4fv {
                location,
                transpose,
                data,
            } => self.set_float_list(location, Matrix2x4, data, transpose),
            UniformMatrix3x2fv {
                location,
                transpose,
                data,
            } => self.set_float_list(location, Matrix3x2, data, transpose),
            UniformMatrix3x4fv {
                location,
                transpose,
                data,
            } => self.set_float_list(location, Matrix3x4, data, transpose),
            UniformMatrix4x2fv {
                location,
                transpose,
                data,
            } => self.set_float_list(location, Matrix4x2, data, transpose),
            UniformMatrix4x3fv {
                location,
                transpose,
                data,
            } => self.set_float_list(location, Matrix4x3, data, transpose),
            _ => unreachable!("only the float uniform command family reaches this dispatcher"),
        }
    }

    fn set_float_uniform(
        &mut self,
        handle: ObjectId,
        kind: UniformKind,
        values: &[f32],
        rows: usize,
    ) -> Result<(), WebGlError> {
        if let Some(location) = self.checked_uniform(handle)? {
            let bytes = f32_slice_to_bytes(values);
            self.store_uniform_values(location, kind, &bytes, rows, 1);
        }
        Ok(())
    }

    fn set_float_list(
        &mut self,
        handle: ObjectId,
        kind: UniformKind,
        data: UniformList<f32>,
        transpose: bool,
    ) -> Result<(), WebGlError> {
        let (rows, columns) = kind.block_shape();
        let (rows, columns) = (rows as usize, columns as usize);
        if rows != columns && columns > 1 && self.profile != Profile::WebGl2 {
            return Err(WebGlError::InvalidOperation);
        }
        let Some(location) = self.checked_uniform(handle)? else {
            return Ok(());
        };
        let values = uniform_list_slice(&data)?;
        if (transpose && self.profile == Profile::WebGl1)
            || values.is_empty()
            || !values.len().is_multiple_of(rows * columns)
        {
            return Err(WebGlError::InvalidValue);
        }
        let bytes = if transpose {
            let mut bytes = Vec::with_capacity(std::mem::size_of_val(values));
            for matrix in values.chunks_exact(rows * columns) {
                for column in 0..columns {
                    for row in 0..rows {
                        bytes.extend_from_slice(&matrix[row * columns + column].to_ne_bytes());
                    }
                }
            }
            bytes
        } else {
            f32_slice_to_bytes(values)
        };
        self.store_uniform_values(location, kind, &bytes, rows, columns);
        Ok(())
    }

    fn store_uniform_values(
        &mut self,
        location: WebGlUniformLocation,
        kind: UniformKind,
        bytes: &[u8],
        rows: usize,
        columns: usize,
    ) {
        let bool_kind = (columns == 1).then(|| BOOL_KINDS[rows - 1]);
        self.write_block_member_with(location, kind, bool_kind, bytes, |block, member, bytes| {
            let row_bytes = rows * size_of::<i32>();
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
                    let source = &bytes[input..input + row_bytes];
                    let target = &mut block[output..output + row_bytes];
                    if bool_kind == Some(member.kind) {
                        let source_is_float = FLOAT_KINDS.contains(&kind);
                        for (source, target) in source
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .zip(target.as_chunks_mut::<4>().0)
                        {
                            let nonzero = if source_is_float {
                                f32::from_ne_bytes(*source) != 0.0
                            } else {
                                i32::from_ne_bytes(*source) != 0
                            };
                            *target = i32::from(nonzero).to_ne_bytes();
                        }
                    } else {
                        target.copy_from_slice(source);
                    }
                }
            }
            true
        });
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
        self.write_block_member_with(
            location,
            expected_kind,
            None,
            bytes,
            |buffer, uniform, bytes| {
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
            },
        );
    }

    fn write_matrix_member(
        &mut self,
        location: WebGlUniformLocation,
        expected_kind: UniformKind,
        bytes: &[u8],
        columns: usize,
        rows: usize,
    ) {
        self.write_block_member_with(
            location,
            expected_kind,
            None,
            bytes,
            |buffer, uniform, bytes| {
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
                if stride < column_bytes
                    || bytes.len() != payload_bytes
                    || member_bytes > uniform.size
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
            },
        );
    }

    fn write_block_member_with(
        &mut self,
        location: WebGlUniformLocation,
        expected_kind: UniformKind,
        bool_kind: Option<UniformKind>,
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
        let Some(element) = UniformElement::at(uniform, element) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        if element.kind != expected_kind && bool_kind != Some(element.kind) {
            self.record_error(WebGlError::InvalidOperation);
            return;
        }
        if !writer(&mut program.uniform_block_bytes, element, bytes) {
            self.record_error(WebGlError::InvalidOperation);
        }
    }

    pub fn uniform1i(&mut self, location: WebGlUniformLocation, value: i32) {
        if matches!(location.slot, UniformSlot::BlockMember { .. }) {
            self.store_uniform_values(location, UniformKind::Int, &value.to_ne_bytes(), 1, 1);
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
        if value < 0 || value as u32 >= self.texture_image_units() {
            self.record_error(WebGlError::InvalidValue);
            return;
        }
        let UniformSlot::Sampler { index, .. } = location.slot else {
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
        if reflection.samplers.get(index as usize).is_none() {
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

fn uniform_list_slice<T>(data: &UniformList<T>) -> Result<&[T], WebGlError> {
    let offset = usize::try_from(data.src_offset).map_err(|_| WebGlError::InvalidValue)?;
    let available = data.values.get(offset..).ok_or(WebGlError::InvalidValue)?;
    if data.src_length == 0 {
        Ok(available)
    } else {
        available
            .get(..data.src_length as usize)
            .ok_or(WebGlError::InvalidValue)
    }
}
