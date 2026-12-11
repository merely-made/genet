/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::*;
use crate::shader::ShaderTranslationError;

mod commands;

impl ProgramObject {
    fn attachment_mut(&mut self, stage: ShaderStage) -> &mut Option<WebGlShaderId> {
        match stage {
            ShaderStage::Vertex => &mut self.attached_vertex_shader,
            ShaderStage::Fragment => &mut self.attached_fragment_shader,
        }
    }
}

impl WebGlContext {
    pub fn create_shader(&mut self, stage: ShaderStage) -> WebGlShaderId {
        let id = WebGlShaderId(self.allocate_object(ObjectKind::Shader).0);
        self.shaders.insert(
            id,
            ShaderObject {
                stage,
                source: String::new(),
                source_revision: 0,
                compiled: None,
                compiled_revision: None,
                compile_status: false,
                info_log: String::new(),
            },
        );
        id
    }

    pub fn shader_source(&mut self, shader: WebGlShaderId, source: &str) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        let Some(shader) = self.shaders.get_mut(&shader) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        shader.source = source.to_string();
        shader.source_revision += 1;
        shader.compiled = None;
        shader.compiled_revision = None;
        shader.compile_status = false;
        shader.info_log.clear();
    }

    pub fn compile_shader(&mut self, shader: WebGlShaderId) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        let fragment_outputs = self.color_slot_limit() as u32;
        let Some(shader) = self.shaders.get_mut(&shader) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        // Each invocation produces an artifact for this exact source revision.
        // A failed recompile must not leave the previous artifact linkable.
        shader.compiled = None;
        shader.compiled_revision = None;
        shader.compile_status = false;
        let stage = match shader.stage {
            ShaderStage::Vertex => webgl_essl::validate::ShaderStage::Vertex,
            ShaderStage::Fragment => webgl_essl::validate::ShaderStage::Fragment,
        };
        let device_limits = self.canvas.device.limits();
        let location_limits = webgl_essl::validate::StageLocationLimits {
            vertex_attributes: device_limits
                .max_vertex_attributes
                .min(MAX_VERTEX_ATTRIBS as u32),
            fragment_outputs,
        };
        let uniform_limits = uniform_buffers::default_uniform_limits(&device_limits);
        let extensions = webgl_essl::ShaderExtensions {
            ext_frag_depth: self.profile == Profile::WebGl1
                && self.extensions.has(super::extensions::FRAG_DEPTH),
            oes_standard_derivatives: self.profile == Profile::WebGl1
                && self.extensions.has(super::extensions::STANDARD_DERIVATIVES),
        };
        match compile_canonical_source(
            &shader.source,
            stage,
            location_limits,
            uniform_limits,
            extensions,
        ) {
            Ok(compiled) if self.profile == Profile::WebGl1 && compiled.version() != 100 => {
                shader.info_log = "WebGL 1 requires GLSL ES 1.00".into();
            },
            Ok(compiled) => {
                shader.info_log = compiled.info_log().to_owned();
                shader.compiled = Some(compiled);
                shader.compiled_revision = Some(shader.source_revision);
                shader.compile_status = true;
            },
            Err(error) => {
                shader.compile_status = false;
                shader.info_log = format!("{:?} shader compile failed: {error}", shader.stage);
            },
        }
    }

    pub fn get_shader_compile_status(&mut self, shader: WebGlShaderId) -> bool {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return false;
        }
        let Some(shader) = self.shaders.get(&shader) else {
            self.record_error(WebGlError::InvalidOperation);
            return false;
        };
        shader.compile_status
    }

    pub fn get_shader_info_log(&mut self, shader: WebGlShaderId) -> Option<String> {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return None;
        }
        let Some(shader) = self.shaders.get(&shader) else {
            self.record_error(WebGlError::InvalidOperation);
            return None;
        };
        Some(shader.info_log.clone())
    }

    pub fn create_program(&mut self) -> WebGlProgramId {
        let id = WebGlProgramId(self.allocate_object(ObjectKind::Program).0);
        self.programs.insert(
            id,
            ProgramObject {
                link_revision: 0,
                attached_vertex_shader: None,
                attached_fragment_shader: None,
                requested_attribute_locations: HashMap::new(),
                attribute_locations: Vec::new(),
                translated: None,
                reflection: None,
                pipelines: HashMap::new(),
                feedback: feedback::ProgramFeedback::default(),
                uniform_block_bytes: Vec::new(),
                uniform_block_bindings: Vec::new(),
                sampler_texture_units: Vec::new(),
                link_status: false,
                info_log: String::new(),
            },
        );
        id
    }

    pub fn attach_shader(&mut self, program: WebGlProgramId, shader: WebGlShaderId) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        let Some(shader_object) = self.shaders.get(&shader) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(program) = self.programs.get_mut(&program) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let attachment = program.attachment_mut(shader_object.stage);
        if attachment.is_some() {
            self.record_error(WebGlError::InvalidOperation);
            return;
        }
        *attachment = Some(shader);
    }

    pub(super) fn detach_shader(
        &mut self,
        program: WebGlProgramId,
        shader: WebGlShaderId,
    ) -> Result<(), WebGlError> {
        let stage = self.shaders[&shader].stage;
        let attachment = self
            .programs
            .get_mut(&program)
            .expect("validated program")
            .attachment_mut(stage);
        if *attachment != Some(shader) {
            return Err(WebGlError::InvalidOperation);
        }
        // Attachments affect the next link. The current executable and its
        // reflection still belong to the last completed link.
        *attachment = None;
        Ok(())
    }

    pub fn link_program(&mut self, program: WebGlProgramId) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        let Some((vertex_shader_id, fragment_shader_id)) =
            self.programs.get(&program).and_then(|program| {
                Some((
                    program.attached_vertex_shader?,
                    program.attached_fragment_shader?,
                ))
            })
        else {
            self.set_program_link_failure(program, "program link failed: missing shader stage");
            return;
        };
        let Some(vertex_shader) = self.shaders.get(&vertex_shader_id) else {
            self.set_program_link_failure(program, "program link failed: missing vertex shader");
            return;
        };
        let Some(fragment_shader) = self.shaders.get(&fragment_shader_id) else {
            self.set_program_link_failure(program, "program link failed: missing fragment shader");
            return;
        };
        if !vertex_shader.compile_status
            || !fragment_shader.compile_status
            || vertex_shader.compiled.is_none()
            || fragment_shader.compiled.is_none()
            || vertex_shader.compiled_revision != Some(vertex_shader.source_revision)
            || fragment_shader.compiled_revision != Some(fragment_shader.source_revision)
        {
            self.set_program_link_failure(
                program,
                "program link failed: attached shader did not compile",
            );
            return;
        }
        let vertex_compiled = vertex_shader.compiled.as_ref().expect("checked above");
        let fragment_compiled = fragment_shader.compiled.as_ref().expect("checked above");
        let feedback = match self.programs[&program]
            .feedback
            .link(vertex_compiled, fragment_compiled)
        {
            Ok(capture) => capture,
            Err(error) => {
                self.set_program_link_failure(
                    program,
                    &format!("transform feedback link failed: {error}"),
                );
                return;
            },
        };
        debug_assert_eq!(vertex_compiled.source(), vertex_shader.source);
        debug_assert_eq!(fragment_compiled.source(), fragment_shader.source);
        let cache_key = canonical_essl_cache_key(
            vertex_compiled.source(),
            fragment_compiled.source(),
            [vertex_compiled.extensions(), fragment_compiled.extensions()],
        );
        let cached = self.translated_programs.get(&cache_key).cloned();
        let translation = match cached {
            Some(translated) => Ok(translated),
            None => translate_compiled_essl_pair(vertex_compiled, fragment_compiled),
        };
        let translated = match translation {
            Ok(translated) => translated,
            Err(ShaderTranslationError::UnsupportedCanonicalPair) => {
                self.set_program_link_failure(program, "program link failed: interface validation");
                return;
            },
            Err(error) => {
                self.set_program_link_failure(program, &format!("program link failed: {error}"));
                return;
            },
        };
        self.translated_programs
            .entry(cache_key)
            .or_insert_with(|| translated.clone());
        let reflection = translated.reflection.clone();
        if let Err(message) =
            uniform_buffers::validate_uniform_blocks(&self.canvas.device, &reflection)
        {
            self.set_program_link_failure(program, message);
            return;
        }
        let Some(program_object) = self.programs.get_mut(&program) else {
            self.record_error(WebGlError::InvalidOperation);
            return;
        };
        let Some(attribute_locations) =
            assign_attribute_locations(&reflection, &program_object.requested_attribute_locations)
        else {
            self.set_program_link_failure(
                program,
                "program link failed: conflicting vertex attribute locations",
            );
            return;
        };
        program_object.attribute_locations = attribute_locations;
        program_object.translated = Some(translated);
        program_object.uniform_block_bytes = vec![0u8; reflection.uniform_block_size as usize];
        program_object.uniform_block_bindings = vec![0; reflection.uniform_blocks.len()];
        // WebGL initializes sampler uniforms to texture unit 0. Keeping them
        // unset here makes helper programs that rely on the default sampler
        // value fail at draw time even though link succeeds.
        program_object.sampler_texture_units = vec![Some(0); reflection.samplers.len()];
        program_object.reflection = Some(reflection);
        program_object.pipelines.clear();
        program_object.feedback.install(feedback);
        program_object.link_status = true;
        program_object.info_log.clear();
    }

    pub fn get_program_link_status(&mut self, program: WebGlProgramId) -> bool {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return false;
        }
        let Some(program) = self.programs.get(&program) else {
            self.record_error(WebGlError::InvalidOperation);
            return false;
        };
        program.link_status
    }

    pub fn get_program_info_log(&mut self, program: WebGlProgramId) -> Option<String> {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return None;
        }
        let Some(program) = self.programs.get(&program) else {
            self.record_error(WebGlError::InvalidOperation);
            return None;
        };
        Some(program.info_log.clone())
    }

    pub fn create_program_from_essl(
        &mut self,
        vertex_source: &str,
        fragment_source: &str,
    ) -> Option<WebGlProgramId> {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return None;
        }
        let vertex_shader = self.create_shader(ShaderStage::Vertex);
        self.shader_source(vertex_shader, vertex_source);
        self.compile_shader(vertex_shader);
        if !self.get_shader_compile_status(vertex_shader) {
            self.record_error(WebGlError::InvalidOperation);
            return None;
        }
        let fragment_shader = self.create_shader(ShaderStage::Fragment);
        self.shader_source(fragment_shader, fragment_source);
        self.compile_shader(fragment_shader);
        if !self.get_shader_compile_status(fragment_shader) {
            self.record_error(WebGlError::InvalidOperation);
            return None;
        }
        let program = self.create_program();
        self.attach_shader(program, vertex_shader);
        self.attach_shader(program, fragment_shader);
        self.link_program(program);
        if self.get_program_link_status(program) {
            Some(program)
        } else {
            self.record_error(WebGlError::InvalidOperation);
            None
        }
    }

    pub fn use_program(&mut self, program: Option<WebGlProgramId>) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        if let Some(id) = program {
            let Some(program) = self.programs.get(&id) else {
                self.record_error(WebGlError::InvalidOperation);
                return;
            };
            if !program.link_status {
                self.record_error(WebGlError::InvalidOperation);
                return;
            }
        }
        self.current_program = program;
    }

    pub fn get_attrib_location(&mut self, program: WebGlProgramId, name: &str) -> i32 {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return -1;
        }
        if name.len() > 256 {
            self.record_error(WebGlError::InvalidValue);
            return -1;
        }
        let Some(program) = self.programs.get(&program) else {
            self.record_error(WebGlError::InvalidOperation);
            return -1;
        };
        let Some(reflection) = program.reflection.as_ref() else {
            self.record_error(WebGlError::InvalidOperation);
            return -1;
        };
        reflection
            .attributes
            .iter()
            .zip(&program.attribute_locations)
            .find(|(attribute, _)| attribute.name == name)
            .and_then(|(_, location)| *location)
            .map_or(-1, |location| location as i32)
    }

    pub(super) fn bind_attrib_location(
        &mut self,
        program: WebGlProgramId,
        index: u32,
        name: String,
    ) -> Result<(), WebGlError> {
        if index as usize >= MAX_VERTEX_ATTRIBS || name.len() > 256 {
            return Err(WebGlError::InvalidValue);
        }
        if name.starts_with("gl_") || name.starts_with("webgl_") || name.starts_with("_webgl_") {
            return Err(WebGlError::InvalidOperation);
        }
        let program = self
            .programs
            .get_mut(&program)
            .ok_or(WebGlError::InvalidOperation)?;
        program.requested_attribute_locations.insert(name, index);
        Ok(())
    }

    pub(super) fn live_uniform(&self, id: ObjectId) -> Result<WebGlUniformLocation, WebGlError> {
        let &(location, revision) = self
            .uniform_locations
            .get(&id)
            .ok_or(WebGlError::InvalidOperation)?;
        let program = self
            .programs
            .get(&location.program)
            .ok_or(WebGlError::InvalidOperation)?;
        if program.link_revision != revision {
            return Err(WebGlError::InvalidOperation);
        }
        Ok(location)
    }

    pub fn get_uniform_location(
        &mut self,
        program: WebGlProgramId,
        name: &str,
    ) -> Option<WebGlUniformLocation> {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return None;
        }
        let Some(program_object) = self.programs.get(&program) else {
            self.record_error(WebGlError::InvalidOperation);
            return None;
        };
        let Some(reflection) = program_object.reflection.as_ref() else {
            self.record_error(WebGlError::InvalidOperation);
            return None;
        };
        let indexed_name = name
            .strip_suffix(']')
            .and_then(|name| name.rsplit_once('['));
        let (base, element) = match indexed_name {
            Some((base, element)) => (base, element.parse::<u32>().ok()?),
            None => (name, 0),
        };
        let active = reflection.active_uniforms.iter().find(|uniform| {
            if uniform.array_length.is_some() {
                uniform.name.strip_suffix("[0]") == Some(base)
            } else {
                indexed_name.is_none() && uniform.name == name
            }
        })?;
        if element >= active.size {
            return None;
        }
        if let Some((index, uniform)) = reflection
            .uniforms
            .iter()
            .enumerate()
            .find(|(_, u)| u.name == base)
        {
            if indexed_name.is_some()
                && !uniform.array_length.is_some_and(|length| element < length)
            {
                return None;
            }
            return Some(WebGlUniformLocation {
                program,
                slot: UniformSlot::BlockMember {
                    index: index as u32,
                    element,
                },
            });
        }
        if let Some((index, _)) = reflection
            .samplers
            .iter()
            .enumerate()
            .find(|(_, s)| s.name == name)
        {
            return Some(WebGlUniformLocation {
                program,
                slot: UniformSlot::Sampler {
                    index: index as u32,
                },
            });
        }
        None
    }

    pub fn enable_vertex_attrib_array(&mut self, index: u32) {
        if let Err(error) = self.set_vertex_attrib_array(index, true) {
            self.record_error(error);
        }
    }

    pub fn vertex_attrib_pointer_f32(
        &mut self,
        index: u32,
        size: u32,
        normalized: bool,
        stride: u64,
        offset: u64,
    ) {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return;
        }
        let pointer = VertexAttribState {
            size,
            ty: 0x1406,
            normalized,
            stride,
            offset,
            ..Default::default()
        };
        if let Err(error) = self.set_attrib_pointer(index, pointer) {
            self.record_error(error);
        }
    }
}

fn assign_attribute_locations(
    reflection: &ProgramReflection,
    requested: &HashMap<String, u32>,
) -> Option<Vec<Option<u32>>> {
    let mut occupied = [false; MAX_VERTEX_ATTRIBS];
    let mut active_slots = [(false, None); MAX_VERTEX_ATTRIBS];
    if reflection.attributes.len() > active_slots.len() {
        return None;
    }
    for (slot, attribute) in active_slots.iter_mut().zip(&reflection.attributes) {
        let active = reflection
            .active_attributes
            .iter()
            .any(|active| active.name == attribute.name);
        if !active {
            continue;
        }
        slot.0 = true;
        let assigned = if reflection
            .explicit_attribute_locations
            .contains(&attribute.location)
        {
            Some(attribute.location)
        } else {
            requested.get(&attribute.name).copied()
        };
        if let Some(index) = assigned {
            if std::mem::replace(occupied.get_mut(index as usize)?, true) {
                return None;
            }
            slot.1 = Some(index);
        }
    }
    let mut locations = Vec::with_capacity(reflection.attributes.len());
    for &(active, assigned) in &active_slots[..reflection.attributes.len()] {
        let mut location = assigned;
        if active && assigned.is_none() {
            let first_free = occupied.iter_mut().position(|occupied| !*occupied)?;
            occupied[first_free] = true;
            location = Some(first_free as u32);
        }
        locations.push(location);
    }
    Some(locations)
}
