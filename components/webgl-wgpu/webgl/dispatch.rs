// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::buffer_read::buffer_target;
use super::*;
use webgl_api::{Command, ContextRequest, Reply};

const DEPTH_TEST: u32 = 0x0b71;
const DITHER: u32 = 0x0bd0;
const SCISSOR_TEST: u32 = 0x0c11;
const CULL_FACE: u32 = 0x0b44;
const BLEND: u32 = 0x0be2;

impl WebGlContext {
    pub fn create(
        device: impl Into<crate::WebGlDevice>,
        queue: wgpu::Queue,
        request: ContextRequest,
    ) -> Result<Self, WebGlCanvasError> {
        let device = device.into();
        let (width, height) = fit_drawing_buffer(&device, request.width, request.height);
        let attributes = request.attributes;
        let alpha_mode = if !attributes.alpha {
            crate::CanvasAlphaMode::Opaque
        } else if attributes.premultiplied_alpha {
            crate::CanvasAlphaMode::Premultiplied
        } else {
            crate::CanvasAlphaMode::Straight
        };
        let descriptor = WebGlCanvasDescriptor::new(width, height)
            .with_depth(attributes.depth)
            .with_alpha_mode(alpha_mode);
        let canvas =
            WebGlCanvas::with_depth_stencil(device, queue, descriptor, attributes.stencil)?;
        let mut context = Self::from_canvas(canvas);
        context.profile = request.profile;
        context.context_options = ContextAttributes {
            antialias: false,
            desynchronized: false,
            ..attributes
        };
        context.initialize_drawing_buffer();
        Ok(context)
    }

    pub fn dispatch(&mut self, command: Command) -> Reply {
        if matches!(command, Command::GetError) {
            return Reply::Int(self.get_error() as u32 as i64);
        }
        if matches!(command, Command::IsContextLost) {
            return Reply::Bool(self.lost);
        }
        if matches!(command, Command::LoseContext) {
            if self.lost {
                self.record_error(WebGlError::InvalidOperation);
            } else {
                self.lose_context();
            }
            return Reply::None;
        }
        let client_wait = matches!(command, Command::ClientWaitSync { .. });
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
                Command::CheckFramebufferStatus(_) => Reply::Int(0x8cdd),
                Command::IsEnabled(_) | Command::IsObject { .. } => Reply::Bool(false),
                Command::ClientWaitSync { .. } => Reply::Int(i64::from(sync::WAIT_FAILED)),
                _ => Reply::Null,
            };
        }
        let releases_bindings = matches!(
            command,
            Command::Delete { .. }
                | Command::BindBuffer { .. }
                | Command::BindTexture { .. }
                | Command::UseProgram(_)
                | Command::DetachShader { .. }
                | Command::VertexAttribPointer { .. }
                | Command::VertexAttribInteger(webgl_api::VertexAttribIntegerCommand::Pointer { .. })
                | Command::TransformFeedback(_)
        );
        self.note_submission(&command);
        let default_draw = !self.feedback.discard && self.bound_framebuffer.is_none()
            && matches!(
                command,
                Command::Clear(_)
                    | Command::DrawArrays { .. }
                    | Command::DrawArraysInstanced { .. }
                    | Command::DrawElements { .. }
                    | Command::DrawElementsInstanced { .. }
            );
        // Also cover transient driver allocations during encoding and submission.
        let device = self.canvas.device.clone();
        let result = allocation::checked(&device, || self.execute(command)).and_then(|r| r);
        if default_draw && result.is_ok() {
            self.note_canvas_damage();
        }
        if releases_bindings && !self.retired_objects.is_empty() {
            self.collect_retired_objects();
        }
        match result {
            Ok(reply) => reply,
            Err(error) => {
                self.record_error(error);
                if client_wait {
                    Reply::Int(i64::from(sync::WAIT_FAILED))
                } else {
                    Reply::Null
                }
            },
        }
    }

    fn execute(&mut self, command: Command) -> Result<Reply, WebGlError> {
        use Command::*;
        match &command {
            CreateVertexArray | BindVertexArray(_)
            | Delete { kind: ObjectKind::VertexArray, .. }
            | IsObject { kind: ObjectKind::VertexArray, .. } if !self.has_vertex_arrays() => {
                return Err(WebGlError::InvalidOperation);
            },
            DrawArraysInstanced { .. } | DrawElementsInstanced { .. } | VertexAttribDivisor { .. }
                if !self.has_instancing() => return Err(WebGlError::InvalidOperation),
            _ => {},
        }
        if self.profile != Profile::WebGl2
            && matches!(
                command,
                TransformFeedback(_)
                    | GetBufferSubData { .. }
                    | CopyBufferSubData { .. }
                    | FenceSync { .. }
                    | ClientWaitSync { .. }
                    | WaitSync { .. }
                    | GetSyncParameter { .. }
                    | Query(_)
                    | Sampler(_)
                    | Delete {
                        kind: ObjectKind::Sync
                            | ObjectKind::Sampler
                            | ObjectKind::TransformFeedback
                            | ObjectKind::Query,
                        ..
                    }
                    | IsObject {
                        kind: ObjectKind::Sync
                            | ObjectKind::Sampler
                            | ObjectKind::TransformFeedback
                            | ObjectKind::Query,
                        ..
                    }
            )
        {
            return Err(WebGlError::InvalidOperation);
        }
        let result = match command {
            DrawingBufferInfo => self.drawing_buffer_info(),
            SnapshotCanvas => self.snapshot_canvas(),
            PresentCanvas => self.present_canvas_pixels(),
            Resize { width, height } => {
                let (width, height) = fit_drawing_buffer(&self.canvas.device, width, height);
                if let Err(error) = self.resize(width, height) {
                    if error == WebGlCanvasError::OutOfMemory {
                        return Err(WebGlError::OutOfMemory);
                    }
                    self.lose_context();
                    return Ok(Reply::Null);
                }
                self.drawing_buffer_info()
            },
            GetContextAttributes => Reply::Attributes(self.context_options),
            GetParameter(name) => self.parameter(name)?,
            Hint([target, mode]) => self.set_hint(target, mode)?,
            GetSupportedExtensions => self.supported_extensions(),
            GetExtension(name) => self.enable_extension(&name),
            CompressedTexture(command) => {
                self.pending_uploads = true;
                self.compressed_texture_command(command)?
            },
            GenerateMipmap(target) => self.generate_mipmap(target)?,
            BufferSubData {
                target,
                offset,
                source,
            } => self.buffer_sub_data(target, offset, &source)?,
            GetError | IsContextLost | LoseContext => unreachable!("handled before execution"),
            Flush => {
                self.flush_commands();
                Reply::None
            },
            Finish => {
                self.finish_commands()?;
                Reply::None
            },
            FenceSync { condition, flags } => Reply::Object(self.fence_sync(condition, flags)?),
            ClientWaitSync {
                sync,
                flags,
                timeout,
            } => Reply::Int(i64::from(self.client_wait_sync(sync, flags, timeout)?)),
            WaitSync {
                sync,
                flags,
                timeout,
            } => {
                self.wait_sync(sync, flags, timeout)?;
                Reply::None
            },
            GetSyncParameter { sync, pname } => {
                Reply::Int(i64::from(self.sync_parameter(sync, pname)?))
            },
            TransformFeedback(command) => self.execute_feedback(command)?,
            PublishCompletions => {
                let syncs = self.publish_syncs();
                let queries = self.queries.publish(&self.canvas.device);
                Reply::Bool(syncs || queries)
            },
            Query(command) => self.query_command(command)?,
            Sampler(command) => self.sampler_command(command)?,
            UniformBlock(command) => self.uniform_block_command(command)?,
            ClearColor(value) => {
                // Conversion belongs to the attachment, not the state setter:
                // one clear may target both floating-point and normalized stores.
                self.clear_color = value;
                Reply::None
            },
            command @ (ClearDepth(_) | DepthFunc(_) | DepthMask(_) | DepthRange(_)
            | PolygonOffset(_) | PolygonOffsetClamp(_) | PolygonMode(_)) => self.depth_command(command)?,
            ColorBuffers(command) => self.color_buffer_command(command)?,
            Clear(mask) => {
                self.clear_buffers(mask)?;
                Reply::None
            },
            command @ (ClearStencil(_)
            | StencilMask(_)
            | StencilMaskSeparate { .. }
            | StencilFunc { .. }
            | StencilFuncSeparate { .. }
            | StencilOp { .. }
            | StencilOpSeparate { .. }) => self.stencil.set(command)?,
            Enable(cap) | Disable(cap) => {
                *self.capability(cap)? = matches!(command, Enable(_));
                Reply::None
            },
            IsEnabled(cap) => Reply::Bool(*self.capability(cap)?),
            SampleCoverage { value, invert } => {
                self.sample_coverage.set(value, invert);
                Reply::None
            },
            BlendFunc { src, dst } => {
                self.blend.set_factors([src, dst], [src, dst], self.profile)?;
                Reply::None
            },
            Blend(command) => {
                self.blend_command(command)?;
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
            LineWidth(width) => {
                if width.is_nan() || width <= 0.0 {
                    return Err(WebGlError::InvalidValue);
                }
                self.line_width = width;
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
                self.delete_object(kind, object)?;
                Reply::None
            },
            IsObject { kind, object } => Reply::Bool(self.is_object(kind, object)),
            CreateVertexArray => Reply::Object(self.create_vertex_array()),
            BindVertexArray(id) => {
                self.bind_vertex_array(id)?;
                Reply::None
            },
            CreateBuffer => Reply::Object(ObjectId(self.create_buffer().0)),
            BindBuffer { target, buffer } => {
                let target = buffer_target(self.profile, target)?;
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
                self.buffer_data_raw(target, data, usage)?;
                Reply::None
            },
            GetBufferParameter { target, pname } => self.buffer_parameter(target, pname)?,
            GetBufferSubData {
                target,
                offset,
                size,
            } => {
                let target = buffer_target(self.profile, target)?;
                Reply::Bytes(self.get_buffer_sub_data(target, offset, size)?)
            },
            CopyBufferSubData { read_target, write_target, read_offset, write_offset, size } => {
                self.copy_buffer_sub_data(read_target, write_target, read_offset, write_offset, size)?;
                Reply::None
            },
            command @ (CreateShader(_)
            | ShaderSource { .. }
            | CompileShader(_)
            | GetShaderParameter { .. }
            | GetShaderInfoLog(_)
            | GetShaderSource(_)
            | GetTranslatedShaderSource(_)
            | GetShaderPrecisionFormat(_)
            | CreateProgram
            | AttachShader { .. }
            | DetachShader { .. }
            | GetAttachedShaders(_)
            | LinkProgram(_)
            | ValidateProgram(_)
            | GetProgramParameter { .. }
            | GetProgramInfoLog(_)) => self.shader_program_command(command)?,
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
                if self.feedback.capturing().is_some() {
                    return Err(WebGlError::InvalidOperation);
                }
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
                Reply::Object(self.uniform_handle(location))
            },
            GetUniform { program, location } => {
                let id = WebGlProgramId(self.require_object(program, ObjectKind::Program)?);
                Reply::Uniform(self.get_uniform(id, location)?)
            },
            command @ (EnableVertexAttribArray(_)
            | DisableVertexAttribArray(_)
            | VertexAttrib { .. }
            | VertexAttribList { .. }
            | VertexAttribInteger(_)
            | GetVertexAttrib { .. }
            | GetVertexAttribOffset { .. }
            | VertexAttribDivisor { .. }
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
            command @ (CreateFramebuffer
            | BindFramebuffer { .. }
            | CheckFramebufferStatus(_)
            | FramebufferTexture2D { .. }
            | FramebufferTextureLayer { .. }) => self.framebuffer_command(command)?,
            Renderbuffer(command) => self.renderbuffer_command(command)?,
            CreateTexture => Reply::Object(ObjectId(self.create_texture().0)),
            BindTexture { target, texture } => {
                let id = self
                    .optional_object(texture, ObjectKind::Texture)?
                    .map(WebGlTextureId);
                self.set_texture_binding(self.texture_binding_kind(target)?, id)?;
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
                    0x0cf2 | 0x0cf3 | 0x0cf4 if self.profile == Profile::WebGl2 => {
                        let value = u32::try_from(value).map_err(|_| WebGlError::InvalidValue)?;
                        match pname {
                            0x0cf2 => self.unpack_row_length = value,
                            0x0cf3 => self.unpack_skip_rows = value,
                            _ => self.unpack_skip_pixels = value,
                        }
                    },
                    0x0d02..=0x0d04 if self.profile == Profile::WebGl2 => {
                        self.pack_layout.set(pname, value)?;
                    },
                    0x806d | 0x806e if self.profile == Profile::WebGl2 => {
                        let value = u32::try_from(value).map_err(|_| WebGlError::InvalidValue)?;
                        if pname == 0x806d {
                            self.unpack_skip_images = value;
                        } else {
                            self.unpack_image_height = value;
                        }
                    },
                    0x9240 => self.unpack_flip_y = value != 0,
                    0x9241 => self.unpack_premultiply_alpha = value != 0,
                    0x9243 if matches!(value, 0 | 0x9244) => self.unpack_color_conversion = value,
                    _ => return Err(WebGlError::InvalidEnum),
                }
                Reply::None
            },
            command @ (GetTexParameter { .. }
            | SetTexParameter { .. }
            | TexImage2D { .. }
            | TexSubImage2D { .. }
            | TexStorage2D { .. }
            | CopyTexImage2D { .. }
            | CopyTexSubImage2D { .. }) => {
                self.pending_uploads |= !matches!(command, GetTexParameter { .. });
                self.texture_image_command(command)?
            },
            command @ (TexImage3D { .. }
            | TexSubImage3D { .. }
            | TexStorage3D { .. }
            | CopyTexSubImage3D { .. }) => {
                self.pending_uploads = true;
                self.volume_texture_command(command)?
            },
            command @ (DrawArrays { .. } | DrawArraysInstanced { .. } | DrawElements { .. }
                | DrawElementsInstanced { .. }) => {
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
            } => self.read_pixels_command([x, y], [width, height], format, ty, destination)?,
        };
        Ok(result)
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
            DEPTH_TEST => Ok(&mut self.depth.enabled),
            0x864f if self.extensions.has(extensions::DEPTH_CLAMP) => Ok(&mut self.depth.clamp),
            0x2a02 if self.extensions.has(extensions::POLYGON_MODE) => Ok(&mut self.depth.polygon_offset_line),
            depth::POLYGON_OFFSET_FILL => Ok(&mut self.depth.polygon_offset_fill),
            DITHER => Ok(&mut self.dither_enabled),
            SCISSOR_TEST => Ok(&mut self.scissor_test_enabled),
            CULL_FACE => Ok(&mut self.cull_enabled),
            BLEND => Ok(&mut self.blend.enabled),
            multisample::SAMPLE_COVERAGE => Ok(&mut self.sample_coverage.enabled),
            multisample::SAMPLE_ALPHA_TO_COVERAGE => Ok(&mut self.sample_coverage.alpha_to_coverage),
            stencil::STENCIL_TEST => Ok(&mut self.stencil.enabled),
            feedback::RASTERIZER_DISCARD if self.profile == Profile::WebGl2 => {
                Ok(&mut self.feedback.discard)
            },
            _ => Err(WebGlError::InvalidEnum),
        }
    }
}

fn fit_drawing_buffer(device: &wgpu::Device, width: u32, height: u32) -> (u32, u32) {
    let max = device.limits().max_texture_dimension_2d;
    (width.clamp(1, max), height.clamp(1, max))
}
