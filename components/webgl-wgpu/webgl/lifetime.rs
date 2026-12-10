// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::framebuffers::FramebufferAttachment;
use super::*;

impl WebGlContext {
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
        if self.objects.get(&object) == Some(&kind) {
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
                    || self.bound_pixel_unpack_buffer == Some(id)
                    || self.default_vertex_array.references(id)
                    || self.vertex_arrays.values().any(|vao| vao.references(id))
                {
                    return false;
                }
                self.buffers.remove(&id);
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
                        .any(|fbo| matches!(fbo.color, Some(FramebufferAttachment::Texture(texture)) if texture.id == id))
                {
                    return false;
                }
                self.textures.remove(&id);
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
                        .any(|fbo| matches!(fbo.color, Some(FramebufferAttachment::Renderbuffer(attached)) if attached == id))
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
                if self.current_program == Some(id) {
                    return false;
                }
                self.programs.remove(&id);
                self.uniform_locations.retain(|handle, (location, _)| {
                    if location.program == id {
                        self.objects.remove(handle);
                        false
                    } else {
                        true
                    }
                });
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
            ObjectKind::Sampler | ObjectKind::Query | ObjectKind::TransformFeedback => {},
        }
        true
    }
}
