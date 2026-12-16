// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::{Reply, UniformValue};

impl WebGlContext {
    pub(super) fn fragment_data_location(
        &self,
        id: WebGlProgramId,
        name: &str,
    ) -> Result<Reply, WebGlError> {
        let reflection = self
            .programs
            .get(&id)
            .and_then(|p| p.reflection.as_ref())
            .ok_or(WebGlError::InvalidOperation)?;
        let indexed = name
            .strip_suffix(']')
            .and_then(|name| name.rsplit_once('['))
            .and_then(|(name, index)| Some((name, index.parse::<u32>().ok()?)));
        let location = reflection
            .fragment_outputs
            .iter()
            .find_map(|output| {
                if output.name == name {
                    return Some(output.location);
                }
                let (base, index) = indexed?;
                (output.name == base && index < output.array_length?)
                    .then_some(output.location + index)
            })
            .map_or(-1, i64::from);
        Ok(Reply::Int(location))
    }

    pub(super) fn program_parameter(
        &self,
        id: WebGlProgramId,
        name: u32,
    ) -> Result<Reply, WebGlError> {
        let program = self.programs.get(&id).ok_or(WebGlError::InvalidOperation)?;
        let result = match name {
            0x8b82 => Reply::Bool(program.link_status),
            0x8b83 => Reply::Bool(program.validate_status),
            0x8b80 => Reply::Bool(!self.objects.contains_key(&ObjectId(id.0))),
            feedback::VARYINGS if self.profile == Profile::WebGl2 => Reply::Int(
                program
                    .feedback
                    .shader
                    .as_ref()
                    .map_or(0, |shader| shader.varyings.len() as i64),
            ),
            feedback::BUFFER_MODE if self.profile == Profile::WebGl2 => {
                Reply::Int(i64::from(program.feedback.linked_mode))
            },
            0x8b85 => Reply::Int(
                i64::from(program.attached_vertex_shader.is_some())
                    + i64::from(program.attached_fragment_shader.is_some()),
            ),
            0x8b86 => Reply::Int(program.reflection.as_ref().map_or(0, |r| {
                (r.active_uniforms.len() + r.block_uniforms.len()) as i64
            })),
            uniform_buffers::ACTIVE_BLOCKS if self.profile == Profile::WebGl2 => Reply::Int(
                program
                    .reflection
                    .as_ref()
                    .map_or(0, |r| r.uniform_blocks.len() as i64),
            ),
            0x8b89 => Reply::Int(
                program
                    .reflection
                    .as_ref()
                    .map_or(0, |r| r.active_attributes.len() as i64),
            ),
            _ => return Err(WebGlError::InvalidEnum),
        };
        Ok(result)
    }

    pub(super) fn active_info(
        &self,
        id: WebGlProgramId,
        index: u32,
        uniform: bool,
    ) -> Result<Reply, WebGlError> {
        let reflection = self
            .programs
            .get(&id)
            .and_then(|p| p.reflection.as_ref())
            .ok_or(WebGlError::InvalidOperation)?;
        let (name, size, kind) = if uniform {
            let index = index as usize;
            if let Some(item) = reflection.active_uniforms.get(index) {
                (&item.name, item.size, item.kind)
            } else {
                let item = reflection
                    .block_uniforms
                    .get(index - reflection.active_uniforms.len())
                    .ok_or(WebGlError::InvalidValue)?;
                (&item.name, item.size, item.kind)
            }
        } else {
            let item = reflection
                .active_attributes
                .get(index as usize)
                .ok_or(WebGlError::InvalidValue)?;
            (&item.name, item.size, item.kind)
        };
        Ok(Reply::ActiveInfo {
            name: name.clone(),
            size,
            ty: variable_type(kind)?,
        })
    }

    pub(super) fn parameter(&mut self, name: u32) -> Result<Reply, WebGlError> {
        if let Some(parameter) = self.blend.parameter(name) {
            return Ok(parameter);
        }
        if let Some(parameter) = self.color_buffer_parameter(name) {
            return Ok(parameter);
        }
        if self.profile == Profile::WebGl2
            && let Some(parameter) = self.uniform_buffer_parameter(name)
        {
            return Ok(parameter);
        }
        if let Some(mode) = self.hint_parameter(name) {
            return Ok(Reply::Int(i64::from(mode)));
        }
        let result = match name {
            name if self.profile == Profile::WebGl2 && feedback::is_parameter(name) => {
                self.feedback.parameter(name)?
            },
            sync::MAX_CLIENT_WAIT_TIMEOUT_WEBGL if self.profile == Profile::WebGl2 => {
                Reply::Int(sync::MAX_CLIENT_WAIT_TIMEOUT as i64)
            },
            sync::MAX_SERVER_WAIT_TIMEOUT if self.profile == Profile::WebGl2 => Reply::Int(0),
            0x1f00 => Reply::Text("Genet".into()),
            0x1f01 => Reply::Text("WebGL over wgpu".into()),
            0x1f02 => Reply::Text(
                match self.profile {
                    Profile::WebGl1 => "WebGL 1.0",
                    Profile::WebGl2 => "WebGL 2.0",
                }
                .into(),
            ),
            0x8b8c => Reply::Text(
                match self.profile {
                    Profile::WebGl1 => "WebGL GLSL ES 1.0",
                    Profile::WebGl2 => "WebGL GLSL ES 3.00",
                }
                .into(),
            ),
            0x0d05 => Reply::Int(i64::from(self.pack_alignment)),
            0x0d02..=0x0d04 if self.profile == Profile::WebGl2 => self.pack_layout.parameter(name),
            0x0cf5 => Reply::Int(i64::from(self.unpack_alignment)),
            0x0cf2 if self.profile == Profile::WebGl2 => {
                Reply::Int(i64::from(self.unpack_row_length))
            },
            0x0cf3 if self.profile == Profile::WebGl2 => {
                Reply::Int(i64::from(self.unpack_skip_rows))
            },
            0x0cf4 if self.profile == Profile::WebGl2 => {
                Reply::Int(i64::from(self.unpack_skip_pixels))
            },
            0x806d if self.profile == Profile::WebGl2 => {
                Reply::Int(i64::from(self.unpack_skip_images))
            },
            0x806e if self.profile == Profile::WebGl2 => {
                Reply::Int(i64::from(self.unpack_image_height))
            },
            0x8073 if self.profile == Profile::WebGl2 => Reply::Int(i64::from(
                self.canvas.device.limits().max_texture_dimension_3d,
            )),
            0x88ff if self.profile == Profile::WebGl2 => Reply::Int(i64::from(
                self.canvas.device.limits().max_texture_array_layers,
            )),
            0x84e0 => Reply::Int(0x84c0 + i64::from(self.active_texture_unit)),
            0x8919 if self.profile == Profile::WebGl2 => {
                self.bound_samplers[self.active_texture_unit as usize]
                    .map_or(Reply::Null, Reply::Object)
            },
            0x8069 | 0x8514 | 0x806a | 0x8c1d => {
                let kind = match name {
                    0x8069 => TextureKind::Texture2D,
                    0x8514 => TextureKind::TextureCube,
                    0x806a if self.profile == Profile::WebGl2 => TextureKind::Texture3D,
                    0x8c1d if self.profile == Profile::WebGl2 => TextureKind::Texture2DArray,
                    _ => return Err(WebGlError::InvalidEnum),
                };
                self.texture_units(kind)[self.active_texture_unit as usize]
                    .map_or(Reply::Null, |id| Reply::Object(ObjectId(id.0)))
            },
            0x9240 => Reply::Bool(self.unpack_flip_y),
            0x9241 => Reply::Bool(self.unpack_premultiply_alpha),
            0x9243 => Reply::Int(i64::from(self.unpack_color_conversion)),
            0x86a3 => self.extensions.compressed_formats(),
            0x9245 | 0x9246 => return self.extensions.unmasked_parameter(name),
            0x0d33 | 0x84e8 | 0x851c => Reply::Int(i64::from(
                self.canvas.device.limits().max_texture_dimension_2d,
            )),
            0x8869 => Reply::Int(i64::from(self.max_vertex_attribs())),
            0x8dfc => Reply::Int(i64::from(self.shader_limits().varying_vectors)),
            0x8dfb | 0x8dfd => {
                let limits = uniform_buffers::default_uniform_limits(&self.canvas.device.limits());
                Reply::Int(i64::from(if name == 0x8dfb {
                    limits.vertex
                } else {
                    limits.fragment
                }))
            },
            0x8b49 | 0x8b4a if self.profile == Profile::WebGl2 => {
                let limits = uniform_buffers::default_uniform_limits(&self.canvas.device.limits());
                Reply::Int(
                    4 * i64::from(if name == 0x8b4a {
                        limits.vertex
                    } else {
                        limits.fragment
                    }),
                )
            },
            0x0b21 => Reply::Float(self.line_width),
            // Native line primitives rasterize at one pixel, independently of the saved request.
            0x846e => Reply::Float2([1.0, 1.0]),
            0x846d => Reply::Float2([1.0, self.canvas.device.limits().max_texture_dimension_2d as f32]),
            0x0b70 => Reply::Float2(self.depth.range),
            0x0b72 => Reply::Bool(self.depth.write),
            0x0b73 => Reply::Float(self.depth.clear),
            0x0b74 => Reply::Int(self.depth.compare as i64),
            0x864f | 0x2a02 => Reply::Bool(*self.capability(name)?),
            0x0b40 if self.extensions.has(extensions::POLYGON_MODE) => {
                Reply::Int(if self.depth.line { 0x1b01 } else { 0x1b02 })
            },
            0x8e1b if self.extensions.has(extensions::OFFSET_CLAMP) => {
                Reply::Float(self.depth.offset_clamp)
            },
            0x84ff if self.extensions.has(extensions::ANISOTROPIC) => Reply::Float(16.0),
            0x8038 => Reply::Float(self.depth.polygon_offset[0]),
            0x2a00 => Reply::Float(self.depth.polygon_offset[1]),
            0x0ba2 => Reply::Uniform(UniformValue::Int(self.viewport.to_vec())),
            0x0c22 => Reply::Float4(self.clear_color),
            0x0d52..=0x0d55 => {
                Reply::Int(i64::from(self.current_color_bits((name - 0x0d52) as usize)))
            },
            0x0d56 => Reply::Int(i64::from(self.depth_stencil_bits(true))),
            0x0d57 => Reply::Int(i64::from(self.depth_stencil_bits(false))),
            0x8ca7 => self
                .bound_renderbuffer
                .map_or(Reply::Null, |id| Reply::Object(ObjectId(id.0))),
            0x8b8d => self
                .current_program
                .map_or(Reply::Null, |program| Reply::Object(ObjectId(program.0))),
            0x8894 => vertex_arrays::buffer_binding(self.bound_array_buffer),
            0x8895 => vertex_arrays::buffer_binding(self.vertex_array().element_buffer),
            0x88ef if self.profile == Profile::WebGl2 => {
                vertex_arrays::buffer_binding(self.bound_pixel_unpack_buffer)
            },
            0x88ed if self.profile == Profile::WebGl2 => {
                vertex_arrays::buffer_binding(self.bound_pixel_pack_buffer)
            },
            0x8ca6 => self
                .bound_framebuffer
                .map_or(Reply::Null, |id| Reply::Object(ObjectId(id.0))),
            0x8caa if self.profile == Profile::WebGl2 => self
                .read_framebuffer
                .map_or(Reply::Null, |id| Reply::Object(ObjectId(id.0))),
            0x85b5 if self.has_vertex_arrays() => {
                self.bound_vertex_array.map_or(Reply::Null, Reply::Object)
            },
            0x8872 | 0x8b4c | 0x8b4d => {
                let limits = self.shader_limits().textures;
                Reply::Int(i64::from(match name {
                    0x8872 => limits.fragment,
                    0x8b4c => limits.vertex,
                    _ => limits.combined,
                }))
            },
            0x8b9a | 0x8b9b => {
                if self.read_framebuffer_status() != WebGlFramebufferStatus::Complete {
                    return Err(WebGlError::InvalidOperation);
                }
                let image = self
                    .read_color_attachment()
                    .ok_or(WebGlError::InvalidOperation)?;
                use wgpu::TextureSampleType as S;
                let storage = image.texture.format();
                let (format, ty) = match storage.sample_type(None, None) {
                    Some(S::Sint) => (0x8d99, 0x1404),
                    Some(S::Uint) => (0x8d99, 0x1405),
                    _ if readback::is_float_color(storage) => (0x1908, 0x1406),
                    _ => (0x1908, 0x1401),
                };
                Reply::Int(if name == 0x8b9a { ty } else { format })
            },
            0x0b44
            | 0x0b71
            | 0x0bd0
            | 0x0be2
            | 0x0c11
            | stencil::STENCIL_TEST
            | depth::POLYGON_OFFSET_FILL
            | multisample::SAMPLE_COVERAGE
            | multisample::SAMPLE_ALPHA_TO_COVERAGE => Reply::Bool(*self.capability(name)?),
            0x80aa => Reply::Float(self.sample_coverage.value),
            0x80ab => Reply::Bool(self.sample_coverage.invert),
            0x80a8 => Reply::Int(i64::from(self.framebuffer_sample_count(self.bound_framebuffer) > 1)),
            multisample::SAMPLES => {
                let count = self.framebuffer_sample_count(self.bound_framebuffer);
                Reply::Int(i64::from(if count > 1 { count } else { 0 }))
            },
            0x8d57 if self.profile == Profile::WebGl2 => Reply::Int(i64::from(
                multisample::supported_samples(wgpu::TextureFormat::Rgba8Unorm, self.canvas.device.features())
                    .first().copied().unwrap_or(0)
            )),
            _ => {
                return self
                    .stencil
                    .parameter(
                        name,
                        self.bound_framebuffer.is_none() && self.canvas.has_stencil(),
                    )
                    .ok_or(WebGlError::InvalidEnum);
            },
        };
        Ok(result)
    }
}

pub(super) fn variable_type(kind: webgl_essl::ast::TypeKind) -> Result<u32, WebGlError> {
    use webgl_essl::ast::TypeKind::*;
    Ok(match kind {
        Float => 0x1406,
        Int => 0x1404,
        Uint => 0x1405,
        Vec2 => 0x8b50,
        Vec3 => 0x8b51,
        Vec4 => 0x8b52,
        Ivec2 => 0x8b53,
        Ivec3 => 0x8b54,
        Ivec4 => 0x8b55,
        Uvec2 => 0x8dc6,
        Uvec3 => 0x8dc7,
        Uvec4 => 0x8dc8,
        Bool => 0x8b56,
        Bvec2 => 0x8b57,
        Bvec3 => 0x8b58,
        Bvec4 => 0x8b59,
        Mat2 => 0x8b5a,
        Mat3 => 0x8b5b,
        Mat4 => 0x8b5c,
        Mat2x3 => 0x8b65,
        Mat2x4 => 0x8b66,
        Mat3x2 => 0x8b67,
        Mat3x4 => 0x8b68,
        Mat4x2 => 0x8b69,
        Mat4x3 => 0x8b6a,
        Sampler2D => 0x8b5e,
        Sampler3D => 0x8b5f,
        SamplerCube => 0x8b60,
        Sampler2DShadow => 0x8b62,
        Sampler2DArray => 0x8dc1,
        Sampler2DArrayShadow => 0x8dc4,
        SamplerCubeShadow => 0x8dc5,
        ISampler2D => 0x8dca,
        ISampler3D => 0x8dcb,
        ISamplerCube => 0x8dcc,
        ISampler2DArray => 0x8dcf,
        USampler2D => 0x8dd2,
        USampler3D => 0x8dd3,
        USamplerCube => 0x8dd4,
        USampler2DArray => 0x8dd7,
        Void | Struct(_) | UniformBlock(_) => return Err(WebGlError::InvalidOperation),
    })
}
