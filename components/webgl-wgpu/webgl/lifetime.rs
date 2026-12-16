// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::framebuffers::FramebufferAttachment;
use super::*;

impl WebGlContext {
    pub fn is_lost(&self) -> bool {
        self.lost
    }

    /// At the context cap, can giving up this context make an otherwise
    /// over-budget request fit? Creation uses one RGBA8 attachment plus
    /// one four-byte attachment for either or both depth and stencil.
    pub fn replacement_needs_eviction(&self, request: webgl_api::ContextRequest) -> bool {
        let device = &self.canvas.device;
        let (width, height) = dispatch::fit_drawing_buffer(device, request.width, request.height);
        let bytes_per_pixel = if request.attributes.depth || request.attributes.stencil {
            8
        } else {
            4
        };
        device.needs_replacement_credit(u64::from(width) * u64::from(height) * bytes_per_pixel)
    }

    // A JS lookup still creates a fresh wrapper. The numeric handle names
    // one resolved slot (including its array element) in one link generation.
    pub(super) fn uniform_handle(&mut self, location: WebGlUniformLocation) -> Result<ObjectId, WebGlError> {
        let program = self.programs.get(&location.program).ok_or(WebGlError::InvalidOperation)?;
        if let Some(&id) = program.locations.get(&location.slot) {
            return Ok(id);
        }
        let id = self.allocate_object(ObjectKind::UniformLocation);
        self.programs
            .get_mut(&location.program)
            .ok_or(WebGlError::InvalidOperation)?
            .locations
            .insert(location.slot, id);
        self.uniform_locations.insert(id, location);
        Ok(id)
    }

    pub(super) fn retire_locations(&mut self, id: WebGlProgramId) {
        if let Some(program) = self.programs.get_mut(&id) {
            for (_, handle) in program.locations.drain() {
                self.uniform_locations.remove(&handle);
                self.objects.remove(&handle);
            }
        }
    }

    pub(super) fn is_object(&self, kind: ObjectKind, object: ObjectId) -> bool {
        match kind {
            ObjectKind::Buffer => {
                self.object_name_exists(object, kind)
                    && self.buffer_types.contains_key(&WebGlBufferId(object.0))
            },
            ObjectKind::Texture => {
                self.object_name_exists(object, kind)
                    && self.texture_targets.contains_key(&WebGlTextureId(object.0))
            },
            ObjectKind::VertexArray => self.is_vertex_array(object),
            ObjectKind::Framebuffer => self.is_framebuffer(object),
            ObjectKind::Renderbuffer => self.is_renderbuffer(object),
            ObjectKind::TransformFeedback => self.is_feedback(object),
            ObjectKind::Query => self.queries.is_query(object),
            _ => self.object_name_exists(object, kind),
        }
    }

    fn object_name_exists(&self, object: ObjectId, kind: ObjectKind) -> bool {
        // GL defers deletion of shaders still attached and programs still in use.
        // Other object kinds can hold storage through a surviving attachment without
        // keeping their public object name valid.
        match kind {
            ObjectKind::Shader => self.shaders.contains_key(&WebGlShaderId(object.0)),
            ObjectKind::Program => self.programs.contains_key(&WebGlProgramId(object.0)),
            _ => self.objects.get(&object) == Some(&kind),
        }
    }

    pub(super) fn delete_object(
        &mut self,
        kind: ObjectKind,
        object: ObjectId,
    ) -> Result<(), WebGlError> {
        if object == ObjectId::FOREIGN {
            return Err(WebGlError::InvalidOperation);
        }
        if self.objects.get(&object) != Some(&kind) {
            return Ok(());
        }
        match kind {
            ObjectKind::TransformFeedback => self.feedback.prepare_delete(object)?,
            ObjectKind::Buffer => {
                let id = WebGlBufferId(object.0);
                if self.feedback.output_bound(id) {
                    return Err(WebGlError::InvalidOperation);
                }
                self.detach_deleted_buffer(id);
                self.feedback.detach_buffer(id);
                self.uniform_buffers.detach(id);
            },
            ObjectKind::Framebuffer => {
                self.unbind_deleted_framebuffer(WebGlFramebufferId(object.0))
            },
            ObjectKind::Texture => self.detach_deleted_texture(WebGlTextureId(object.0)),
            ObjectKind::Renderbuffer => {
                self.detach_deleted_renderbuffer(WebGlRenderbufferId(object.0))
            },
            ObjectKind::VertexArray => self.delete_vertex_array(object),
            _ => {},
        }
        self.objects.remove(&object);
        self.canvas.queue.flush();
        self.retired_objects.push((object, kind));
        Ok(())
    }

    pub(super) fn allocate_object(&mut self, kind: ObjectKind) -> ObjectId {
        let id = ObjectId(self.next_object_id);
        self.next_object_id += 1;
        self.objects.insert(id, kind);
        id
    }

    pub(super) fn require_object(
        &self,
        object: ObjectId,
        kind: ObjectKind,
    ) -> Result<u64, WebGlError> {
        if self.object_name_exists(object, kind) {
            Ok(object.0)
        } else {
            Err(WebGlError::InvalidOperation)
        }
    }

    pub(super) fn optional_object(
        &self,
        object: ObjectId,
        kind: ObjectKind,
    ) -> Result<Option<u64>, WebGlError> {
        if object == ObjectId::NULL {
            return Ok(None);
        }
        self.require_object(object, kind).map(Some)
    }

    pub(super) fn collect_retired_objects(&mut self) {
        // Program and framebuffer retirement can release shaders and attachments.
        // Recheck retained names until those dependencies have settled.
        let mut retained = std::mem::take(&mut self.retired_objects);
        loop {
            let before = retained.len();
            retained.retain(|&(object, kind)| !self.release_unreferenced(object, kind));
            if retained.len() == before {
                break;
            }
        }
        self.retired_objects = retained;
    }

    fn release_unreferenced(&mut self, object: ObjectId, kind: ObjectKind) -> bool {
        match kind {
            ObjectKind::Buffer => {
                let id = WebGlBufferId(object.0);
                if self.bound_array_buffer == Some(id)
                    || self.feedback.references_buffer(id)
                    || self.uniform_buffers.references(id)
                    || self.bound_pixel_unpack_buffer == Some(id)
                    || self.bound_pixel_pack_buffer == Some(id)
                    || self.default_vertex_array.references(id)
                    || self.vertex_arrays.values().any(|vao| vao.references(id))
                {
                    return false;
                }
                if let Some(old) = self.buffers.remove(&id) {
                    for program in self.programs.values_mut() {
                        program.bindings.release_buffer(&old.buffer);
                    }
                }
                self.buffer_types.remove(&id);
            },
            ObjectKind::Texture => {
                let id = WebGlTextureId(object.0);
                if self.bound_texture_2d_units.contains(&Some(id))
                    || self.bound_texture_cube_units.contains(&Some(id))
                    || self.bound_texture_3d_units.contains(&Some(id))
                    || self.bound_texture_array_units.contains(&Some(id))
                    || self
                        .framebuffers
                        .values()
                        .flat_map(FramebufferObject::attachments)
                        .any(|image| matches!(image, FramebufferAttachment::Texture(texture) if texture.id == id))
                {
                    return false;
                }
                self.sampling_views.invalidate(id);
                for program in self.programs.values_mut() {
                    program.bindings.release_texture(id);
                }
                self.textures.remove(&id);
                self.texture_sampling.remove(&id);
                self.texture_targets.remove(&id);
                self.texture_levels.remove(&id);
            },
            ObjectKind::Framebuffer => {
                let id = WebGlFramebufferId(object.0);
                if self.bound_framebuffer == Some(id) || self.read_framebuffer == Some(id) {
                    return false;
                }
                self.framebuffers.remove(&id);
            },
            ObjectKind::Renderbuffer => {
                let id = WebGlRenderbufferId(object.0);
                if self.bound_renderbuffer == Some(id)
                    || self
                        .framebuffers
                        .values()
                        .flat_map(FramebufferObject::attachments)
                        .any(|image| image == FramebufferAttachment::Renderbuffer(id))
                {
                    return false;
                }
                self.renderbuffers.remove(&id);
            },
            ObjectKind::Shader => {
                let id = WebGlShaderId(object.0);
                if self.programs.values().any(|program| {
                    program.attached_vertex_shader == Some(id)
                        || program.attached_fragment_shader == Some(id)
                }) {
                    return false;
                }
                self.shaders.remove(&id);
            },
            ObjectKind::Program => {
                let id = WebGlProgramId(object.0);
                if self.current_program == Some(id) || self.feedback.uses_program(id) {
                    return false;
                }
                self.retire_locations(id);
                self.programs.remove(&id);
            },
            ObjectKind::UniformLocation => {
                self.uniform_locations.remove(&object);
            },
            ObjectKind::VertexArray => {
                self.vertex_arrays.remove(&object);
            },
            ObjectKind::Sync => {
                self.pending_syncs.remove(&object.0);
            },
            ObjectKind::Query => self.queries.delete(object),
            ObjectKind::Sampler => {
                self.sampler_objects.remove(&object);
                for unit in &mut self.bound_samplers {
                    if *unit == Some(object) {
                        *unit = None;
                    }
                }
            },
            ObjectKind::TransformFeedback => {},
        }
        true
    }
}
