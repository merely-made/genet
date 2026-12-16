// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Gather GL columns on the GPU. Each dispatch binds one source and one
//! destination, independent of the number of enabled vertex attributes.

use super::*;
use std::cell::RefCell;

#[derive(Default)]
pub(in crate::webgl) struct Gather {
    pipeline: Option<wgpu::ComputePipeline>,
    params: Vec<(allocation::Buffer, [u32; 24])>,
}

pub(super) struct Batch<'a> {
    pub canvas: &'a WebGlCanvas,
    pub encoder: &'a mut wgpu::CommandEncoder,
    pub output: &'a wgpu::Buffer,
    pub stride: u32,
    pub copies: u32,
    pub first: u32,
    pub vertices: u32,
    pub records: std::ops::Range<u64>,
    pub slot: &'a mut usize,
}

impl Batch<'_> {
    pub(super) fn column(
        &mut self,
        cache: &RefCell<Gather>,
        source: Source<'_>,
        offset: u32,
        width: u32,
        header: bool,
    ) -> Result<(), WebGlError> {
        let device = &self.canvas.device;
        let limits = device.limits();
        let max_bytes = u64::from(limits.max_storage_buffer_binding_size);
        let align = u64::from(limits.min_storage_buffer_offset_alignment);
        let mut cache = cache.borrow_mut();
        let Gather { pipeline, params } = &mut *cache;
        if pipeline.is_none() {
            *pipeline = Some(allocation::checked(device, || {
                feedback_gpu::compute_pipeline(
                    device,
                    include_str!("gather.wgsl"),
                    "gather",
                    None,
                    &[],
                )
            })?);
        }
        let pipeline = pipeline.as_ref().unwrap();
        let layout = pipeline.get_bind_group_layout(0);
        let mut base = self.records.start;
        while base < self.records.end {
            let dest = (base - self.records.start) * u64::from(self.stride) * 4;
            let out_start = dest / align * align;
            let skip = dest - out_start;
            let n = (self.records.end - base)
                .min(u64::from(limits.max_compute_workgroups_per_dimension) * 64)
                .min((max_bytes - skip) / (u64::from(self.stride) * 4));
            if n == 0 {
                return Err(WebGlError::OutOfMemory);
            }
            let count = u64::from(self.vertices);
            let (vertex, instance) = if count == 0 {
                (base, base)
            } else {
                (base % count, base / count)
            };
            let mut words = [0; 24];
            words[..8].copy_from_slice(&[
                self.first,
                self.vertices,
                vertex as u32,
                instance as u32,
                n as u32,
                self.stride,
                offset,
                width,
            ]);
            words[22] = (skip / 4) as u32;
            words[23] = (self.copies << 1) | u32::from(header);
            let (mut element, end) = match source {
                Source::Constant(generic) => {
                    words[16..20].copy_from_slice(&generic);
                    (0, u64::from(u32::MAX))
                },
                Source::Array(a) => {
                    let state = a.state;
                    words[9..16].copy_from_slice(&[
                        a.stride as u32,
                        state.divisor,
                        a.scalar as u32,
                        state.ty,
                        state.size,
                        u32::from(state.scalar != VertexScalar::Float),
                        u32::from(state.normalized),
                    ]);
                    if count == 0 {
                        (
                            state.element_index(base, base),
                            state.element_index(base + n - 1, base + n - 1) + 1,
                        )
                    } else if state.divisor != 0 {
                        (
                            state.element_index(0, instance),
                            state.element_index(0, (base + n - 1) / count) + 1,
                        )
                    } else {
                        let first = u64::from(self.first);
                        if vertex + n > count {
                            (first, first + count)
                        } else {
                            (first + vertex, first + vertex + n)
                        }
                    }
                },
            };
            // A GL store can exceed max_storage_buffer_binding_size. Bind
            // aligned windows of complete elements, including interleaved data.
            while element < end {
                let (source_buffer, next) = match source {
                    Source::Constant(_) => (None, end),
                    Source::Array(a) => {
                        let begin = a.state.offset + element * a.stride;
                        let aligned = begin / align * align;
                        words[8] = (begin - aligned) as u32;
                        let capacity = (max_bytes - (begin - aligned) - a.width) / a.stride + 1;
                        let next = end.min(element + capacity);
                        let size = (begin - aligned + (next - element - 1) * a.stride + a.width)
                            .next_multiple_of(4);
                        (Some(window(0, &a.buffer.buffer, aligned, size)), next)
                    },
                };
                words[20] = element as u32;
                words[21] = next as u32;
                let uniform = parameters(self.canvas, params, *self.slot, words)?;
                *self.slot += 1;
                let group = allocation::checked(device, || {
                    device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("WebGL vertex gather"),
                        layout: &layout,
                        entries: &[
                            source_buffer.unwrap_or_else(|| window(0, uniform, 0, uniform.size())),
                            window(
                                1,
                                self.output,
                                out_start,
                                skip + n * u64::from(self.stride) * 4,
                            ),
                            window(2, uniform, 0, uniform.size()),
                        ],
                    })
                })?;
                let mut pass = self.encoder.begin_compute_pass(&Default::default());
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups((n as u32).div_ceil(64), 1, 1);
                element = next;
            }
            base += n;
        }
        Ok(())
    }
}

fn window(binding: u32, buffer: &wgpu::Buffer, offset: u64, size: u64) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer,
            offset,
            size: wgpu::BufferSize::new(size),
        }),
    }
}

// Each column needs a distinct slot within one encoder. Between encoders
// the draw queue orders updates against earlier uses of the same slot.
fn parameters<'a>(
    canvas: &WebGlCanvas,
    slots: &'a mut Vec<(allocation::Buffer, [u32; 24])>,
    slot: usize,
    words: [u32; 24],
) -> Result<&'a wgpu::Buffer, WebGlError> {
    if slot == slots.len() {
        let buffer = allocation::buffer(
            &canvas.device,
            "WebGL vertex gather parameters",
            96,
            wgpu::BufferUsages::UNIFORM
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::STORAGE,
        )?;
        slots.push((buffer, [0; 24]));
    }
    let (buffer, uploaded) = &mut slots[slot];
    if *uploaded != words {
        let bytes = words
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        canvas.queue.uniform(buffer, &bytes)?;
        *uploaded = words;
    }
    Ok(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webgl::test_support::make_device_with_limits;

    // The source spans several storage windows. Start mid-instance, wrap
    // gl_VertexID, and dispatch across both workgroup and destination limits.
    #[test]
    fn gather_reads_gpu_store_across_binding_windows_and_preserves_exact_words() {
        let limits = wgpu::Limits {
            max_storage_buffer_binding_size: 1024,
            max_compute_workgroups_per_dimension: 1,
            ..wgpu::Limits::downlevel_defaults()
        };
        let (device, queue) = make_device_with_limits(wgpu::Features::empty(), limits);
        let canvas =
            WebGlCanvas::from_wgpu_handles(device, queue, WebGlCanvasDescriptor::new(1, 1))
                .unwrap();
        let device = &canvas.device;
        let values: Vec<_> = (0..200u32)
            .flat_map(|i| {
                [0, 0, 0, 0xf0000000 + i]
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
            })
            .collect();
        let gpu = |buffer: allocation::Buffer| BufferObject {
            byte_len: buffer.size(),
            buffer,
            usage: 0x88e4,
            bytes: None,
            gpu_written: true,
        };
        let src = gpu(allocation::initialized(
            device,
            "GPU-only input",
            &values,
            wgpu::BufferUsages::STORAGE,
        )
        .unwrap());
        let records = 67..403;
        let dst = gpu(allocation::buffer(
            device,
            "gathered",
            (records.end - records.start) * 16,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        )
        .unwrap());
        let mut encoder = device.create_command_encoder(&Default::default());
        let state = VertexAttribState {
            ty: 0x1405,
            size: 1,
            scalar: VertexScalar::Uint,
            offset: 12,
            ..Default::default()
        };
        let field = Source::Array(Array {
            state,
            buffer: &src,
            scalar: 4,
            width: 4,
            stride: 16,
            end: src.byte_len,
        });
        let cache = RefCell::new(Gather::default());
        let mut batch = Batch {
            canvas: &canvas,
            encoder: &mut encoder,
            output: &dst.buffer,
            stride: 4,
            copies: 1,
            first: 5,
            vertices: 167,
            records: records.clone(),
            slot: &mut 0,
        };
        batch.column(&cache, field, 2, 1, true).unwrap();
        batch
            .column(&cache, Source::Constant([17; 4]), 3, 1, false)
            .unwrap();
        canvas.queue.submit([encoder.finish()]);
        let bytes = dst.cpu_bytes(&canvas, 0..dst.byte_len).unwrap().unwrap();
        for (row, i) in bytes.chunks_exact(16).zip(records) {
            let vertex = 5 + i as u32 % 167;
            let expected = [vertex, i as u32 / 167, 0xf0000000 + vertex, 17];
            assert!(
                row.iter()
                    .copied()
                    .eq(expected.into_iter().flat_map(u32::to_le_bytes)),
                "record {i}"
            );
        }
    }
}
