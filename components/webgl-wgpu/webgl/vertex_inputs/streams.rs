// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Map GL locations to native buffer slots. The layout cache keys on the
//! resulting fetch layout, never the VAO, data or current generic values.

use super::super::pipeline::{vertex_format, vertex_stride};
use super::super::vertex_arrays::scalar_size;
use super::*;
mod gather;
pub(in crate::webgl) use gather::Gather;

#[derive(Clone, Copy)]
struct Array<'a> {
    state: VertexAttribState,
    buffer: &'a BufferObject,
    scalar: u64,
    width: u64,
    stride: u64,
    end: u64,
}

#[derive(Clone, Copy)]
enum Source<'a> {
    Array(Array<'a>),
    Constant([u32; 4]),
}

#[derive(Clone, Copy)]
struct Column<'a> {
    location: u32,
    kind: VertexAttributeKind,
    source: Source<'a>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Stream {
    Native(WebGlBufferId, u64, bool),
    Packed(bool),
    Constant,
}

impl Column<'_> {
    fn stream(&self, direct: bool) -> Stream {
        let Source::Array(array) = self.source else {
            return Stream::Constant;
        };
        let state = array.state;
        let instance = state.divisor != 0;
        let native_type = match state.scalar {
            VertexScalar::Float => 0x1406,
            VertexScalar::Sint => 0x1404,
            VertexScalar::Uint => 0x1405,
        };
        if direct
            && state.ty == native_type
            && array.width == vertex_stride(self.kind)
            && state.divisor <= 1
            && state.offset + array.width <= array.stride
        {
            return Stream::Native(
                state.buffer.expect("validated array"),
                array.stride,
                instance,
            );
        }
        Stream::Packed(instance)
    }

    fn field(&self, offset: u64) -> wgpu::VertexAttribute {
        wgpu::VertexAttribute {
            format: vertex_format(self.kind),
            shader_location: self.location,
            offset,
        }
    }
}

impl WebGlContext {
    fn column_source(
        &self,
        index: Option<u32>,
        kind: VertexAttributeKind,
        max_vertex: u64,
        instances: u32,
    ) -> Result<Source<'_>, WebGlError> {
        let index = index.map(|i| i as usize);
        let Some(state) = index
            .map(|i| self.vertex_array().attribs[i])
            .filter(|a| a.enabled)
        else {
            return self
                .generic_vertex_words(index, kind.scalar())
                .map(Source::Constant);
        };
        let invalid = WebGlError::InvalidOperation;
        let id = state.buffer.ok_or(invalid)?;
        if state.scalar != kind.scalar() || self.feedback.bound_output(id) {
            return Err(invalid);
        }
        let buffer = self.buffers.get(&id).ok_or(invalid)?;
        let scalar = scalar_size(state.ty, self.profile).ok_or(invalid)?;
        let width = if packed_type(state.ty) {
            scalar
        } else {
            scalar * u64::from(state.size)
        };
        let stride = if state.stride == 0 {
            width
        } else {
            state.stride
        };
        let last = state.element_index(max_vertex, u64::from(instances - 1));
        let end = last
            .checked_mul(stride)
            .and_then(|offset| state.offset.checked_add(offset))
            .and_then(|start| start.checked_add(width))
            .filter(|&end| end <= buffer.byte_len)
            .ok_or(invalid)?;
        Ok(Source::Array(Array {
            state,
            buffer,
            scalar,
            width,
            stride,
            end,
        }))
    }

    pub(in crate::webgl) fn resolve_attribute_pipeline_inputs(
        &self,
        reflection: &ProgramReflection,
        locations: &[Option<u32>],
        max_vertex: u64,
        instances: u32,
        repeat_points: bool,
    ) -> Result<(Vec<AttributeBufferLayout>, Vec<VertexInput>), WebGlError> {
        if self
            .vertex_array()
            .attribs
            .iter()
            .any(|a| a.enabled && a.buffer.is_none())
        {
            return Err(WebGlError::InvalidOperation);
        }
        // Validate every source before allocating conversion buffers.
        let mut columns = Vec::with_capacity(reflection.attributes.len());
        for (attr, &index) in reflection.attributes.iter().zip(locations) {
            columns.push(Column {
                location: attr.location,
                kind: attr.kind,
                source: self.column_source(index, attr.kind, max_vertex, instances)?,
            });
        }
        if self.feedback.discard {
            return Ok((Vec::new(), Vec::new()));
        }
        let limit = self.canvas.device.limits().max_vertex_buffers as usize;
        let mut groups = group_columns(&columns, !repeat_points);
        if groups.len() > limit {
            // Preserve the zero-copy path for normal and interleaved VAOs.
            // Independent arrays beyond the slot limit share one converted
            // record per rate. Constants occupy one zero-stride record.
            groups = group_columns(&columns, false);
        }
        if groups.len() > limit {
            return Err(WebGlError::InvalidOperation);
        }
        let mut layouts = Vec::with_capacity(groups.len());
        let mut inputs = Vec::with_capacity(groups.len());
        for (stream, fields) in groups {
            let (layout, buffer) = match stream {
                Stream::Native(id, stride, per_instance) => {
                    let attributes = fields
                        .iter()
                        .map(|field| {
                            let Source::Array(array) = field.source else {
                                unreachable!()
                            };
                            field.field(array.state.offset)
                        })
                        .collect();
                    (
                        AttributeBufferLayout {
                            attributes,
                            stride,
                            per_instance,
                        },
                        self.buffers[&id].buffer.clone(),
                    )
                },
                Stream::Packed(_) | Stream::Constant => {
                    let records = match stream {
                        Stream::Packed(true) => u64::from(instances),
                        Stream::Packed(false) => max_vertex + 1,
                        _ => 1,
                    };
                    let copies = if repeat_points && stream == Stream::Packed(false) {
                        webgl_essl::lower::points::CORNERS
                    } else {
                        1
                    };
                    self.pack_columns(&fields, records, stream, copies)?
                },
            };
            layouts.push(layout);
            inputs.push(VertexInput { buffer });
        }
        Ok((layouts, inputs))
    }

    fn pack_columns(
        &self,
        columns: &[Column<'_>],
        records: u64,
        stream: Stream,
        copies: u32,
    ) -> Result<(AttributeBufferLayout, allocation::Buffer), WebGlError> {
        let mut stride = 0;
        let attributes: Vec<_> = columns
            .iter()
            .map(|column| {
                let field = column.field(stride);
                stride += vertex_stride(column.kind);
                field
            })
            .collect();
        let limits = self.canvas.device.limits();
        let size = stride
            .checked_mul(records)
            .and_then(|size| size.checked_mul(u64::from(copies)))
            .filter(|&size| {
                size <= limits.max_buffer_size
                    && stride <= u64::from(limits.max_vertex_buffer_array_stride)
            })
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(WebGlError::OutOfMemory)?;
        if self.profile == Profile::WebGl2 && stream != Stream::Constant {
            let device = &self.canvas.device;
            let buffer = allocation::buffer(
                device,
                "WebGL converted columns",
                size as u64,
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX,
            )?;
            let mut encoder = device.create_command_encoder(&Default::default());
            let mut batch = gather::Batch {
                canvas: &self.canvas,
                encoder: &mut encoder,
                output: &buffer,
                stride: (stride / 4) as u32 * copies,
                copies,
                first: 0,
                vertices: 0,
                records: 0..records,
                slot: &mut 0,
            };
            for (column, field) in columns.iter().zip(&attributes) {
                batch.column(
                    &self.gather,
                    column.source,
                    (field.offset / 4) as u32,
                    (field.format.size() / 4) as u32,
                    false,
                )?;
            }
            self.canvas.queue.enqueue(encoder.finish());
            return Ok((
                AttributeBufferLayout {
                    attributes,
                    stride,
                    per_instance: stream == Stream::Packed(true),
                },
                buffer,
            ));
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(size)
            .map_err(|_| WebGlError::OutOfMemory)?;
        bytes.resize(size, 0);
        for (column, field) in columns.iter().zip(&attributes) {
            let start = field.offset as usize;
            let end = start + field.format.size() as usize;
            self.write_column(column.source, &mut bytes, stride as usize * copies as usize, start..end)?;
        }
        if copies > 1 {
            let width = stride as usize;
            for record in bytes.chunks_exact_mut(width * copies as usize) {
                for corner in 1..copies as usize {
                    record.copy_within(0..width, corner * width);
                }
            }
        }
        let buffer = crate::webgl::allocation::initialized(
            &self.canvas.device,
            "WebGL interleaved vertex inputs",
            &bytes,
            wgpu::BufferUsages::VERTEX,
        )?;
        Ok((
            AttributeBufferLayout {
                attributes,
                stride: if stream == Stream::Constant {
                    0
                } else {
                    stride
                },
                per_instance: stream == Stream::Packed(true),
            },
            buffer,
        ))
    }

    // Raster conversion and compute capture must agree on missing components,
    // current values, signedness, normalized conversions and instance divisors.
    fn write_column(
        &self,
        source: Source<'_>,
        bytes: &mut [u8],
        stride: usize,
        field: std::ops::Range<usize>,
    ) -> Result<(), WebGlError> {
        let storage = match source {
            Source::Array(a) => a.buffer.cpu_bytes(&self.canvas, a.state.offset..a.end)?,
            Source::Constant(_) => None,
        };
        let zero = [0; 16];
        for (i, record) in bytes.chunks_exact_mut(stride).enumerate() {
            let words = match source {
                Source::Constant(value) => value,
                Source::Array(a) => {
                    let start = (a.state.element_index(i as u64, i as u64) * a.stride) as usize;
                    let width = a.width as usize;
                    let data = storage
                        .as_ref()
                        .map_or(&zero[..width], |data| &data[start..start + width]);
                    attribute_words(data, a.state, a.scalar as usize)
                },
            };
            for (dest, word) in record[field.clone()].chunks_exact_mut(4).zip(words) {
                dest.copy_from_slice(&word.to_ne_bytes());
            }
        }
        Ok(())
    }
}

fn group_columns<'a>(columns: &[Column<'a>], direct: bool) -> Vec<(Stream, Vec<Column<'a>>)> {
    let mut groups: Vec<(Stream, Vec<Column<'a>>)> = Vec::new();
    for &column in columns {
        let stream = column.stream(direct);
        if let Some((_, fields)) = groups.iter_mut().find(|(key, _)| *key == stream) {
            fields.push(column);
        } else {
            groups.push((stream, vec![column]));
        }
    }
    groups
}

impl WebGlContext {
    pub(in crate::webgl) fn feedback_input(
        &self,
        program: &ProgramObject,
        shader: &webgl_essl::lower::CaptureShader,
        vertices: std::ops::Range<u32>,
        records: std::ops::Range<u64>,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::Buffer,
        slot: &mut usize,
    ) -> Result<(), WebGlError> {
        let first = vertices.start;
        let count = u64::from(vertices.end - first);
        let mut batch = gather::Batch {
            canvas: &self.canvas,
            encoder,
            output,
            stride: shader.input_stride_words,
            copies: 1,
            first,
            vertices: count as u32,
            records: records.clone(),
            slot,
        };
        let mut header = true;
        let reflection = program.reflection.as_ref().expect("linked");
        let max_vertex = u64::from(first) + count - 1;
        let instances = records.end.div_ceil(count) as u32;
        for input in &shader.inputs {
            let columns = input
                .kind
                .matrix_dimensions()
                .map_or(1, |(columns, _)| columns);
            let width = input.word_count / columns;
            for column in 0..columns {
                let slot = reflection
                    .attributes
                    .iter()
                    .position(|attribute| attribute.location == input.location + column)
                    .ok_or(WebGlError::InvalidOperation)?;
                let kind = reflection.attributes[slot].kind;
                let source = self.column_source(
                    program.attribute_locations[slot],
                    kind,
                    max_vertex,
                    instances,
                )?;
                batch.column(
                    &self.gather,
                    source,
                    input.word_offset + column * width,
                    width,
                    header,
                )?;
                header = false;
            }
        }
        if header {
            batch.column(&self.gather, Source::Constant([0; 4]), 0, 0, true)?;
        }
        Ok(())
    }
}
