// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::sync::mpsc::{self, Receiver, TryRecvError};

use super::*;
use webgl_api::{QueryCommand, Reply};

const CURRENT_QUERY: u32 = 0x8865;
const QUERY_RESULT: u32 = 0x8866;
const QUERY_RESULT_AVAILABLE: u32 = 0x8867;
const RESULT_BYTES: u64 = 4;

#[derive(Clone, Copy, PartialEq)]
enum QueryTarget {
    AnySamples,
    AnySamplesConservative,
    TransformFeedback,
}

impl QueryTarget {
    fn from_enum(target: u32) -> Result<Self, WebGlError> {
        match target {
            0x8c2f => Ok(Self::AnySamples),
            0x8d6a => Ok(Self::AnySamplesConservative),
            0x8c88 => Ok(Self::TransformFeedback),
            _ => Err(WebGlError::InvalidEnum),
        }
    }
}

type QueryResult = Result<u32, WebGlError>;

#[derive(Default)]
struct QueryObject {
    target: Option<QueryTarget>,
    published: Option<QueryResult>,
}

struct ActiveOcclusion {
    id: ObjectId,
    accumulator: wgpu::Buffer,
    reduce_group: wgpu::BindGroup,
}

struct ActiveFeedback {
    id: ObjectId,
    written: u32,
}

#[derive(Default)]
pub(super) struct QueryState {
    objects: HashMap<ObjectId, QueryObject>,
    pending: HashMap<ObjectId, Receiver<QueryResult>>,
    active_occlusion: Option<ActiveOcclusion>,
    active_feedback: Option<ActiveFeedback>,
    gpu: Option<OcclusionGpu>,
}

impl QueryState {
    fn active_slot(&self, target: QueryTarget) -> Option<ObjectId> {
        match target {
            QueryTarget::AnySamples | QueryTarget::AnySamplesConservative => {
                self.active_occlusion.as_ref().map(|active| active.id)
            },
            QueryTarget::TransformFeedback => self.active_feedback.as_ref().map(|active| active.id),
        }
    }

    fn current(&self, target: QueryTarget) -> Option<ObjectId> {
        self.active_slot(target)
            .filter(|id| self.objects[id].target == Some(target))
    }

    pub(super) fn is_query(&self, id: ObjectId) -> bool {
        self.objects
            .get(&id)
            .is_some_and(|object| object.target.is_some())
    }

    pub(super) fn delete(&mut self, id: ObjectId) {
        if self
            .active_occlusion
            .as_ref()
            .is_some_and(|active| active.id == id)
        {
            self.active_occlusion = None;
        }
        if self
            .active_feedback
            .as_ref()
            .is_some_and(|active| active.id == id)
        {
            self.active_feedback = None;
        }
        self.pending.remove(&id);
        self.objects.remove(&id);
    }

    fn begin(
        &mut self,
        device: &wgpu::Device,
        target: QueryTarget,
        id: ObjectId,
    ) -> Result<(), WebGlError> {
        if self.active_slot(target).is_some() {
            return Err(WebGlError::InvalidOperation);
        }
        let query = self
            .objects
            .get_mut(&id)
            .ok_or(WebGlError::InvalidOperation)?;
        if query.target.is_some_and(|bound| bound != target) {
            return Err(WebGlError::InvalidOperation);
        }
        query.target = Some(target);
        query.published = None;
        self.pending.remove(&id);
        match target {
            QueryTarget::AnySamples | QueryTarget::AnySamplesConservative => {
                let gpu = self.gpu.get_or_insert_with(|| OcclusionGpu::new(device));
                self.active_occlusion = Some(gpu.begin(device, id));
            },
            QueryTarget::TransformFeedback => {
                self.active_feedback = Some(ActiveFeedback { id, written: 0 });
            },
        }
        Ok(())
    }

    fn end(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: QueryTarget,
    ) -> Result<(), WebGlError> {
        let id = self.current(target).ok_or(WebGlError::InvalidOperation)?;
        let (send, receive) = mpsc::channel();
        match target {
            QueryTarget::AnySamples | QueryTarget::AnySamplesConservative => {
                let active = self
                    .active_occlusion
                    .take()
                    .expect("current occlusion query");
                let readback = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("WebGL occlusion query readback"),
                    size: RESULT_BYTES,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("WebGL occlusion query result"),
                });
                encoder.copy_buffer_to_buffer(&active.accumulator, 0, &readback, 0, RESULT_BYTES);
                queue.submit([encoder.finish()]);
                let mapped = readback.clone();
                readback.map_async(wgpu::MapMode::Read, .., move |status| {
                    let result = status
                        .map_err(|_| WebGlError::InvalidOperation)
                        .and_then(|()| {
                            let view = mapped
                                .slice(..)
                                .get_mapped_range()
                                .map_err(|_| WebGlError::InvalidOperation)?;
                            Ok(u32::from_ne_bytes(
                                view[..4].try_into().expect("query word"),
                            ))
                        });
                    if result.is_ok() {
                        mapped.unmap();
                    }
                    let _ = send.send(result);
                });
            },
            QueryTarget::TransformFeedback => {
                let active = self.active_feedback.take().expect("current feedback query");
                queue.on_submitted_work_done(move || {
                    let _ = send.send(Ok(active.written));
                });
            },
        }
        self.pending.insert(id, receive);
        Ok(())
    }

    fn parameter(&self, id: ObjectId, pname: u32) -> Result<Reply, WebGlError> {
        if !matches!(pname, QUERY_RESULT | QUERY_RESULT_AVAILABLE) {
            return Err(WebGlError::InvalidEnum);
        }
        let query = self.objects.get(&id).ok_or(WebGlError::InvalidOperation)?;
        let target = query.target.ok_or(WebGlError::InvalidOperation)?;
        if self.current(target) == Some(id) {
            return Err(WebGlError::InvalidOperation);
        }
        if pname == QUERY_RESULT_AVAILABLE {
            Ok(Reply::Bool(query.published.is_some()))
        } else {
            Ok(Reply::Int(i64::from(query.published.unwrap_or(Ok(0))?)))
        }
    }

    pub(super) fn publish(&mut self, device: &wgpu::Device) -> bool {
        if !self.pending.is_empty() {
            let _ = device.poll(wgpu::PollType::Poll);
            self.pending.retain(|id, receiver| {
                let result = match receiver.try_recv() {
                    Ok(result) => result,
                    Err(TryRecvError::Empty) => return true,
                    Err(TryRecvError::Disconnected) => Err(WebGlError::InvalidOperation),
                };
                self.objects
                    .get_mut(id)
                    .expect("pending query object")
                    .published = Some(result);
                false
            });
        }
        !self.pending.is_empty()
    }

    pub(super) fn for_draw(&self) -> Option<OcclusionDraw<'_>> {
        Some(OcclusionDraw {
            gpu: self.gpu.as_ref()?,
            active: self.active_occlusion.as_ref()?,
        })
    }
}

impl WebGlContext {
    pub(super) fn query_command(&mut self, command: QueryCommand) -> Result<Reply, WebGlError> {
        match command {
            QueryCommand::Create => {
                let id = self.allocate_object(ObjectKind::Query);
                self.queries.objects.insert(id, QueryObject::default());
                Ok(Reply::Object(id))
            },
            QueryCommand::Begin { target, query } => {
                let target = QueryTarget::from_enum(target)?;
                self.queries.begin(&self.canvas.device, target, query)?;
                Ok(Reply::None)
            },
            QueryCommand::End { target } => {
                let target = QueryTarget::from_enum(target)?;
                self.queries
                    .end(&self.canvas.device, &self.canvas.queue, target)?;
                Ok(Reply::None)
            },
            QueryCommand::Current { target, pname } => {
                let target = QueryTarget::from_enum(target)?;
                if pname != CURRENT_QUERY {
                    return Err(WebGlError::InvalidEnum);
                }
                Ok(self
                    .queries
                    .current(target)
                    .map_or(Reply::Null, Reply::Object))
            },
            QueryCommand::Parameter { query, pname } => self.queries.parameter(query, pname),
        }
    }

    // Called only once capture's GPU submission succeeds, independently of
    // raster visibility, discard, or depth/scissor tests.
    #[allow(dead_code)] // W6 invokes this after capture integration.
    pub(super) fn record_transform_feedback_primitives(&mut self, count: u32) {
        if let Some(active) = self.queries.active_feedback.as_mut() {
            active.written = active.written.saturating_add(count);
        }
    }
}

struct OcclusionGpu {
    query_set: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    reduce: wgpu::ComputePipeline,
}

impl OcclusionGpu {
    fn new(device: &wgpu::Device) -> Self {
        let query_set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("WebGL draw-local occlusion query"),
            ty: wgpu::QueryType::Occlusion,
            count: 1,
        });
        let resolved = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("WebGL draw-local occlusion result"),
            size: u64::from(wgpu::QUERY_SIZE),
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("WebGL occlusion OR reducer"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
                @group(0) @binding(0) var<storage, read> samples: array<u32, 2>;
                @group(0) @binding(1) var<storage, read_write> visible: u32;
                @compute @workgroup_size(1)
                fn combine() {
                    visible |= select(0u, 1u, (samples[0] | samples[1]) != 0u);
                }
                "#
                .into(),
            ),
        });
        let reduce = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("WebGL occlusion OR reducer"),
            layout: None,
            module: &shader,
            entry_point: Some("combine"),
            compilation_options: Default::default(),
            cache: None,
        });
        Self {
            query_set,
            resolved,
            reduce,
        }
    }

    fn begin(&self, device: &wgpu::Device, id: ObjectId) -> ActiveOcclusion {
        let accumulator = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("WebGL occlusion query visibility"),
            size: RESULT_BYTES,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let reduce_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("WebGL occlusion OR reducer"),
            layout: &self.reduce.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.resolved.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: accumulator.as_entire_binding(),
                },
            ],
        });
        ActiveOcclusion {
            id,
            accumulator,
            reduce_group,
        }
    }
}

pub(super) struct OcclusionDraw<'a> {
    gpu: &'a OcclusionGpu,
    active: &'a ActiveOcclusion,
}

impl OcclusionDraw<'_> {
    pub(super) fn query_set(&self) -> &wgpu::QuerySet {
        &self.gpu.query_set
    }

    pub(super) fn resolve(self, encoder: &mut wgpu::CommandEncoder) {
        // Passes (and framebuffer switches) share only the accumulator,
        // never WebGPU query slots whose lifetime is specific to the draw.
        encoder.resolve_query_set(&self.gpu.query_set, 0..1, &self.gpu.resolved, 0);
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("WebGL combine draw-local occlusion result"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.gpu.reduce);
        pass.set_bind_group(0, &self.active.reduce_group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
}
