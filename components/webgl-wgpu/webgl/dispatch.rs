// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::{Command, ContextRequest, ReadDestination, Reply};

const RGBA: u32 = 0x1908;
const UNSIGNED_BYTE: u32 = 0x1401;
const TEXTURE_2D: u32 = 0x0de1;
const TEXTURE_CUBE_MAP: u32 = 0x8513;
const DEPTH_TEST: u32 = 0x0b71;
const DITHER: u32 = 0x0bd0;
const SCISSOR_TEST: u32 = 0x0c11;
const CULL_FACE: u32 = 0x0b44;
const BLEND: u32 = 0x0be2;
const COLOR_BUFFER_BIT: u32 = 0x4000;
const DEPTH_BUFFER_BIT: u32 = 0x0100;
const STENCIL_BUFFER_BIT: u32 = 0x0400;

impl WebGlContext {
    pub fn create(
        device: wgpu::Device,
        queue: wgpu::Queue,
        request: ContextRequest,
    ) -> Result<Self, WebGlCanvasError> {
        let (width, height) = fit_drawing_buffer(&device, request.width, request.height);
        let attributes = request.attributes;
        let descriptor = WebGlCanvasDescriptor::new(width, height).with_depth(attributes.depth);
        let mut context = Self::from_wgpu_handles(device, queue, descriptor)?;
        context.profile = request.profile;
        context.context_options = ContextAttributes {
            antialias: false,
            stencil: false,
            desynchronized: false,
            ..attributes
        };
        context.initialize_default_depth();
        Ok(context)
    }

    pub fn dispatch(&mut self, command: Command) -> Reply {
        if matches!(command, Command::GetError) {
            return Reply::Int(self.get_error() as u32 as i64);
        }
        if matches!(command, Command::IsContextLost) {
            return Reply::Bool(self.lost);
        }
        if self.lost {
            return match command {
                Command::DrawingBufferInfo | Command::Resize { .. } => Reply::DrawingBuffer {
                    width: 0,
                    height: 0,
                    external_texture_key: None,
                },
                Command::GetAttribLocation { .. } | Command::GetFragDataLocation { .. } => {
                    Reply::Int(-1)
                },
                Command::GetVertexAttribOffset { .. } => Reply::Int(0),
                Command::IsEnabled(_) | Command::IsObject { .. } => Reply::Bool(false),
                _ => Reply::Null,
            };
        }
        let releases_bindings = matches!(
            command,
            Command::Delete { .. }
                | Command::BindBuffer { .. }
                | Command::BindTexture { .. }
                | Command::UseProgram(_)
                | Command::VertexAttribPointer { .. }
        );
        let result = self.execute(command);
        if releases_bindings && !self.retired_objects.is_empty() {
            self.collect_retired_objects();
        }
        match result {
            Ok(reply) => reply,
            Err(error) => {
                self.record_error(error);
                Reply::Null
            },
        }
    }

    fn execute(&mut self, command: Command) -> Result<Reply, WebGlError> {
        use Command::*;
        if self.profile != Profile::WebGl2
            && matches!(
                command,
                CreateVertexArray
                    | BindVertexArray(_)
                    | Delete {
                        kind: ObjectKind::VertexArray,
                        ..
                    }
                    | IsObject {
                        kind: ObjectKind::VertexArray,
                        ..
                    }
            )
        {
            return Err(WebGlError::InvalidOperation);
        }
        let result = match command {
            DrawingBufferInfo => self.drawing_buffer_info(),
            Resize { width, height } => {
                let (width, height) = fit_drawing_buffer(&self.canvas.device, width, height);
                if self.resize(width, height).is_err() {
                    self.lose_context();
                    return Ok(Reply::Null);
                }
                self.initialize_default_depth();
                self.drawing_buffer_info()
            },
            GetContextAttributes => Reply::Attributes(self.context_options),
            GetParameter(name) => self.parameter(name)?,
            GetError | IsContextLost => unreachable!("handled before execution"),
            ClearColor(value) => {
                self.clear_color = value.map(|channel| channel.clamp(0.0, 1.0));
                Reply::None
            },
            Clear(mask) => {
                if mask & !(COLOR_BUFFER_BIT | DEPTH_BUFFER_BIT | STENCIL_BUFFER_BIT) != 0 {
                    return Err(WebGlError::InvalidValue);
                }
                if mask & COLOR_BUFFER_BIT != 0 {
                    let [r, g, b, a] = self.clear_color.map(f64::from);
                    self.clear(wgpu::Color { r, g, b, a });
                }
                if mask & DEPTH_BUFFER_BIT != 0
                    && self.bound_framebuffer.is_none()
                    && self.canvas.has_depth()
                {
                    self.clear_depth_buffer();
                }
                Reply::None
            },
            Enable(cap) | Disable(cap) => {
                *self.capability(cap)? = matches!(command, Enable(_));
                Reply::None
            },
            IsEnabled(cap) => Reply::Bool(*self.capability(cap)?),
            BlendFunc { src, dst } => {
                self.blend = wgpu::BlendState {
                    color: blend_component(src, dst, false)?,
                    alpha: blend_component(src, dst, true)?,
                };
                Reply::None
            },
            CullFace(mode) => {
                self.cull_face = match mode {
                    0x0404 => Some(wgpu::Face::Front),
                    0x0405 => Some(wgpu::Face::Back),
                    0x0408 => None,
                    _ => return Err(WebGlError::InvalidEnum),
                };
                Reply::None
            },
            FrontFace(mode) => {
                self.front_face = match mode {
                    0x0900 => wgpu::FrontFace::Cw,
                    0x0901 => wgpu::FrontFace::Ccw,
                    _ => return Err(WebGlError::InvalidEnum),
                };
                Reply::None
            },
            ColorMask([r, g, b, a]) => {
                self.set_color_mask(r, g, b, a);
                Reply::None
            },
            Viewport {
                x,
                y,
                width,
                height,
            } => {
                self.viewport_signed(x, y, width, height)?;
                Reply::None
            },
            Scissor {
                x,
                y,
                width,
                height,
            } => {
                self.scissor_signed(x, y, width, height)?;
                Reply::None
            },
            Delete { kind, object } => {
                if object == ObjectId::FOREIGN {
                    return Err(WebGlError::InvalidOperation);
                }
                if self.objects.get(&object) == Some(&kind) {
                    self.objects.remove(&object);
                    if kind == ObjectKind::VertexArray {
                        self.delete_vertex_array(object);
                    } else {
                        if kind == ObjectKind::Buffer && self.profile == Profile::WebGl2 {
                            self.detach_deleted_buffer(WebGlBufferId(object.0));
                        }
                        self.retired_objects.push((object, kind));
                    }
                }
                Reply::None
            },
            IsObject {
                kind: ObjectKind::VertexArray,
                object,
            } => Reply::Bool(self.is_vertex_array(object)),
            IsObject { kind, object } => Reply::Bool(self.objects.get(&object) == Some(&kind)),
            CreateVertexArray => Reply::Object(self.create_vertex_array()),
            BindVertexArray(id) => {
                self.bind_vertex_array(id)?;
                Reply::None
            },
            CreateBuffer => Reply::Object(ObjectId(self.create_buffer().0)),
            BindBuffer { target, buffer } => {
                let target = buffer_target(target)?;
                let id = self
                    .optional_object(buffer, ObjectKind::Buffer)?
                    .map(WebGlBufferId);
                self.bind_buffer(target, id);
                Reply::None
            },
            BufferData {
                target,
                data,
                usage,
            } => {
                let target = buffer_target(target)?;
                if !matches!(usage, 0x88e0 | 0x88e4 | 0x88e8) {
                    return Err(WebGlError::InvalidEnum);
                }
                self.buffer_data_raw(target, data)?;
                Reply::None
            },
            CreateShader(stage) => {
                let stage = match stage {
                    0x8b31 => ShaderStage::Vertex,
                    0x8b30 => ShaderStage::Fragment,
                    _ => return Err(WebGlError::InvalidEnum),
                };
                Reply::Object(ObjectId(self.create_shader(stage).0))
            },
            ShaderSource { shader, source } => {
                let id = WebGlShaderId(self.require_object(shader, ObjectKind::Shader)?);
                self.shader_source(id, &source);
                Reply::None
            },
            CompileShader(shader) => {
                let id = WebGlShaderId(self.require_object(shader, ObjectKind::Shader)?);
                self.compile_shader(id);
                Reply::None
            },
            GetShaderParameter { shader, pname } => {
                let id = WebGlShaderId(self.require_object(shader, ObjectKind::Shader)?);
                match pname {
                    0x8b81 => Reply::Bool(self.get_shader_compile_status(id)),
                    _ => return Err(WebGlError::InvalidEnum),
                }
            },
            GetShaderInfoLog(shader) => {
                let id = WebGlShaderId(self.require_object(shader, ObjectKind::Shader)?);
                self.get_shader_info_log(id)
                    .map_or(Reply::Null, Reply::Text)
            },
            CreateProgram => Reply::Object(ObjectId(self.create_program().0)),
            AttachShader { program, shader } => {
                let p = WebGlProgramId(self.require_object(program, ObjectKind::Program)?);
                let s = WebGlShaderId(self.require_object(shader, ObjectKind::Shader)?);
                self.attach_shader(p, s);
                Reply::None
            },
            LinkProgram(program) => {
                let id = WebGlProgramId(self.require_object(program, ObjectKind::Program)?);
                self.programs
                    .get_mut(&id)
                    .expect("live program")
                    .link_revision += 1;
                self.link_program(id);
                Reply::None
            },
            GetProgramParameter { program, pname } => {
                let id = WebGlProgramId(self.require_object(program, ObjectKind::Program)?);
                self.program_parameter(id, pname)?
            },
            GetProgramInfoLog(program) => {
                let id = WebGlProgramId(self.require_object(program, ObjectKind::Program)?);
                self.get_program_info_log(id)
                    .map_or(Reply::Null, Reply::Text)
            },
            GetActiveAttrib { program, index } => {
                let id = WebGlProgramId(self.require_object(program, ObjectKind::Program)?);
                self.active_info(id, index, false)?
            },
            GetActiveUniform { program, index } => {
                let id = WebGlProgramId(self.require_object(program, ObjectKind::Program)?);
                self.active_info(id, index, true)?
            },
            GetFragDataLocation { program, name } => {
                if self.profile != Profile::WebGl2 {
                    return Err(WebGlError::InvalidOperation);
                }
                let id = WebGlProgramId(self.require_object(program, ObjectKind::Program)?);
                self.fragment_data_location(id, &name)?
            },
            UseProgram(program) => {
                let id = self
                    .optional_object(program, ObjectKind::Program)?
                    .map(WebGlProgramId);
                self.use_program(id);
                Reply::None
            },
            GetAttribLocation { program, name } => {
                let id = WebGlProgramId(self.require_object(program, ObjectKind::Program)?);
                Reply::Int(i64::from(self.get_attrib_location(id, &name)))
            },
            BindAttribLocation {
                program,
                index,
                name,
            } => {
                let id = WebGlProgramId(self.require_object(program, ObjectKind::Program)?);
                self.bind_attrib_location(id, index, name)?;
                Reply::None
            },
            GetUniformLocation { program, name } => {
                let id = WebGlProgramId(self.require_object(program, ObjectKind::Program)?);
                let Some(location) = self.get_uniform_location(id, &name) else {
                    return Ok(Reply::Null);
                };
                let revision = self.programs[&id].link_revision;
                let handle = self.allocate_object(ObjectKind::UniformLocation);
                self.uniform_locations.insert(handle, (location, revision));
                Reply::Object(handle)
            },
            GetUniform { program, location } => {
                let id = WebGlProgramId(self.require_object(program, ObjectKind::Program)?);
                Reply::Uniform(self.get_uniform(id, location)?)
            },
            command @ (EnableVertexAttribArray(_)
            | DisableVertexAttribArray(_)
            | VertexAttrib { .. }
            | VertexAttribList { .. }
            | GetVertexAttrib { .. }
            | GetVertexAttribOffset { .. }
            | VertexAttribPointer { .. }) => self.execute_vertex_attrib_command(command)?,
            command @ (Uniform1f { .. }
            | Uniform2f { .. }
            | Uniform3f { .. }
            | Uniform4f { .. }
            | Uniform1fv { .. }
            | Uniform2fv { .. }
            | Uniform3fv { .. }
            | Uniform4fv { .. }
            | UniformMatrix2fv { .. }
            | UniformMatrix3fv { .. }
            | UniformMatrix4fv { .. }
            | UniformMatrix2x3fv { .. }
            | UniformMatrix2x4fv { .. }
            | UniformMatrix3x2fv { .. }
            | UniformMatrix3x4fv { .. }
            | UniformMatrix4x2fv { .. }
            | UniformMatrix4x3fv { .. }) => {
                self.dispatch_float_uniform(command)?;
                Reply::None
            },
            command @ (Uniform1i { .. }
            | Uniform2i { .. }
            | Uniform3i { .. }
            | Uniform4i { .. }
            | Uniform1iv { .. }
            | Uniform2iv { .. }
            | Uniform3iv { .. }
            | Uniform4iv { .. }) => {
                self.dispatch_int_uniform(command)?;
                Reply::None
            },
            command @ (Uniform1ui { .. }
            | Uniform2ui { .. }
            | Uniform3ui { .. }
            | Uniform4ui { .. }
            | Uniform1uiv { .. }
            | Uniform2uiv { .. }
            | Uniform3uiv { .. }
            | Uniform4uiv { .. }) => {
                if self.profile != Profile::WebGl2 {
                    return Err(WebGlError::InvalidOperation);
                }
                self.dispatch_uint_uniform(command)?;
                Reply::None
            },
            CreateTexture => Reply::Object(ObjectId(self.create_texture().0)),
            BindTexture { target, texture } => {
                let id = self
                    .optional_object(texture, ObjectKind::Texture)?
                    .map(WebGlTextureId);
                match target {
                    TEXTURE_2D => self.bind_texture_2d(id),
                    TEXTURE_CUBE_MAP => self.bind_texture_cube(id),
                    _ => return Err(WebGlError::InvalidEnum),
                }
                Reply::None
            },
            ActiveTexture(unit) => {
                let index = unit.checked_sub(0x84c0).ok_or(WebGlError::InvalidEnum)?;
                self.active_texture(index);
                Reply::None
            },
            PixelStorei { pname, value } => {
                match pname {
                    0x0d05 | 0x0cf5 => {
                        if !matches!(value, 1 | 2 | 4 | 8) {
                            return Err(WebGlError::InvalidValue);
                        }
                        if pname == 0x0d05 {
                            self.pack_alignment = value as u32;
                        } else {
                            self.unpack_alignment = value as u32;
                        }
                    },
                    0x9240 => self.unpack_flip_y = value != 0,
                    0x9241 => self.unpack_premultiply_alpha = value != 0,
                    0x9243 if matches!(value, 0 | 0x9244) => self.unpack_color_conversion = value,
                    _ => return Err(WebGlError::InvalidEnum),
                }
                Reply::None
            },
            TexImage2D {
                target,
                level,
                internal_format,
                width,
                height,
                border,
                format,
                ty,
                pixels,
            } => {
                if target != TEXTURE_2D {
                    return Err(WebGlError::InvalidEnum);
                }
                if level != 0 || border != 0 || width < 0 || height < 0 {
                    return Err(WebGlError::InvalidValue);
                }
                let format = formats::upload_format(self.profile, internal_format, format, ty)
                    .ok_or(WebGlError::InvalidEnum)?;
                if pixels
                    .as_ref()
                    .is_some_and(|data| data.kind != format.view_kind())
                {
                    return Err(WebGlError::InvalidOperation);
                }
                self.upload_base_texture(
                    format,
                    width as u32,
                    height as u32,
                    pixels.as_ref().map(|data| data.bytes.as_slice()),
                )?;
                Reply::None
            },
            command @ (DrawArrays { .. } | DrawElements { .. }) => {
                self.execute_draw_command(command)?
            },
            ReadPixels {
                x,
                y,
                width,
                height,
                format,
                ty,
                destination,
            } => {
                if format != RGBA || ty != UNSIGNED_BYTE {
                    return Err(WebGlError::InvalidEnum);
                }
                if width < 0 || height < 0 || destination == ReadDestination::Null {
                    return Err(WebGlError::InvalidValue);
                }
                let ReadDestination::Bytes(destination_bytes) = destination else {
                    return Err(WebGlError::InvalidOperation);
                };
                let row_bytes = width as u64 * 4;
                let stride = row_bytes.next_multiple_of(u64::from(self.pack_alignment));
                let required = if height == 0 {
                    0
                } else {
                    (height as u64 - 1) * stride + row_bytes
                };
                if required > destination_bytes {
                    return Err(WebGlError::InvalidOperation);
                }
                self.read_webgl_rgba8(x, y, width, height, stride)?
            },
        };
        Ok(result)
    }

    pub(super) fn allocate_object(&mut self, kind: ObjectKind) -> ObjectId {
        let id = ObjectId(self.next_object_id);
        self.next_object_id += 1;
        self.objects.insert(id, kind);
        id
    }

    fn require_object(&self, object: ObjectId, kind: ObjectKind) -> Result<u64, WebGlError> {
        if self.objects.get(&object) == Some(&kind) {
            Ok(object.0)
        } else {
            Err(WebGlError::InvalidOperation)
        }
    }

    fn optional_object(
        &self,
        object: ObjectId,
        kind: ObjectKind,
    ) -> Result<Option<u64>, WebGlError> {
        if object == ObjectId::NULL {
            return Ok(None);
        }
        self.require_object(object, kind).map(Some)
    }

    fn drawing_buffer_info(&self) -> Reply {
        let (width, height) = self.canvas.output.size;
        Reply::DrawingBuffer {
            width,
            height,
            external_texture_key: None,
        }
    }

    pub(super) fn capability(&mut self, cap: u32) -> Result<&mut bool, WebGlError> {
        match cap {
            DEPTH_TEST => Ok(&mut self.depth_test_enabled),
            DITHER => Ok(&mut self.dither_enabled),
            SCISSOR_TEST => Ok(&mut self.scissor_test_enabled),
            CULL_FACE => Ok(&mut self.cull_enabled),
            BLEND => Ok(&mut self.blend_enabled),
            _ => Err(WebGlError::InvalidEnum),
        }
    }
}

fn blend_component(src: u32, dst: u32, alpha: bool) -> Result<wgpu::BlendComponent, WebGlError> {
    use wgpu::BlendFactor as F;
    let factor = |value| match value {
        0 => Ok(F::Zero),
        1 => Ok(F::One),
        0x0300 => Ok(if alpha { F::SrcAlpha } else { F::Src }),
        0x0301 => Ok(if alpha {
            F::OneMinusSrcAlpha
        } else {
            F::OneMinusSrc
        }),
        0x0302 => Ok(F::SrcAlpha),
        0x0303 => Ok(F::OneMinusSrcAlpha),
        0x0304 => Ok(F::DstAlpha),
        0x0305 => Ok(F::OneMinusDstAlpha),
        0x0306 => Ok(if alpha { F::DstAlpha } else { F::Dst }),
        0x0307 => Ok(if alpha {
            F::OneMinusDstAlpha
        } else {
            F::OneMinusDst
        }),
        0x0308 if !alpha => Ok(F::SrcAlphaSaturated),
        0x0308 => Ok(F::One),
        _ => Err(WebGlError::InvalidEnum),
    };
    Ok(wgpu::BlendComponent {
        src_factor: factor(src)?,
        dst_factor: factor(dst)?,
        operation: wgpu::BlendOperation::Add,
    })
}

fn fit_drawing_buffer(device: &wgpu::Device, width: u32, height: u32) -> (u32, u32) {
    let max = device.limits().max_texture_dimension_2d;
    (width.clamp(1, max), height.clamp(1, max))
}

fn buffer_target(value: u32) -> Result<BufferTarget, WebGlError> {
    match value {
        0x8892 => Ok(BufferTarget::ArrayBuffer),
        0x8893 => Ok(BufferTarget::ElementArrayBuffer),
        _ => Err(WebGlError::InvalidEnum),
    }
}
