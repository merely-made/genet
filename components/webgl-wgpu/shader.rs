/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::fmt;

/// Canonical ESSL 1.00 vertex shader used by the W3 smoke. The
/// switch-over to `webgl-essl` lifted the per-character canonical
/// restriction the old narrow parser enforced, but the smoke
/// surface keeps these two shaders as the documented starting
/// point.
pub const CANONICAL_TRIANGLE_VERTEX_SHADER: &str = r#"
attribute vec2 a_position;
void main() {
    gl_Position = vec4(a_position, 0.0, 1.0);
}
"#;

/// Canonical ESSL 1.00 fragment shader used by the W3 smoke.
pub const CANONICAL_TRIANGLE_FRAGMENT_SHADER: &str = r#"
precision mediump float;
void main() {
    gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0);
}
"#;

#[derive(Clone)]
pub(crate) struct TranslatedProgram {
    pub(crate) point_raster: bool,
    pub(crate) vertex_wgsl: String,
    pub(crate) image_vertex_wgsl: String,
    pub(crate) fragment_wgsl: String,
    pub(crate) fragment_without_depth_wgsl: Option<String>,
    pub(crate) fragment_window: webgl_essl::FragmentWindow,
    pub(crate) depth_range: webgl_essl::DepthRangeOverrides,
    pub(crate) reflection: ProgramReflection,
}

#[derive(Debug, Clone, Eq, PartialEq, Hash)]
pub(crate) struct ProgramCacheKey {
    vertex: String,
    fragment: String,
    extensions: [webgl_essl::ShaderExtensions; 2],
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ProgramReflection {
    /// Shader inputs in declaration order, one entry per location. Matrix
    /// columns share a name; active_attributes retains the original type.
    pub(crate) attributes: Vec<VertexAttributeReflection>,
    /// Every uniform that lives inside the per-shader `Block`
    /// struct (vec_n / float / int / mat_n), in source order.
    /// Each entry carries the byte offset and size inside the
    /// Block, so a setter can mutate one member without
    /// disturbing the others.
    pub(crate) uniforms: Vec<UniformReflection>,
    /// Every sampler uniform in source order. The image is at `@binding(N)`,
    /// and its sampler or integer sampling state is at `@binding(N+1)`.
    pub(crate) samplers: Vec<SamplerReflection>,
    pub(crate) mip_sizes: Option<webgl_essl::reflect::MipSizeTable>,
    /// Total byte size of the uniform `Block` buffer. `0` when
    /// the program has no non-sampler uniforms.
    pub(crate) uniform_block_size: u32,
    pub(crate) fragment_float_precision: WebGlPrecision,
    pub(crate) active_attributes: Vec<webgl_essl::reflect::ActiveAttribute>,
    /// Authored slots are also the WebGL fetch indices, ahead of API requests.
    pub(crate) explicit_attribute_locations: Vec<u32>,
    pub(crate) active_uniforms: Vec<webgl_essl::reflect::ActiveUniform>,
    pub(crate) uniform_blocks: Vec<webgl_essl::reflect::UniformBlockBinding>,
    pub(crate) block_uniforms: Vec<webgl_essl::reflect::ActiveBlockUniform>,
    pub(crate) fragment_outputs: Vec<webgl_essl::reflect::OutputBinding>,
    pub(crate) legacy_color_output: bool,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(crate) struct VertexAttributeReflection {
    pub(crate) name: String,
    pub(crate) location: u32,
    pub(crate) kind: VertexAttributeKind,
}

#[derive(Debug, Clone, Copy, Eq, Hash, PartialEq)]
pub(crate) enum VertexAttributeKind {
    Float32,
    Float32x2,
    Float32x3,
    Float32x4,
    Sint32,
    Sint32x2,
    Sint32x3,
    Sint32x4,
    Uint32,
    Uint32x2,
    Uint32x3,
    Uint32x4,
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub(crate) enum VertexScalar {
    #[default]
    Float,
    Sint,
    Uint,
}

impl VertexAttributeKind {
    pub(crate) fn scalar(self) -> VertexScalar {
        use VertexAttributeKind::*;
        match self {
            Float32 | Float32x2 | Float32x3 | Float32x4 => VertexScalar::Float,
            Sint32 | Sint32x2 | Sint32x3 | Sint32x4 => VertexScalar::Sint,
            Uint32 | Uint32x2 | Uint32x3 | Uint32x4 => VertexScalar::Uint,
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(crate) struct UniformReflection {
    pub(crate) name: String,
    /// `@binding(N)` on the descriptor: `0` for the uniform
    /// Block (every non-sampler uniform shares this binding),
    /// `image_binding` of the corresponding sampler otherwise.
    pub(crate) binding: u32,
    pub(crate) kind: UniformKind,
    /// Member index inside the Block (0 for the first non-
    /// sampler uniform, 1 for the second, ...). Samplers live
    /// outside the Block and carry index `0`.
    pub(crate) member_index: u32,
    /// Byte offset inside the emitted WGSL Block struct. Samplers carry `0`.
    pub(crate) block_offset: u32,
    /// Byte size of this member's contribution inside the
    /// Naga's emitted WGSL member type size. `0` for samplers.
    pub(crate) block_size: u32,
    pub(crate) array_length: Option<u32>,
    pub(crate) array_stride: Option<u32>,
    /// Matrix column stride in bytes as emitted by WGSL/Naga.
    pub(crate) matrix_stride: Option<u32>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(crate) struct SamplerReflection {
    pub(crate) stages: [bool; 2],
    pub(crate) name: String,
    pub(crate) image_binding: u32,
    pub(crate) sampler_binding: u32,
    pub(crate) kind: webgl_essl::ast::SamplerType,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum UniformKind {
    Float32,
    Float32x2,
    Float32x3,
    Float32x4,
    Matrix2,
    Matrix3,
    Matrix4,
    Matrix2x3,
    Matrix2x4,
    Matrix3x2,
    Matrix3x4,
    Matrix4x2,
    Matrix4x3,
    Int,
    Int2,
    Int3,
    Int4,
    Uint,
    Uint2,
    Uint3,
    Uint4,
    Bool,
    Bool2,
    Bool3,
    Bool4,
}

impl UniformKind {
    pub(crate) fn block_shape(self) -> (u32, u32) {
        use UniformKind::*;
        match self {
            Float32 | Int | Uint | Bool => (1, 1),
            Float32x2 | Int2 | Uint2 | Bool2 => (2, 1),
            Float32x3 | Int3 | Uint3 | Bool3 => (3, 1),
            Float32x4 | Int4 | Uint4 | Bool4 => (4, 1),
            Matrix2 => (2, 2),
            Matrix3 => (3, 3),
            Matrix4 => (4, 4),
            Matrix2x3 => (3, 2),
            Matrix2x4 => (4, 2),
            Matrix3x2 => (2, 3),
            Matrix3x4 => (4, 3),
            Matrix4x2 => (2, 4),
            Matrix4x3 => (3, 4),
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(crate) enum ShaderTranslationError {
    UnsupportedCanonicalPair,
    Parse(String),
    Validate(String),
    Emit(String),
}

impl fmt::Display for ShaderTranslationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedCanonicalPair => formatter.write_str("unsupported ESSL shader pair"),
            Self::Parse(message) => write!(formatter, "parse error: {message}"),
            Self::Validate(message) => write!(formatter, "validation failed: {message}"),
            Self::Emit(message) => write!(formatter, "WGSL emit failed: {message}"),
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum WebGlPrecision {
    Low,
    Medium,
    High,
}

mod lowering;

#[cfg(test)]
mod tests;

pub(crate) use lowering::{
    canonical_essl_cache_key, compile_canonical_source, translate_canonical_essl_pair,
    translate_compiled_essl_pair, validate_canonical_fragment_source,
    validate_canonical_vertex_source,
};
