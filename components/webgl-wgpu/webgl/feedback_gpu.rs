// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use std::cell::RefCell;
use webgl_essl::lower::{CAPTURE_WORKGROUP_SIZE, CaptureShader};

const SCATTER: &str = r#"
struct Layout {
    records: u32,
    packed_stride: u32,
    word_offset: u32,
    word_count: u32,
}

@group(0) @binding(0) var<storage, read> packed: array<u32>;
@group(0) @binding(1) var<storage, read_write> separate: array<u32>;
@group(0) @binding(2) var<uniform> params: Layout;

@compute @workgroup_size(64)
fn scatter(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let vertex = invocation.x;
    if vertex >= params.records {
        return;
    }
    let start = vertex * params.packed_stride + params.word_offset;
    for (var word = 0u; word < params.word_count; word++) {
        separate[vertex * params.word_count + word] = packed[start + word];
    }
}
"#;

#[derive(Default)]
struct Scratch {
    input: Option<allocation::Buffer>,
    packed: Option<allocation::Buffer>,
    separate: Option<allocation::Buffer>,
    scatter_params: Vec<(allocation::Buffer, [u32; 4])>,
}

pub(super) struct CapturePipeline {
    scratch: RefCell<Scratch>,
    capture: wgpu::ComputePipeline,
    scatter: wgpu::ComputePipeline,
    pub(super) resources: wgpu::BindGroupLayout,
    records: wgpu::BindGroupLayout,
}

pub(super) struct CaptureTarget {
    pub(super) buffer: allocation::Buffer,
    pub(super) offset: u64,
    pub(super) words: u32,
}

impl CapturePipeline {
    pub(super) fn new(
        device: &crate::WebGlDevice,
        shader: &CaptureShader,
        resources: wgpu::BindGroupLayout,
        depth_range: Option<[u32; 2]>,
    ) -> Self {
        let records = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("WebGL transform feedback records"),
            entries: &[storage_entry(0, true), storage_entry(1, false)],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("WebGL transform feedback pipeline layout"),
            bind_group_layouts: &[Some(&resources), Some(&records)],
            immediate_size: 0,
        });
        let depth_constants = depth_range
            .map(|range| webgl_essl::DepthRangeOverrides::constants(range.map(f32::from_bits)));
        Self {
            scratch: Default::default(),
            capture: compute_pipeline(
                device,
                &shader.wgsl,
                "webgl_capture",
                Some(&pipeline_layout),
                depth_constants
                    .as_ref()
                    .map_or(&[], |constants| constants.as_slice()),
            ),
            scatter: compute_pipeline(device, SCATTER, "scatter", None, &[]),
            resources,
            records,
        }
    }

    pub(super) fn input(
        &self,
        device: &crate::WebGlDevice,
        size: u64,
    ) -> Result<allocation::Buffer, WebGlError> {
        scratch_buffer(device, &mut self.scratch.borrow_mut().input, size)
    }

    pub(super) fn encode(
        &self,
        canvas: &WebGlCanvas,
        encoder: &mut wgpu::CommandEncoder,
        bind_group: &wgpu::BindGroup,
        input: &wgpu::Buffer,
        vertex_count: u32,
        targets: &[CaptureTarget],
        slot: &mut usize,
    ) -> Result<(), WebGlError> {
        let device = &canvas.device;
        let words: u32 = targets.iter().map(|target| target.words).sum();
        let packed_size = u64::from(vertex_count) * u64::from(words) * 4;
        let mut scratch = self.scratch.borrow_mut();
        let packed = scratch_buffer(device, &mut scratch.packed, packed_size)?;
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("WebGL transform feedback input and output"),
            layout: &self.records,
            entries: &[binding(0, input), binding(1, &packed)],
        });
        let groups = vertex_count.div_ceil(CAPTURE_WORKGROUP_SIZE);
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&self.capture);
            pass.set_bind_group(0, bind_group, &[]);
            pass.set_bind_group(1, &group, &[]);
            pass.dispatch_workgroups(groups, 1, 1);
        }

        if let [target] = targets {
            encoder.copy_buffer_to_buffer(
                &packed,
                0,
                &target.buffer,
                target.offset,
                Some(packed_size),
            );
            return Ok(());
        }
        let layout = self.scatter.get_bind_group_layout(0);
        let mut word_offset = 0;
        for target in targets {
            let size = u64::from(vertex_count) * u64::from(target.words) * 4;
            let separate = scratch_buffer(device, &mut scratch.separate, size)?;
            if *slot == scratch.scatter_params.len() {
                let buffer = allocation::buffer(
                    device,
                    "WebGL scatter offsets",
                    16,
                    wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                )?;
                scratch.scatter_params.push((buffer, [0; 4]));
            }
            let (uniform, previous) = &mut scratch.scatter_params[*slot];
            *slot += 1;
            let params = [vertex_count, words, word_offset, target.words];
            if *previous != params {
                let bytes = params
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
                    .collect::<Vec<_>>();
                canvas.queue.uniform(uniform, &bytes)?;
                *previous = params;
            }
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("WebGL transform feedback scatter"),
                layout: &layout,
                entries: &[
                    binding(0, &packed),
                    binding(1, &separate),
                    binding(2, uniform),
                ],
            });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
                pass.set_pipeline(&self.scatter);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups(groups, 1, 1);
            }
            encoder.copy_buffer_to_buffer(&separate, 0, &target.buffer, target.offset, Some(size));
            word_offset += target.words;
        }
        Ok(())
    }
}

pub(super) fn compute_pipeline(
    device: &crate::WebGlDevice,
    wgsl: &str,
    entry: &str,
    layout: Option<&wgpu::PipelineLayout>,
    constants: &[(&str, f64)],
) -> wgpu::ComputePipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(entry),
        source: wgpu::ShaderSource::Wgsl(wgsl.into()),
    });
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(entry),
        layout,
        module: &module,
        entry_point: Some(entry),
        compilation_options: wgpu::PipelineCompilationOptions {
            constants,
            ..Default::default()
        },
        cache: None,
    })
}

fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

// Commands in a single encoder consume each batch before the next overwrites
// it. Only the per-dispatch parameters need distinct slots until submission.
fn scratch_buffer(
    device: &crate::WebGlDevice,
    slot: &mut Option<allocation::Buffer>,
    size: u64,
) -> Result<allocation::Buffer, WebGlError> {
    if let Some(buffer) = slot
        && buffer.size() >= size
    {
        return Ok(buffer.clone());
    }
    let buffer = allocation::buffer(
        device,
        "WebGL transform feedback scratch",
        size,
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    )?;
    *slot = Some(buffer.clone());
    Ok(buffer)
}

fn binding(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}
