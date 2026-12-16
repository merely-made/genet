// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::{Command, Reply};

impl WebGlContext {
    pub(in crate::webgl) fn shader_program_command(
        &mut self,
        command: Command,
    ) -> Result<Reply, WebGlError> {
        use Command::*;
        let reply = match command {
            CreateShader(stage) => {
                let stage = match stage {
                    0x8b31 => ShaderStage::Vertex,
                    0x8b30 => ShaderStage::Fragment,
                    _ => return Err(WebGlError::InvalidEnum),
                };
                Reply::Object(ObjectId(self.create_shader(stage).0))
            },
            ShaderSource { shader, source } => {
                // Converting the source to a string can retire the shader
                // before this command reaches the backend.
                let id = self
                    .shader_name(shader)
                    .map_err(|_| WebGlError::InvalidOperation)?;
                self.shader_source(id, &source);
                Reply::None
            },
            CompileShader(shader) => {
                let id = self.shader_name(shader)?;
                self.compile_shader(id);
                Reply::None
            },
            GetShaderParameter { shader, pname } => {
                let id = self.shader_name(shader)?;
                match pname {
                    0x8b81 => Reply::Bool(self.get_shader_compile_status(id)),
                    0x8b80 => Reply::Bool(!self.objects.contains_key(&shader)),
                    0x8b4f => Reply::Int(match self.shaders.get(&id).ok_or(WebGlError::InvalidValue)?.stage {
                        ShaderStage::Vertex => 0x8b31,
                        ShaderStage::Fragment => 0x8b30,
                    }),
                    _ => return Err(WebGlError::InvalidEnum),
                }
            },
            GetShaderInfoLog(shader) => {
                let id = self.shader_name(shader)?;
                self.get_shader_info_log(id)
                    .map_or(Reply::Null, Reply::Text)
            },
            GetTranslatedShaderSource(shader) => {
                if !self.extensions.has(extensions::DEBUG_SHADERS) {
                    return Err(WebGlError::InvalidOperation);
                }
                let shader = self.shaders.get(&self.shader_name(shader)?).ok_or(WebGlError::InvalidValue)?;
                let translation = shader.compiled.as_ref().map_or(
                    shader.previous_translation.as_str(),
                    webgl_essl::CompiledShader::wgsl,
                );
                Reply::Text(translation.to_owned())
            },
            GetShaderSource(shader) => {
                Reply::Text(self.shaders.get(&self.shader_name(shader)?).ok_or(WebGlError::InvalidValue)?.source.clone())
            },
            GetShaderPrecisionFormat([stage, format]) => {
                if !matches!(stage, 0x8b31 | 0x8b30) {
                    return Err(WebGlError::InvalidEnum);
                }
                // ESSL precision qualifiers do not narrow the WGSL scalar types.
                let (range_min, range_max, precision) = match format {
                    0x8df0..=0x8df2 => (127, 127, 23),
                    0x8df3..=0x8df5 => (31, 30, 0),
                    _ => return Err(WebGlError::InvalidEnum),
                };
                Reply::ShaderPrecisionFormat {
                    range_min,
                    range_max,
                    precision,
                }
            },
            CreateProgram => Reply::Object(ObjectId(self.create_program().0)),
            AttachShader { program, shader } => {
                let p = self.program_name(program)?;
                let s = self.shader_name(shader)?;
                self.attach_shader(p, s);
                Reply::None
            },
            DetachShader { program, shader } => {
                let p = self.program_name(program)?;
                let s = self.shader_name(shader)?;
                self.detach_shader(p, s)?;
                Reply::None
            },
            GetAttachedShaders(program) => {
                let program = self.programs.get(&self.program_name(program)?).ok_or(WebGlError::InvalidValue)?;
                Reply::ObjectList(
                    [
                        program.attached_vertex_shader,
                        program.attached_fragment_shader,
                    ]
                    .into_iter()
                    .flatten()
                    .map(|shader| ObjectId(shader.0))
                    .collect(),
                )
            },
            LinkProgram(program) => {
                let id = self.program_name(program)?;
                if self.feedback.uses_program(id) {
                    return Err(WebGlError::InvalidOperation);
                }
                self.link_program(id);
                Reply::None
            },
            ValidateProgram(program) => {
                let id = self.program_name(program)?;
                let program = self.programs.get_mut(&id).expect("live program");
                program.validate_status = program.link_status
                    && program.reflection.as_ref().is_some_and(|reflection| {
                        samplers::checked_units(reflection, &program.sampler_texture_units)
                            .all(|binding| binding.is_ok())
                    });
                if program.validate_status {
                    program.info_log.clear();
                } else if program.link_status {
                    program.info_log = "program validation failed: incompatible sampler units".into();
                } else if program.info_log.is_empty() {
                    program.info_log = "program validation failed: program is not linked".into();
                }
                Reply::None
            },
            GetProgramParameter { program, pname } => {
                let id = self.program_name(program)?;
                self.program_parameter(id, pname)?
            },
            GetProgramInfoLog(program) => {
                let id = self.program_name(program)?;
                self.get_program_info_log(id)
                    .map_or(Reply::Null, Reply::Text)
            },
            _ => unreachable!("only shader and program object commands enter this path"),
        };
        Ok(reply)
    }

    fn shader_name(&self, id: ObjectId) -> Result<WebGlShaderId, WebGlError> {
        if id == ObjectId::FOREIGN {
            return Err(WebGlError::InvalidOperation);
        }
        let shader = WebGlShaderId(id.0);
        self.shaders
            .contains_key(&shader)
            .then_some(shader)
            .ok_or(WebGlError::InvalidValue)
    }

    fn program_name(&self, id: ObjectId) -> Result<WebGlProgramId, WebGlError> {
        if id == ObjectId::FOREIGN {
            return Err(WebGlError::InvalidOperation);
        }
        let program = WebGlProgramId(id.0);
        self.programs
            .contains_key(&program)
            .then_some(program)
            .ok_or(WebGlError::InvalidValue)
    }
}
