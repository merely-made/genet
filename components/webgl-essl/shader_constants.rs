/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use crate::validate::{StageLocationLimits, UniformVectorLimits};
use crate::{
    PreparedShader,
    ast::{ExternalDecl, StorageQualifier},
};

const DRAW_BUFFERS: &str = "gl_MaxDrawBuffers";
const VERTEX_UNIFORMS: &str = "gl_MaxVertexUniformVectors";
const FRAGMENT_UNIFORMS: &str = "gl_MaxFragmentUniformVectors";
const ATTRIBUTES: &str = "gl_MaxVertexAttribs";
const VARYINGS: &str = "gl_MaxVaryingVectors";
const VERTEX_TEXTURES: &str = "gl_MaxVertexTextureImageUnits";
const FRAGMENT_TEXTURES: &str = "gl_MaxTextureImageUnits";
const COMBINED_TEXTURES: &str = "gl_MaxCombinedTextureImageUnits";

pub(crate) fn names(version: u32) -> impl Iterator<Item = &'static str> {
    [
        DRAW_BUFFERS,
        VERTEX_UNIFORMS,
        FRAGMENT_UNIFORMS,
        ATTRIBUTES,
        VERTEX_TEXTURES,
        FRAGMENT_TEXTURES,
        COMBINED_TEXTURES,
    ]
    .into_iter()
    .chain((version == 100).then_some(VARYINGS))
}

/// Texture image units available to each stage and to the linked pair.
#[derive(Debug, Clone, Copy)]
pub struct TextureUnitLimits {
    pub vertex: u32,
    pub fragment: u32,
    pub combined: u32,
}

/// Actual limits of the owning WebGL context, independent of its GLSL version.
#[derive(Debug, Clone, Copy)]
pub struct ContextShaderLimits {
    pub locations: StageLocationLimits,
    pub uniforms: UniformVectorLimits,
    pub varying_vectors: u32,
    pub textures: TextureUnitLimits,
    /// Maximum ASCII token length, including unexpanded macro definitions.
    pub max_token_bytes: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct ShaderConstants {
    version: u32,
    pub(crate) limits: ContextShaderLimits,
    pub(crate) enforce_texture_budget: bool,
    pub(crate) legacy_draw_buffers: bool,
}

impl ShaderConstants {
    pub(crate) fn portable_token_limit(version: u32) -> usize {
        if version == 100 { 256 } else { 1024 }
    }

    pub(crate) fn new(
        version: u32,
        mut locations: StageLocationLimits,
        uniforms: UniformVectorLimits,
    ) -> Self {
        // Device-free callers retain their existing validation policy. Use the
        // GLSL minima when evaluating constants without an owning context.
        let (vertex, fragment, combined) = if version == 100 {
            (0, 8, 8)
        } else {
            (16, 16, 32)
        };
        if version == 100 {
            locations.vertex_attributes = locations.vertex_attributes.min(8);
        }
        Self {
            version,
            limits: ContextShaderLimits {
                locations,
                uniforms,
                varying_vectors: 8,
                textures: TextureUnitLimits {
                    vertex,
                    fragment,
                    combined,
                },
                max_token_bytes: Self::portable_token_limit(version),
            },
            enforce_texture_budget: false,
            legacy_draw_buffers: false,
        }
    }

    pub(crate) fn for_context(version: u32, limits: ContextShaderLimits) -> Self {
        Self {
            version,
            limits,
            enforce_texture_budget: true,
            legacy_draw_buffers: false,
        }
    }

    pub(crate) fn get(self, name: &str) -> Option<i32> {
        let limit = match name {
            DRAW_BUFFERS if self.legacy_draw_buffers => self.limits.locations.fragment_outputs,
            DRAW_BUFFERS => return Some(self.limits.locations.max_draw_buffers(self.version)),
            VERTEX_UNIFORMS => self.limits.uniforms.vertex,
            FRAGMENT_UNIFORMS => self.limits.uniforms.fragment,
            ATTRIBUTES => self.limits.locations.vertex_attributes,
            VARYINGS if self.version == 100 => self.limits.varying_vectors,
            VERTEX_TEXTURES => self.limits.textures.vertex,
            FRAGMENT_TEXTURES => self.limits.textures.fragment,
            COMBINED_TEXTURES => self.limits.textures.combined,
            _ => return None,
        };
        Some(i32::try_from(limit).unwrap_or(i32::MAX))
    }
}

pub(crate) fn validate_texture_use(
    vertex: &PreparedShader,
    fragment: &PreparedShader,
) -> Result<(), String> {
    if !vertex.constants.enforce_texture_budget && !fragment.constants.enforce_texture_budget {
        return Ok(());
    }
    let count = |shader: &PreparedShader| {
        shader
            .tu
            .decls
            .iter()
            .filter(|declaration| {
                matches!(declaration, ExternalDecl::Global(global)
                if global.storage == StorageQualifier::Uniform
                    && global.ty.kind.sampler_type().is_some()
                    && shader.reachable_globals.contains(&global.name_span))
            })
            .count()
    };
    let vertex_used = count(vertex);
    let fragment_used = count(fragment);
    let combined_used = vertex_used + fragment_used;
    // A linked sampler read by both stages counts in each stage. Distinct
    // sampler declarations also count even if the application sets one unit.
    let checks = [
        (
            vertex,
            "vertex",
            vertex_used,
            vertex.constants.limits.textures.vertex,
        ),
        (
            fragment,
            "fragment",
            fragment_used,
            fragment.constants.limits.textures.fragment,
        ),
        (
            vertex,
            "combined",
            combined_used,
            vertex.constants.limits.textures.combined,
        ),
        (
            fragment,
            "combined",
            combined_used,
            fragment.constants.limits.textures.combined,
        ),
    ];
    for (shader, stage, used, limit) in checks {
        if shader.constants.enforce_texture_budget && used > limit as usize {
            return Err(format!(
                "{stage} active samplers use {used} image units, limit {limit}"
            ));
        }
    }
    Ok(())
}
