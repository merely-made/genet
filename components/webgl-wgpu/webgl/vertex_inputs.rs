// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::formats::half_to_float;
use super::vertex_arrays::packed_type;
use super::*;
use crate::shader::VertexScalar;
use wgpu::util::{BufferInitDescriptor, DeviceExt};

mod expansion;
mod streams;

pub(super) struct VertexInput {
    buffer: wgpu::Buffer,
}

impl VertexInput {
    pub(super) fn bind(&self, slot: usize, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_vertex_buffer(slot as u32, self.buffer.slice(..));
    }
}

pub(super) struct IndexedInput {
    pub(super) max_vertex: u64,
    pub(super) count: u32,
    buffer: wgpu::Buffer,
    pub(super) format: wgpu::IndexFormat,
    offset: u64,
}

impl IndexedInput {
    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, instances: u32) {
        pass.set_index_buffer(self.buffer.slice(self.offset..), self.format);
        pass.draw_indexed(0..self.count, 0, 0..instances);
    }
}

impl WebGlContext {
    pub(super) fn resolve_indexed_input(
        &self,
        mode: PrimitiveMode,
        ty: IndexType,
        count: u32,
        offset: u64,
    ) -> Result<Option<IndexedInput>, WebGlError> {
        let width = match ty {
            IndexType::UnsignedByte => 1,
            IndexType::UnsignedShort => 2,
            IndexType::UnsignedInt => 4,
        };
        if offset % width != 0 {
            return Err(WebGlError::InvalidOperation);
        }
        let id = self
            .vertex_array()
            .element_buffer
            .ok_or(WebGlError::InvalidOperation)?;
        if self.feedback.bound_output(id) {
            return Err(WebGlError::InvalidOperation);
        }
        let buffer = self.buffers.get(&id).ok_or(WebGlError::InvalidOperation)?;
        let end = offset
            .checked_add(u64::from(count) * width)
            .ok_or(WebGlError::InvalidOperation)?;
        if end > buffer.byte_len {
            return Err(WebGlError::InvalidOperation);
        }
        let bytes = buffer.cpu_bytes(&self.canvas, offset..end)?;
        let indices = bytes
            .iter()
            .flat_map(|bytes| bytes.chunks_exact(width as usize))
            .map(|bytes| match ty {
                IndexType::UnsignedByte => u32::from(bytes[0]),
                IndexType::UnsignedShort => u32::from(u16::from_ne_bytes([bytes[0], bytes[1]])),
                IndexType::UnsignedInt => u32::from_ne_bytes(bytes.try_into().expect("u32 index")),
            });
        let restart = match ty {
            IndexType::UnsignedByte => u32::from(u8::MAX),
            IndexType::UnsignedShort => u32::from(u16::MAX),
            IndexType::UnsignedInt => u32::MAX,
        };
        let restart_enabled = self.profile == Profile::WebGl2;
        if mode.needs_index_expansion() {
            let indices = indices
                .map(|index| (!restart_enabled || index != restart).then_some(index))
                .chain(std::iter::repeat_n(Some(0), if bytes.is_none() { count as usize } else { 0 }));
            return self.expand_indices(mode, count, indices);
        }
        let max_vertex = indices
            .clone()
            .filter(|&index| !restart_enabled || index != restart)
            .max()
            .unwrap_or(0) as u64;
        let has_restart = restart_enabled && indices.clone().any(|index| index == restart);
        let strip = matches!(
            mode,
            PrimitiveMode::LineStrip | PrimitiveMode::TriangleStrip
        );
        let widen_strip = strip
            && !restart_enabled
            && ty == IndexType::UnsignedShort
            && max_vertex == u64::from(u16::MAX);
        let format = if ty == IndexType::UnsignedInt || widen_strip {
            wgpu::IndexFormat::Uint32
        } else {
            wgpu::IndexFormat::Uint16
        };
        if ty != IndexType::UnsignedByte && !widen_strip && (strip || !has_restart) {
            return Ok(Some(IndexedInput {
                max_vertex,
                count,
                buffer: buffer.buffer.clone(),
                format,
                offset,
            }));
        }
        let output_width = if format == wgpu::IndexFormat::Uint32 {
            4
        } else {
            2
        };
        let size = u64::from(count) * output_width;
        if size > self.canvas.device.limits().max_buffer_size {
            return Err(WebGlError::InvalidOperation);
        }
        let mut converted = Vec::with_capacity(size as usize);
        if bytes.is_none() {
            converted.resize(size as usize, 0);
        } else if strip {
            for index in indices {
                let index = if restart_enabled && index == restart {
                    u32::from(u16::MAX)
                } else {
                    index
                };
                append_index(&mut converted, index, format);
            }
        } else {
            let mut primitive = [0; 3];
            let mut cursor = 0;
            let corners = match mode {
                PrimitiveMode::Points => 1,
                PrimitiveMode::Lines => 2,
                PrimitiveMode::Triangles => 3,
                _ => unreachable!("non-list modes use their native strip restart"),
            };
            // A list restart discards its incomplete primitive.
            for index in indices {
                if restart_enabled && index == restart {
                    cursor = 0;
                    continue;
                }
                primitive[cursor] = index;
                cursor += 1;
                if cursor == corners {
                    for &index in &primitive[..corners] {
                        append_index(&mut converted, index, format);
                    }
                    cursor = 0;
                }
            }
        }
        if converted.is_empty() {
            return Ok(None);
        }
        let count = (converted.len() as u64 / output_width) as u32;
        let buffer = self
            .canvas
            .device
            .create_buffer_init(&BufferInitDescriptor {
                label: Some("WebGL widened or restarted indices"),
                contents: &converted,
                usage: wgpu::BufferUsages::INDEX,
            });
        Ok(Some(IndexedInput {
            max_vertex,
            count,
            buffer,
            format,
            offset: 0,
        }))
    }
}

fn append_index(bytes: &mut Vec<u8>, index: u32, format: wgpu::IndexFormat) {
    match format {
        wgpu::IndexFormat::Uint16 => bytes.extend_from_slice(&(index as u16).to_ne_bytes()),
        wgpu::IndexFormat::Uint32 => bytes.extend_from_slice(&index.to_ne_bytes()),
    }
}

fn attribute_words(source: &[u8], attrib: VertexAttribState, scalar: usize) -> [u32; 4] {
    if attrib.scalar == VertexScalar::Float {
        return float_components(source, attrib, scalar).map(f32::to_bits);
    }
    let mut values = [0, 0, 0, 1];
    for (value, bytes) in values.iter_mut().zip(source.chunks_exact(scalar)) {
        *value = match attrib.ty {
            0x1400 => i32::from(bytes[0] as i8) as u32,
            0x1401 => u32::from(bytes[0]),
            0x1402 => i32::from(i16::from_ne_bytes([bytes[0], bytes[1]])) as u32,
            0x1403 => u32::from(u16::from_ne_bytes([bytes[0], bytes[1]])),
            0x1404 | 0x1405 => {
                u32::from_ne_bytes(bytes.try_into().expect("integer has four bytes"))
            },
            _ => unreachable!("integer vertex format was validated"),
        };
    }
    values
}

fn float_components(source: &[u8], attrib: VertexAttribState, scalar: usize) -> [f32; 4] {
    let mut values = [0.0, 0.0, 0.0, 1.0];
    if packed_type(attrib.ty) {
        let word = u32::from_ne_bytes(source.try_into().expect("packed type is four bytes"));
        for (value, (shift, bits)) in values
            .iter_mut()
            .zip([(0, 10), (10, 10), (20, 10), (30, 2)])
        {
            let raw = (word >> shift) & ((1 << bits) - 1);
            *value = integer_component(raw, bits, attrib.ty == 0x8d9f, attrib.normalized);
        }
    } else {
        for (value, bytes) in values.iter_mut().zip(source.chunks_exact(scalar)) {
            *value = float_component(bytes, attrib.ty, attrib.normalized);
        }
    }
    values
}

fn float_component(bytes: &[u8], ty: u32, normalized: bool) -> f32 {
    match ty {
        0x1400 | 0x1401 => integer_component(u32::from(bytes[0]), 8, ty == 0x1400, normalized),
        0x1402 | 0x1403 => {
            let word = u16::from_ne_bytes([bytes[0], bytes[1]]);
            integer_component(u32::from(word), 16, ty == 0x1402, normalized)
        },
        0x1404 | 0x1405 => {
            let word = u32::from_ne_bytes(bytes.try_into().expect("integer has four bytes"));
            integer_component(word, 32, ty == 0x1404, normalized)
        },
        0x1406 => f32::from_ne_bytes(bytes.try_into().expect("float has four bytes")),
        0x140b => half_to_float(u16::from_ne_bytes([bytes[0], bytes[1]])),
        _ => unreachable!("attribute format was validated"),
    }
}

fn integer_component(raw: u32, bits: u32, signed: bool, normalized: bool) -> f32 {
    if signed {
        let shift = 32 - bits;
        let value = ((raw << shift) as i32 >> shift) as f32;
        if normalized {
            (value / ((1u32 << (bits - 1)) - 1) as f32).max(-1.0)
        } else {
            value
        }
    } else if normalized {
        raw as f32 / (u32::MAX >> (32 - bits)) as f32
    } else {
        raw as f32
    }
}
