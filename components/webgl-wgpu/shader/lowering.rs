/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! ESSL → WGSL via the standalone `webgl-essl` frontend.
//!
//! The pair-interface check uses `webgl-essl::reflect` so a
//! vertex-output / fragment-input mismatch surfaces as
//! `UnsupportedCanonicalPair`. Program reflection carries all
//! attributes, uniforms, and samplers with their WGSL bindings.

use super::*;
use webgl_essl::CompileError;
use webgl_essl::ast::{PrecisionQualifier, TypeKind as EsslTypeKind};
use webgl_essl::validate::ShaderStage as EsslStage;

pub(crate) fn translate_canonical_essl_pair(
    vertex_source: &str,
    fragment_source: &str,
) -> Result<TranslatedProgram, ShaderTranslationError> {
    let linked = webgl_essl::compile_linked(vertex_source, fragment_source)
        .map_err(map_linked_compile_error)?;
    let reflection = build_program_reflection(&linked.reflection)?;
    Ok(TranslatedProgram {
        point_raster: linked.point_raster,
        vertex_wgsl: linked.vertex_wgsl,
        image_vertex_wgsl: linked.image_vertex_wgsl,
        fragment_wgsl: linked.fragment_wgsl,
        fragment_without_depth_wgsl: linked.fragment_without_depth_wgsl,
        fragment_window: linked.fragment_window,
        depth_range: linked.depth_range,
        reflection,
    })
}

pub(crate) fn translate_compiled_essl_pair(
    vertex: &webgl_essl::CompiledShader,
    fragment: &webgl_essl::CompiledShader,
) -> Result<TranslatedProgram, ShaderTranslationError> {
    let linked = webgl_essl::link_compiled(vertex, fragment).map_err(map_linked_compile_error)?;
    let reflection = build_program_reflection(&linked.reflection)?;
    Ok(TranslatedProgram {
        point_raster: linked.point_raster,
        vertex_wgsl: linked.vertex_wgsl,
        image_vertex_wgsl: linked.image_vertex_wgsl,
        fragment_wgsl: linked.fragment_wgsl,
        fragment_without_depth_wgsl: linked.fragment_without_depth_wgsl,
        fragment_window: linked.fragment_window,
        depth_range: linked.depth_range,
        reflection,
    })
}

pub(crate) fn compile_canonical_source(
    source: &str,
    stage: EsslStage,
    limits: webgl_essl::ContextShaderLimits,
    extensions: webgl_essl::ShaderExtensions,
) -> Result<webgl_essl::CompiledShader, ShaderTranslationError> {
    webgl_essl::compile_artifact_for_context(source, stage, limits, extensions).map_err(Into::into)
}

pub(crate) fn validate_canonical_vertex_source(
    vertex_source: &str,
) -> Result<(), ShaderTranslationError> {
    webgl_essl::compile(vertex_source, EsslStage::Vertex)
        .map(|_| ())
        .map_err(Into::into)
}

pub(crate) fn validate_canonical_fragment_source(
    fragment_source: &str,
) -> Result<(), ShaderTranslationError> {
    webgl_essl::compile(fragment_source, EsslStage::Fragment)
        .map(|_| ())
        .map_err(Into::into)
}

pub(crate) fn canonical_essl_cache_key(
    vertex_source: &str,
    fragment_source: &str,
    extensions: [webgl_essl::ShaderExtensions; 2],
) -> ProgramCacheKey {
    ProgramCacheKey {
        vertex: vertex_source.to_string(),
        fragment: fragment_source.to_string(),
        extensions,
    }
}

fn map_linked_compile_error(error: webgl_essl::LinkedCompileError) -> ShaderTranslationError {
    match error {
        webgl_essl::LinkedCompileError::Parse(error) => {
            ShaderTranslationError::Parse(format!("{error:?}"))
        },
        webgl_essl::LinkedCompileError::Check(diagnostics) => ShaderTranslationError::Validate(
            format!("{} typecheck diagnostic(s)", diagnostics.len()),
        ),
        webgl_essl::LinkedCompileError::Validate(message) => {
            ShaderTranslationError::Validate(message)
        },
        webgl_essl::LinkedCompileError::Lower(error) => {
            ShaderTranslationError::Emit(format!("{error}"))
        },
        webgl_essl::LinkedCompileError::Link(_) => ShaderTranslationError::UnsupportedCanonicalPair,
    }
}

/// Derive [`ProgramReflection`] from `webgl-essl`'s reflection,
/// including every vertex attribute, Block uniform, and sampler.
fn build_program_reflection(
    linked: &webgl_essl::reflect::LinkedProgramReflection,
) -> Result<ProgramReflection, ShaderTranslationError> {
    let mut attributes = Vec::with_capacity(linked.attributes.len());
    for input in &linked.attributes {
        // ESSL lowering emits one vector per matrix column. Keep these
        // shader locations distinct from the VAO indices assigned at link.
        let (columns, kind) = match input.kind.matrix_dimensions() {
            Some((columns, rows)) => {
                let vector = match rows {
                    2 => VertexAttributeKind::Float32x2,
                    3 => VertexAttributeKind::Float32x3,
                    4 => VertexAttributeKind::Float32x4,
                    _ => return Err(ShaderTranslationError::UnsupportedCanonicalPair),
                };
                (columns, vector)
            },
            None => (
                1,
                vertex_kind_from_essl(input.kind)
                    .ok_or(ShaderTranslationError::UnsupportedCanonicalPair)?,
            ),
        };
        for column in 0..columns {
            attributes.push(VertexAttributeReflection {
                name: input.name.clone(),
                location: input.location + column,
                kind,
            });
        }
    }
    let mut uniforms: Vec<UniformReflection> = Vec::new();
    for u in &linked.uniforms {
        if matches!(u.kind, EsslTypeKind::Struct(_)) {
            continue;
        }
        let kind = uniform_kind_from_essl(u.kind)
            .ok_or(ShaderTranslationError::UnsupportedCanonicalPair)?;
        uniforms.push(UniformReflection {
            name: u.name.clone(),
            binding: 0,
            kind,
            member_index: u.member_index,
            block_offset: u.byte_offset,
            block_size: u.byte_size,
            array_length: u.array_length,
            array_stride: u.array_stride,
            matrix_stride: u.matrix_stride,
        });
    }
    for active in &linked.active_uniforms {
        use webgl_essl::reflect::UniformStorage;
        let UniformStorage::Block {
            member_index,
            byte_offset,
            array_stride,
            matrix_stride,
        } = active.storage
        else {
            continue;
        };
        if !linked.uniforms.iter().any(|root| {
            root.member_index == member_index && matches!(root.kind, EsslTypeKind::Struct(_))
        }) {
            continue;
        }
        let kind = uniform_kind_from_essl(active.kind)
            .ok_or(ShaderTranslationError::UnsupportedCanonicalPair)?;
        let (rows, columns) = kind.block_shape();
        let row_stride = if columns == 1 {
            rows * std::mem::size_of::<i32>() as u32
        } else {
            matrix_stride.ok_or(ShaderTranslationError::UnsupportedCanonicalPair)?
        };
        let size = row_stride * columns;
        uniforms.push(UniformReflection {
            name: active.name.clone(),
            binding: 0,
            kind,
            member_index,
            block_offset: byte_offset,
            block_size: size,
            array_length: active.array_length,
            array_stride,
            matrix_stride,
        });
    }
    let uniform_block_size = linked.uniform_block_size;

    // Both stages use the same linked descriptor numbers.
    let mut samplers = Vec::with_capacity(linked.samplers.len());
    for (s, &stages) in linked.samplers.iter().zip(&linked.sampler_stages) {
        let kind = s
            .kind
            .sampler_type()
            .ok_or(ShaderTranslationError::UnsupportedCanonicalPair)?;
        samplers.push(SamplerReflection {
            stages,
            name: s.name.clone(),
            image_binding: s.image_binding,
            sampler_binding: s.sampler_binding,
            kind,
        });
    }

    let fragment_float_precision = match linked.fragment_float_precision {
        Some(PrecisionQualifier::Low) => WebGlPrecision::Low,
        Some(PrecisionQualifier::Medium) | None => WebGlPrecision::Medium,
        Some(PrecisionQualifier::High) => WebGlPrecision::High,
    };
    Ok(ProgramReflection {
        attributes,
        uniforms,
        samplers,
        mip_sizes: linked.mip_sizes.clone(),
        uniform_block_size,
        fragment_float_precision,
        active_attributes: linked.active_attributes.clone(),
        explicit_attribute_locations: linked
            .attributes
            .iter()
            .filter(|attribute| attribute.explicit_location)
            .map(|attribute| attribute.location)
            .collect(),
        active_uniforms: linked.active_uniforms.clone(),
        fragment_outputs: linked.fragment_outputs.clone(),
        legacy_color_output: linked.legacy_color_output,
        uniform_blocks: linked.uniform_blocks.clone(),
        block_uniforms: linked.block_uniforms.clone(),
    })
}

fn vertex_kind_from_essl(kind: EsslTypeKind) -> Option<VertexAttributeKind> {
    match kind {
        EsslTypeKind::Float => Some(VertexAttributeKind::Float32),
        EsslTypeKind::Vec2 => Some(VertexAttributeKind::Float32x2),
        EsslTypeKind::Vec3 => Some(VertexAttributeKind::Float32x3),
        EsslTypeKind::Vec4 => Some(VertexAttributeKind::Float32x4),
        EsslTypeKind::Int => Some(VertexAttributeKind::Sint32),
        EsslTypeKind::Ivec2 => Some(VertexAttributeKind::Sint32x2),
        EsslTypeKind::Ivec3 => Some(VertexAttributeKind::Sint32x3),
        EsslTypeKind::Ivec4 => Some(VertexAttributeKind::Sint32x4),
        EsslTypeKind::Uint => Some(VertexAttributeKind::Uint32),
        EsslTypeKind::Uvec2 => Some(VertexAttributeKind::Uint32x2),
        EsslTypeKind::Uvec3 => Some(VertexAttributeKind::Uint32x3),
        EsslTypeKind::Uvec4 => Some(VertexAttributeKind::Uint32x4),
        _ => None,
    }
}

fn uniform_kind_from_essl(kind: EsslTypeKind) -> Option<UniformKind> {
    match kind {
        EsslTypeKind::Float => Some(UniformKind::Float32),
        EsslTypeKind::Vec2 => Some(UniformKind::Float32x2),
        EsslTypeKind::Vec3 => Some(UniformKind::Float32x3),
        EsslTypeKind::Vec4 => Some(UniformKind::Float32x4),
        EsslTypeKind::Mat2 => Some(UniformKind::Matrix2),
        EsslTypeKind::Mat3 => Some(UniformKind::Matrix3),
        EsslTypeKind::Mat4 => Some(UniformKind::Matrix4),
        EsslTypeKind::Mat2x3 => Some(UniformKind::Matrix2x3),
        EsslTypeKind::Mat2x4 => Some(UniformKind::Matrix2x4),
        EsslTypeKind::Mat3x2 => Some(UniformKind::Matrix3x2),
        EsslTypeKind::Mat3x4 => Some(UniformKind::Matrix3x4),
        EsslTypeKind::Mat4x2 => Some(UniformKind::Matrix4x2),
        EsslTypeKind::Mat4x3 => Some(UniformKind::Matrix4x3),
        EsslTypeKind::Int => Some(UniformKind::Int),
        EsslTypeKind::Ivec2 => Some(UniformKind::Int2),
        EsslTypeKind::Ivec3 => Some(UniformKind::Int3),
        EsslTypeKind::Ivec4 => Some(UniformKind::Int4),
        EsslTypeKind::Uint => Some(UniformKind::Uint),
        EsslTypeKind::Uvec2 => Some(UniformKind::Uint2),
        EsslTypeKind::Uvec3 => Some(UniformKind::Uint3),
        EsslTypeKind::Uvec4 => Some(UniformKind::Uint4),
        EsslTypeKind::Bool => Some(UniformKind::Bool),
        EsslTypeKind::Bvec2 => Some(UniformKind::Bool2),
        EsslTypeKind::Bvec3 => Some(UniformKind::Bool3),
        EsslTypeKind::Bvec4 => Some(UniformKind::Bool4),
        _ => None,
    }
}

impl From<CompileError> for ShaderTranslationError {
    fn from(error: CompileError) -> Self {
        match error {
            CompileError::Parse(error) => Self::Parse(format!("{error:?}")),
            CompileError::Check(diagnostics) => {
                Self::Validate(format!("{} typecheck diagnostic(s)", diagnostics.len()))
            },
            CompileError::Validate(result) => Self::Validate(result.info_log),
            CompileError::Lower(error) => Self::Emit(format!("{error}")),
        }
    }
}
