// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::ops::Range;

use super::feedback::{ActiveFeedback, CapturePipelineKey, Primitive};
use super::feedback_gpu::{CapturePipeline, CaptureTarget};
use super::pipeline::{GroupZeroResources, program_binding_layout};
use super::*;
use webgl_essl::lower::CAPTURE_WORKGROUP_SIZE;

impl WebGlContext {
    pub(super) fn capture_draw_arrays(
        &mut self,
        active: ActiveFeedback,
        mode: PrimitiveMode,
        vertices: Range<u32>,
        instances: u32,
        resources: GroupZeroResources<'_>,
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
            if self.feedback_buffer_conflicts(slot.buffer) {
                return Err(WebGlError::InvalidOperation);
            }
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
        let key = CapturePipelineKey {
            filterable_samplers: resources
                .samplers
                .iter()
                .map(|view| view.uses_filtering())
                .collect(),
            depth_range: self.depth.override_key(shader.depth_range),
        };
        if !program
            .feedback
            .pipeline
            .as_ref()
            .is_some_and(|(cached, _)| *cached == key)
        {
            let resources = program_binding_layout(
                &self.canvas.device,
                reflection,
                wgpu::ShaderStages::COMPUTE,
                &key.filterable_samplers,
            );
            let pipeline =
                CapturePipeline::new(&self.canvas.device, shader, resources, key.depth_range);
            self.programs
                .get_mut(&active.program)
                .expect("linked")
                .feedback
                .pipeline = Some((key, pipeline));
        }
        let program = self.programs.get_mut(&active.program).expect("linked");
        let layout = &program
            .feedback
            .pipeline
            .as_ref()
            .expect("created")
            .1
            .resources;
        let group = program.bindings.group(
            &self.canvas,
            layout,
            &program.uniform_block_bytes,
            resources,
            true,
        )?;
        let program = &self.programs[&active.program];
        let feedback = &program.feedback;
        let shader = feedback.shader.as_ref().expect("capture remains linked");
        let (_, pipeline) = feedback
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
        let mut gather_slot = 0;
        let mut scatter_slot = 0;
        while processed < records {
            let batch = (records - processed).min(max_records) as u32;
            let input = pipeline.input(
                &self.canvas.device,
                u64::from(batch) * u64::from(shader.input_stride_words) * 4,
            )?;
            self.feedback_input(
                program,
                shader,
                vertices.start..vertices.start + count,
                processed..processed + u64::from(batch),
                &mut encoder,
                &input,
                &mut gather_slot,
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
                &self.canvas,
                &mut encoder,
                &group,
                &input,
                batch,
                &targets,
                &mut scatter_slot,
            )?;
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
                .mark_gpu_modified();
        }
        self.feedback
            .bound_mut()
            .active
            .as_mut()
            .expect("capturing")
            .written += records;
        Ok(())
    }
}
