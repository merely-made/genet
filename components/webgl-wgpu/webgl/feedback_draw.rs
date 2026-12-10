// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::ops::Range;

use super::feedback::{ActiveFeedback, Primitive};
use super::feedback_gpu::{CapturePipeline, CaptureTarget};
use super::pipeline::program_binding_layout;
use super::samplers::SamplerView;
use super::vertex_arrays::{packed_type, scalar_size};
use super::vertex_inputs::{float_component, integer_component};
use super::*;
use webgl_essl::lower::{CAPTURE_WORKGROUP_SIZE, CaptureShader};

impl WebGlContext {
    pub(super) fn capture_draw_arrays(
        &mut self,
        active: ActiveFeedback,
        mode: PrimitiveMode,
        vertices: Range<u32>,
        instances: u32,
        uniform_bytes: &[u8],
        sampler_views: &[SamplerView],
    ) -> Result<(), WebGlError> {
        let primitive = match mode {
            PrimitiveMode::Points => Primitive::Points,
            PrimitiveMode::Lines => Primitive::Lines,
            PrimitiveMode::Triangles => Primitive::Triangles,
            _ => return Err(WebGlError::InvalidOperation),
        };
        if primitive != active.primitive || Some(active.program) != self.current_program {
            return Err(WebGlError::InvalidOperation);
        }
        let corners = primitive as u32;
        let count = (vertices.end - vertices.start) / corners * corners;
        let records = u64::from(count) * u64::from(instances);
        if records == 0 {
            return Ok(());
        }
        let program = &self.programs[&active.program];
        let shader = program
            .feedback
            .shader
            .as_ref()
            .ok_or(WebGlError::InvalidOperation)?;
        let total_words = shader
            .varyings
            .iter()
            .map(|varying| varying.word_count)
            .sum::<u32>();
        let strides: Vec<_> = if program.feedback.separate() {
            shader
                .varyings
                .iter()
                .map(|varying| varying.word_count)
                .collect()
        } else {
            vec![total_words]
        };
        let mut outputs = Vec::with_capacity(strides.len());
        for (slot, words) in self.feedback.bound().outputs.iter().zip(strides) {
            let slot = slot.ok_or(WebGlError::InvalidOperation)?;
            let buffer = self
                .buffers
                .get(&slot.buffer)
                .ok_or(WebGlError::InvalidOperation)?;
            let stride = u64::from(words) * 4;
            let end = active
                .written
                .checked_add(records)
                .and_then(|end| end.checked_mul(stride))
                .ok_or(WebGlError::InvalidOperation)?;
            let available = buffer
                .byte_len
                .checked_sub(slot.offset)
                .ok_or(WebGlError::InvalidOperation)?;
            if end > slot.size.map_or(available, |size| size.min(available)) {
                return Err(WebGlError::InvalidOperation);
            }
            outputs.push((
                slot.buffer,
                CaptureTarget {
                    buffer: buffer.buffer.clone(),
                    offset: slot.offset + active.written * stride,
                    words,
                },
            ));
        }
        let limits = self.canvas.device.limits();
        let max_buffer_bytes =
            u64::from(limits.max_storage_buffer_binding_size).min(limits.max_buffer_size);
        let max_workgroup_records = u64::from(limits.max_compute_workgroups_per_dimension)
            * u64::from(CAPTURE_WORKGROUP_SIZE);
        let max_records = (max_buffer_bytes
            / (u64::from(total_words.max(shader.input_stride_words)) * 4))
            .min(max_workgroup_records)
            .min(u64::from(u32::MAX));
        if max_records == 0 {
            return Err(WebGlError::OutOfMemory);
        }
        let reflection = program
            .reflection
            .as_ref()
            .ok_or(WebGlError::InvalidOperation)?;
        if program.feedback.pipeline.is_none() {
            let resources = program_binding_layout(
                &self.canvas.device,
                reflection,
                wgpu::ShaderStages::COMPUTE,
            );
            let pipeline = CapturePipeline::new(&self.canvas.device, shader, resources);
            self.programs
                .get_mut(&active.program)
                .expect("linked")
                .feedback
                .pipeline = Some(pipeline);
        }
        let program = &self.programs[&active.program];
        let feedback = &program.feedback;
        let shader = feedback.shader.as_ref().expect("capture remains linked");
        let pipeline = feedback
            .pipeline
            .as_ref()
            .expect("capture pipeline was created");
        let mut encoder =
            self.canvas
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("WebGL transform feedback capture"),
                });
        let mut processed = 0;
        while processed < records {
            let batch = (records - processed).min(max_records) as u32;
            let input = self.feedback_input(
                program,
                shader,
                vertices.start,
                count,
                processed..processed + u64::from(batch),
            )?;
            let targets = outputs
                .iter()
                .map(|(_, target)| CaptureTarget {
                    buffer: target.buffer.clone(),
                    offset: target.offset + processed * u64::from(target.words) * 4,
                    words: target.words,
                })
                .collect::<Vec<_>>();
            pipeline.encode(
                &self.canvas.device,
                &mut encoder,
                (
                    (!uniform_bytes.is_empty()).then_some(uniform_bytes),
                    sampler_views,
                ),
                &input,
                batch,
                &targets,
            );
            processed += u64::from(batch);
        }
        self.canvas.queue.submit([encoder.finish()]);
        self.record_transform_feedback_primitives(
            (records / u64::from(corners)).min(u64::from(u32::MAX)) as u32,
        );
        for (id, _) in outputs {
            self.buffers
                .get_mut(&id)
                .expect("captured buffer")
                .gpu_written = true;
        }
        self.feedback
            .bound_mut()
            .active
            .as_mut()
            .expect("capturing")
            .written += records;
        Ok(())
    }

    fn feedback_input(
        &self,
        program: &ProgramObject,
        shader: &CaptureShader,
        first: u32,
        draws_per_instance: u32,
        records: Range<u64>,
    ) -> Result<Vec<u8>, WebGlError> {
        let stride = shader.input_stride_words as usize * 4;
        let mut bytes = vec![0; (records.end - records.start) as usize * stride];
        let vertices = || {
            records.clone().map(|record| {
                (
                    first + (record % u64::from(draws_per_instance)) as u32,
                    (record / u64::from(draws_per_instance)) as u32,
                )
            })
        };
        for (destination, (vertex, instance)) in bytes.chunks_exact_mut(stride).zip(vertices()) {
            destination[..4].copy_from_slice(&vertex.to_ne_bytes());
            destination[4..8].copy_from_slice(&instance.to_ne_bytes());
        }
        let reflection = program.reflection.as_ref().expect("linked");
        for input in &shader.inputs {
            let location = reflection
                .attributes
                .iter()
                .position(|attribute| attribute.location == input.location)
                .and_then(|slot| program.attribute_locations[slot])
                .map(|index| index as usize);
            let attrib = location
                .map(|location| self.vertex_array().attribs[location])
                .filter(|attrib| attrib.enabled);
            let offset = input.word_offset as usize * 4;
            let width = input.word_count as usize * 4;
            let generic =
                location.map_or([0.0, 0.0, 0.0, 1.0], |index| self.generic_attribs[index]);
            if let Some(array) = attrib {
                let buffer = &self.buffers[&array.buffer.ok_or(WebGlError::InvalidOperation)?];
                let scalar = scalar_size(array.ty, self.profile)
                    .ok_or(WebGlError::InvalidOperation)? as usize;
                let packed = packed_type(array.ty);
                let array_width = if packed {
                    scalar
                } else {
                    scalar * array.size as usize
                };
                let array_stride = if array.stride == 0 {
                    array_width
                } else {
                    array.stride as usize
                };
                let end = array.offset
                    + u64::from(first + draws_per_instance - 1) * array_stride as u64
                    + array_width as u64;
                let storage = buffer.cpu_bytes(&self.canvas, array.offset..end)?;
                let zeros = [0; 16];
                for (destination, (vertex, _)) in bytes.chunks_exact_mut(stride).zip(vertices()) {
                    let start = vertex as usize * array_stride;
                    let source = storage.as_ref().map_or(&zeros[..array_width], |storage| {
                        &storage[start..start + array_width]
                    });
                    let mut value = [0.0, 0.0, 0.0, 1.0];
                    if packed {
                        let word = u32::from_ne_bytes(source.try_into().expect("packed attribute"));
                        for (index, (shift, bits)) in [(0, 10), (10, 10), (20, 10), (30, 2)]
                            .into_iter()
                            .enumerate()
                        {
                            let raw = (word >> shift) & ((1 << bits) - 1);
                            value[index] =
                                integer_component(raw, bits, array.ty == 0x8d9f, array.normalized);
                        }
                    } else {
                        for (component, source) in value.iter_mut().zip(source.chunks_exact(scalar))
                        {
                            *component = float_component(source, array.ty, array.normalized);
                        }
                    }
                    write_attribute(&mut destination[offset..offset + width], value);
                }
            } else {
                for destination in bytes.chunks_exact_mut(stride) {
                    write_attribute(&mut destination[offset..offset + width], generic);
                }
            }
        }
        Ok(bytes)
    }
}

fn write_attribute(destination: &mut [u8], value: [f32; 4]) {
    for (bytes, component) in destination.chunks_exact_mut(4).zip(value) {
        bytes.copy_from_slice(&component.to_ne_bytes());
    }
}
