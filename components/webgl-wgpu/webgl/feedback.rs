// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::feedback_gpu::CapturePipeline;
use super::*;
use webgl_api::{Reply, TransformFeedbackCommand};
use webgl_essl::lower::{CaptureShader, compile_capture};

const BINDING: u32 = 0x8e25;
const BUFFER_BINDING: u32 = 0x8c8f;
const BUFFER_START: u32 = 0x8c84;
const BUFFER_SIZE: u32 = 0x8c85;
const ACTIVE: u32 = 0x8e24;
const PAUSED: u32 = 0x8e23;
const MAX_INTERLEAVED_COMPONENTS: u32 = 64;
const MAX_SEPARATE_COMPONENTS: u32 = 4;
const MAX_SEPARATE_ATTRIBS: usize = 4;
const INTERLEAVED: u32 = 0x8c8c;
const SEPARATE: u32 = 0x8c8d;
pub(super) const TARGET: u32 = 0x8e22;
pub(super) const BUFFER_TARGET: u32 = 0x8c8e;
pub(super) const VARYINGS: u32 = 0x8c83;
pub(super) const BUFFER_MODE: u32 = 0x8c7f;
pub(super) const RASTERIZER_DISCARD: u32 = 0x8c89;

pub(super) struct ProgramFeedback {
    requested: Vec<String>,
    requested_mode: u32,
    pub(super) linked_mode: u32,
    pub(super) shader: Option<CaptureShader>,
    pub(super) pipeline: Option<(CapturePipelineKey, CapturePipeline)>,
}

#[derive(PartialEq, Eq)]
pub(super) struct CapturePipelineKey {
    pub(super) filterable_samplers: Vec<bool>,
    pub(super) depth_range: Option<[u32; 2]>,
}

impl Default for ProgramFeedback {
    fn default() -> Self {
        Self {
            requested: Vec::new(),
            requested_mode: INTERLEAVED,
            linked_mode: INTERLEAVED,
            shader: None,
            pipeline: None,
        }
    }
}

impl ProgramFeedback {
    pub(super) fn link(
        &self,
        vertex: &webgl_essl::CompiledShader,
        fragment: &webgl_essl::CompiledShader,
    ) -> Result<Option<CaptureShader>, String> {
        if self.requested.is_empty() {
            return Ok(None);
        }
        let shader =
            compile_capture(vertex, fragment, &self.requested).map_err(|err| format!("{err:?}"))?;
        let interleaved_words = shader
            .varyings
            .iter()
            .map(|varying| varying.word_count)
            .sum::<u32>();
        let valid = if self.requested_mode == INTERLEAVED {
            interleaved_words <= MAX_INTERLEAVED_COMPONENTS
        } else {
            shader
                .varyings
                .iter()
                .all(|v| v.word_count <= MAX_SEPARATE_COMPONENTS)
        };
        if !valid {
            return Err("transform feedback varying exceeds the component limit".into());
        }
        Ok(Some(shader))
    }

    pub(super) fn install(&mut self, shader: Option<CaptureShader>) {
        self.shader = shader;
        self.pipeline = None;
        self.linked_mode = self.requested_mode;
    }

    pub(super) fn separate(&self) -> bool {
        self.linked_mode == SEPARATE
    }
}

#[derive(Clone, Copy)]
pub(super) struct OutputBinding {
    pub(super) buffer: WebGlBufferId,
    pub(super) offset: u64,
    pub(super) size: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Primitive {
    Points = 1,
    Lines = 2,
    Triangles = 3,
}

#[derive(Clone, Copy)]
pub(super) struct ActiveFeedback {
    pub(super) primitive: Primitive,
    pub(super) program: WebGlProgramId,
    pub(super) written: u64,
    paused: bool,
}

#[derive(Default)]
pub(super) struct FeedbackObject {
    pub(super) outputs: [Option<OutputBinding>; MAX_SEPARATE_ATTRIBS],
    pub(super) active: Option<ActiveFeedback>,
    bound_once: bool,
}

#[derive(Default)]
pub(super) struct FeedbackState {
    pub(super) object: Option<ObjectId>,
    pub(super) objects: HashMap<ObjectId, FeedbackObject>,
    default: FeedbackObject,
    pub(super) buffer: Option<WebGlBufferId>,
    pub(super) copy_read: Option<WebGlBufferId>,
    pub(super) copy_write: Option<WebGlBufferId>,
    pub(super) discard: bool,
}

impl FeedbackState {
    pub(super) fn bound(&self) -> &FeedbackObject {
        self.object.map_or(&self.default, |id| &self.objects[&id])
    }

    pub(super) fn bound_mut(&mut self) -> &mut FeedbackObject {
        match self.object {
            Some(id) => self
                .objects
                .get_mut(&id)
                .expect("bound feedback object exists"),
            None => &mut self.default,
        }
    }

    pub(super) fn capturing(&self) -> Option<ActiveFeedback> {
        self.bound().active.filter(|active| !active.paused)
    }

    pub(super) fn uses_program(&self, program: WebGlProgramId) -> bool {
        std::iter::once(&self.default)
            .chain(self.objects.values())
            .any(|object| {
                object
                    .active
                    .is_some_and(|active| active.program == program)
            })
    }

    pub(super) fn output_bound(&self, id: WebGlBufferId) -> bool {
        std::iter::once(&self.default)
            .chain(self.objects.values())
            .any(|object| {
                object.active.is_some()
                    && object
                        .outputs
                        .iter()
                        .flatten()
                        .any(|slot| slot.buffer == id)
            })
    }

    pub(super) fn bound_output(&self, id: WebGlBufferId) -> bool {
        self.bound()
            .outputs
            .iter()
            .flatten()
            .any(|slot| slot.buffer == id)
    }

    pub(super) fn references_buffer(&self, id: WebGlBufferId) -> bool {
        std::iter::once(&self.default)
            .chain(self.objects.values())
            .any(|object| {
                object
                    .outputs
                    .iter()
                    .flatten()
                    .any(|slot| slot.buffer == id)
            })
    }

    pub(super) fn detach_buffer(&mut self, id: WebGlBufferId) {
        for binding in [&mut self.buffer, &mut self.copy_read, &mut self.copy_write] {
            if *binding == Some(id) {
                *binding = None;
            }
        }
        for slot in &mut self.bound_mut().outputs {
            if slot.is_some_and(|slot| slot.buffer == id) {
                *slot = None;
            }
        }
    }

    pub(super) fn prepare_delete(&mut self, id: ObjectId) -> Result<(), WebGlError> {
        if self
            .objects
            .get(&id)
            .is_some_and(|object| object.active.is_some())
        {
            return Err(WebGlError::InvalidOperation);
        }
        self.objects.remove(&id);
        if self.object == Some(id) {
            self.object = None;
        }
        Ok(())
    }

    pub(super) fn parameter(&self, pname: u32) -> Result<Reply, WebGlError> {
        Ok(match pname {
            BINDING => self.object.map_or(Reply::Null, Reply::Object),
            BUFFER_BINDING => vertex_arrays::buffer_binding(self.buffer),
            ACTIVE => Reply::Bool(self.bound().active.is_some()),
            PAUSED => Reply::Bool(self.bound().active.is_some_and(|active| active.paused)),
            0x8c8a => Reply::Int(i64::from(MAX_INTERLEAVED_COMPONENTS)),
            0x8c80 => Reply::Int(i64::from(MAX_SEPARATE_COMPONENTS)),
            0x8c8b => Reply::Int(MAX_SEPARATE_ATTRIBS as i64),
            RASTERIZER_DISCARD => Reply::Bool(self.discard),
            0x8f36 => vertex_arrays::buffer_binding(self.copy_read),
            0x8f37 => vertex_arrays::buffer_binding(self.copy_write),
            _ => return Err(WebGlError::InvalidEnum),
        })
    }
}

pub(super) fn is_parameter(name: u32) -> bool {
    matches!(
        name,
        BINDING
            | BUFFER_BINDING
            | ACTIVE
            | PAUSED
            | 0x8c8a
            | 0x8c80
            | 0x8c8b
            | RASTERIZER_DISCARD
            | 0x8f36
            | 0x8f37
    )
}

impl WebGlContext {
    pub(super) fn feedback_buffer_conflicts(&self, buffer: WebGlBufferId) -> bool {
        self.vertex_array().references(buffer)
            || self.uniform_buffers.references(buffer)
            || [
                self.bound_array_buffer,
                self.bound_pixel_unpack_buffer,
                self.bound_pixel_pack_buffer,
                self.feedback.copy_read,
                self.feedback.copy_write,
            ]
            .contains(&Some(buffer))
    }

    pub(super) fn execute_feedback(
        &mut self,
        command: TransformFeedbackCommand,
    ) -> Result<Reply, WebGlError> {
        use TransformFeedbackCommand::*;
        match command {
            Create => {
                let object = self.allocate_object(ObjectKind::TransformFeedback);
                self.feedback
                    .objects
                    .insert(object, FeedbackObject::default());
                return Ok(Reply::Object(object));
            },
            Bind { target, object } => {
                if target != TARGET {
                    return Err(WebGlError::InvalidEnum);
                }
                let id = self
                    .optional_object(object, ObjectKind::TransformFeedback)?
                    .map(ObjectId);
                if self.feedback.capturing().is_some() {
                    return Err(WebGlError::InvalidOperation);
                }
                self.feedback.object = id;
                self.feedback.bound_mut().bound_once = true;
            },
            Varyings {
                program,
                names,
                mode,
            } => {
                if !matches!(mode, INTERLEAVED | SEPARATE) {
                    return Err(WebGlError::InvalidEnum);
                }
                if mode == SEPARATE && names.len() > MAX_SEPARATE_ATTRIBS {
                    return Err(WebGlError::InvalidValue);
                }
                let id = WebGlProgramId(self.require_object(program, ObjectKind::Program)?);
                let program = self.programs.get_mut(&id).ok_or(WebGlError::InvalidOperation)?;
                program.feedback.requested = names;
                program.feedback.requested_mode = mode;
            },
            Varying { program, index } => {
                let id = WebGlProgramId(self.require_object(program, ObjectKind::Program)?);
                let program = self.programs.get(&id).ok_or(WebGlError::InvalidOperation)?;
                if !program.link_status {
                    return Err(WebGlError::InvalidOperation);
                }
                let item = program
                    .feedback
                    .shader
                    .as_ref()
                    .and_then(|s| s.varyings.get(index as usize))
                    .ok_or(WebGlError::InvalidValue)?;
                return Ok(Reply::ActiveInfo {
                    name: item.name.clone(),
                    ty: parameters::variable_type(item.kind)?,
                    size: item.size,
                });
            },
            BindBuffer {
                target,
                index,
                buffer,
                range,
            } => {
                if target == uniform_buffers::TARGET {
                    self.bind_uniform_buffer(index, buffer, range)?;
                } else {
                    self.bind_feedback_buffer(target, index, buffer, range)?;
                }
            },
            IndexedParameter { name, index } => {
                if matches!(
                    name,
                    uniform_buffers::BUFFER_BINDING
                        | uniform_buffers::BUFFER_START
                        | uniform_buffers::BUFFER_SIZE
                ) {
                    return self.indexed_uniform_parameter(name, index);
                }
                if !matches!(name, BUFFER_BINDING | BUFFER_START | BUFFER_SIZE) {
                    return Err(WebGlError::InvalidEnum);
                }
                let binding = self
                    .feedback
                    .bound()
                    .outputs
                    .get(index as usize)
                    .ok_or(WebGlError::InvalidValue)?;
                return Ok(match name {
                    BUFFER_BINDING => vertex_arrays::buffer_binding(binding.map(|b| b.buffer)),
                    BUFFER_START => Reply::Int(binding.map_or(0, |b| b.offset) as i64),
                    BUFFER_SIZE => Reply::Int(binding.and_then(|b| b.size).unwrap_or(0) as i64),
                    _ => unreachable!("validated indexed buffer parameter"),
                });
            },
            Begin(mode) => self.begin_feedback(mode)?,
            End => {
                if self.feedback.bound_mut().active.take().is_none() {
                    return Err(WebGlError::InvalidOperation);
                }
            },
            Pause => {
                let Some(active) = self
                    .feedback
                    .bound_mut()
                    .active
                    .as_mut()
                    .filter(|active| !active.paused)
                else {
                    return Err(WebGlError::InvalidOperation);
                };
                active.paused = true;
            },
            Resume => {
                let current = self.current_program;
                let Some(active) = self
                    .feedback
                    .bound_mut()
                    .active
                    .as_mut()
                    .filter(|active| active.paused && current == Some(active.program))
                else {
                    return Err(WebGlError::InvalidOperation);
                };
                active.paused = false;
            },
        }
        Ok(Reply::None)
    }

    pub(super) fn is_feedback(&self, object: ObjectId) -> bool {
        self.feedback
            .objects
            .get(&object)
            .is_some_and(|object| object.bound_once)
    }

    fn bind_feedback_buffer(
        &mut self,
        target: u32,
        index: u32,
        buffer: ObjectId,
        range: Option<(i64, i64)>,
    ) -> Result<(), WebGlError> {
        if target != BUFFER_TARGET {
            return Err(WebGlError::InvalidEnum);
        }
        if index as usize >= MAX_SEPARATE_ATTRIBS {
            return Err(WebGlError::InvalidValue);
        }
        if self.feedback.bound().active.is_some() {
            return Err(WebGlError::InvalidOperation);
        }
        let id = self
            .optional_object(buffer, ObjectKind::Buffer)?
            .map(WebGlBufferId);
        let binding = if let Some(buffer) = id {
            let (offset, size) = match range {
                Some((offset, size))
                    if offset >= 0 && size > 0 && offset % 4 == 0 && size % 4 == 0 =>
                {
                    (offset as u64, Some(size as u64))
                },
                Some(_) => return Err(WebGlError::InvalidValue),
                None => (0, None),
            };
            self.set_buffer_type(BufferTarget::TransformFeedbackBuffer, buffer)?;
            Some(OutputBinding {
                buffer,
                offset,
                size,
            })
        } else {
            None
        };
        self.feedback.buffer = id;
        self.feedback.bound_mut().outputs[index as usize] = binding;
        Ok(())
    }

    fn begin_feedback(&mut self, mode: u32) -> Result<(), WebGlError> {
        let primitive = match mode {
            0 => Primitive::Points,
            1 => Primitive::Lines,
            4 => Primitive::Triangles,
            _ => return Err(WebGlError::InvalidEnum),
        };
        let program = self.current_program.ok_or(WebGlError::InvalidOperation)?;
        let state = &self.programs.get(&program).ok_or(WebGlError::InvalidOperation)?.feedback;
        let shader = state.shader.as_ref().ok_or(WebGlError::InvalidOperation)?;
        let separate = state.separate();
        let slots = if separate { shader.varyings.len() } else { 1 };
        let object = self.feedback.bound_mut();
        if object.active.is_some() || object.outputs[..slots].iter().any(Option::is_none) {
            return Err(WebGlError::InvalidOperation);
        }
        if separate {
            for (index, binding) in object.outputs.iter().enumerate() {
                if let Some(binding) = binding
                    && object.outputs[..index]
                        .iter()
                        .flatten()
                        .any(|other| other.buffer == binding.buffer)
                {
                    return Err(WebGlError::InvalidOperation);
                }
            }
        }
        object.active = Some(ActiveFeedback {
            primitive,
            program,
            written: 0,
            paused: false,
        });
        Ok(())
    }
}
