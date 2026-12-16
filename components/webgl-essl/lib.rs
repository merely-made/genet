/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Pure-Rust ESSL frontend.
//!
//! This crate ships the full ESSL → WGSL pipeline as separate modules
//! plus a production-shaped [`compile`] entry point that runs the
//! pipeline in order and stops at the first failure:
//!
//! 1. [`lex`] / [`parse`] — byte-level lexer and a recursive-descent +
//!    Pratt parser. ESSL 1.00 covered; the ESSL 3.00 delta is partial
//!    (shift / bitwise / `~`, `#version` directive, `in` / `out` /
//!    `centroid` / `flat` / `smooth`, `switch` / `case` / `default`).
//! 2. [`check`] — symbol resolution, literal types, identifier types,
//!    binary / unary / ternary / member / call / index types, ESSL
//!    constructor rules, swizzles, and the §8 built-in function
//!    registry.
//! 3. [`validate`] — ANGLE-inspired WebGL restrictions (R1 recursion,
//!    R2 stage-gated `discard`, R3 `main` signature, R4 Appendix A
//!    `for` loops, R5 reserved identifiers, R6 expression complexity,
//!    R7 call-stack depth, R8 fragment float-family precision)
//!    rendered as `getShaderInfoLog`-shaped lines.
//! 4. [`lower`] — ESSL → SPIR-V (rspirv) → naga `spv-in` → naga
//!    validation → WGSL (`wgsl-out`). Today's accepted shape covers
//!    vertex / fragment shaders with attribute / uniform globals,
//!    vec_n constructors, and Float/Vec_n binary arithmetic.
//!
//! Architecture note:
//! `genet/design_docs/archive_docs/2026-12-07/2026-05-28_webgl_essl_rust_frontend_spike.md`. Borrow
//! doctrine: read mature peers (chumsky / mozangle / naga / rspirv)
//! for technique, take what fits, attribute when copying expression.

#![deny(unsafe_code)]

pub mod ast;
pub mod check;
mod constructors;
pub mod error;
pub mod lex;
pub mod lower;
pub mod parse;
mod preprocess;
pub mod reflect;
mod shader_constants;
mod uniform_projection;
pub mod span;
pub mod token;
pub mod validate;
pub mod visit;

pub use ast::TranslationUnit;
pub use error::{Error, ErrorKind};
pub use shader_constants::{ContextShaderLimits, TextureUnitLimits};
pub use span::Span;

use std::collections::{HashMap, HashSet};

use ast::TypeKind;

use shader_constants::ShaderConstants;

/// GLSL extensions activated by the owning WebGL context at compile time.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ShaderExtensions {
    pub ext_frag_depth: bool,
    pub ext_draw_buffers: bool,
    pub ext_shader_texture_lod: bool,
    pub oes_standard_derivatives: bool,
}

/// One successful shader compilation, tied to its exact source and stage.
/// The parsed tree and resolved types are retained for pair-dependent linking.
pub struct CompiledShader {
    prepared: PreparedShader,
    wgsl: String,
    info_log: String,
}

struct PreparedShader {
    interfaces: uniform_projection::Interfaces,
    source: String,
    stage: validate::ShaderStage,
    tu: TranslationUnit,
    extensions: ShaderExtensions,
    constants: ShaderConstants,
    types: HashMap<Span, TypeKind>,
    reachable_globals: HashSet<Span>,
    call_outputs: HashSet<Span>,
    functions: check::FunctionFacts,
    reachable_array_sizes: HashMap<Span, u32>,
    reachable_struct_fields: HashMap<Span, HashSet<Vec<u32>>>,
}

impl CompiledShader {
    /// Stage translation prior to pair-dependent layout and linkage.
    pub fn wgsl(&self) -> &str { &self.wgsl }

    pub fn into_wgsl(self) -> String { self.wgsl }

    pub fn source(&self) -> &str {
        &self.prepared.source
    }

    pub fn stage(&self) -> validate::ShaderStage {
        self.prepared.stage
    }

    pub fn extensions(&self) -> ShaderExtensions {
        self.prepared.extensions
    }

    pub fn info_log(&self) -> &str {
        &self.info_log
    }

    /// The declared ESSL version, or 100 when the directive is omitted.
    pub fn version(&self) -> u32 {
        self.prepared.tu.effective_version()
    }
}

/// Compile once and retain the syntax and type facts needed by linking.
pub fn compile_artifact(
    source: &str,
    stage: validate::ShaderStage,
) -> Result<CompiledShader, CompileError> {
    compile_artifact_with_location_limits(source, stage, validate::StageLocationLimits::default())
}

/// Compile with the device's vertex input and fragment output slot limits.
pub fn compile_artifact_with_location_limits(
    source: &str,
    stage: validate::ShaderStage,
    limits: validate::StageLocationLimits,
) -> Result<CompiledShader, CompileError> {
    compile_artifact_with_limits(source, stage, limits, None)
}

/// Compile with the context's effective locations and default-uniform capacities.
/// Without a device's uniform limits, use the declared language's portable limits.
pub fn compile_artifact_with_limits(
    source: &str,
    stage: validate::ShaderStage,
    locations: validate::StageLocationLimits,
    uniforms: Option<validate::UniformVectorLimits>,
) -> Result<CompiledShader, CompileError> {
    compile_artifact_with_extensions(
        source,
        stage,
        locations,
        uniforms,
        ShaderExtensions::default(),
    )
}

/// Compile with the limits and GLSL extensions active in the owning context.
pub fn compile_artifact_with_extensions(
    source: &str,
    stage: validate::ShaderStage,
    locations: validate::StageLocationLimits,
    uniforms: Option<validate::UniformVectorLimits>,
    extensions: ShaderExtensions,
) -> Result<CompiledShader, CompileError> {
    compile_artifact_configured(source, stage, extensions, None, |version| {
        let uniforms = uniforms.unwrap_or_else(|| validate::UniformVectorLimits::portable(version));
        ShaderConstants::new(version, locations, uniforms)
    })
}

/// Compile using the effective limits selected by the context that owns this shader.
pub fn compile_artifact_for_context(
    source: &str,
    stage: validate::ShaderStage,
    limits: ContextShaderLimits,
    extensions: ShaderExtensions,
) -> Result<CompiledShader, CompileError> {
    compile_artifact_configured(
        source,
        stage,
        extensions,
        Some(limits.max_token_bytes),
        |version| ShaderConstants::for_context(version, limits),
    )
}

fn compile_artifact_configured(
    source: &str,
    stage: validate::ShaderStage,
    extensions: ShaderExtensions,
    token_limit: Option<usize>,
    constants: impl FnOnce(u32) -> ShaderConstants,
) -> Result<CompiledShader, CompileError> {
    let prepared =
        preprocess::prepare(source, extensions, token_limit).map_err(CompileError::Parse)?;
    let mut constants = constants(prepared.version.unwrap_or(100));
    constants.legacy_draw_buffers = extensions.ext_draw_buffers;
    let mut tu = parse_prepared(
        prepared,
        stage == validate::ShaderStage::Fragment,
        constants.limits.locations.fragment_outputs,
    )
    .map_err(CompileError::Parse)?;
    lower::resolve_global_bounds(&mut tu, stage, constants).map_err(CompileError::Lower)?;
    let checked = check::check_with_constants(&tu, Some(stage), constants);
    if !checked.diagnostics.is_empty() {
        return Err(CompileError::Check(checked.diagnostics));
    }
    let validation = validate::validate_with_limits(&tu, source, stage, &checked, constants.limits);
    if validation.num_errors() > 0 {
        return Err(CompileError::Validate(validation));
    }
    if tu.draw_buffers.is_some() {
        lower::check_draw_buffers(&mut tu, &checked, constants).map_err(CompileError::Lower)?;
    }
    let (checked, interfaces) = uniform_projection::prepare(&mut tu, checked, stage, constants)
        .map_err(CompileError::Lower)?;
    let wgsl = lower::lower_to_wgsl_with_types(&tu, stage, &checked, None, constants)
        .map_err(CompileError::Lower)?;
    let info_log = tu.preprocessor_info.clone() + &validation.info_log;
    Ok(CompiledShader {
        prepared: PreparedShader {
            interfaces,
            source: source.to_owned(),
            stage,
            tu,
            extensions,
            constants,
            types: checked.types,
            reachable_globals: checked.reachable_globals,
            call_outputs: checked.call_outputs,
            functions: checked.functions,
            reachable_array_sizes: checked.reachable_array_sizes,
            reachable_struct_fields: checked.reachable_struct_fields,
        },
        wgsl,
        info_log,
    })
}

/// Compile a shader pair under one interface and uniform layout owner.
pub fn compile_linked(
    vertex_source: &str,
    fragment_source: &str,
) -> Result<LinkedCompileResult, LinkedCompileError> {
    let mut vertex = parse_source(vertex_source).map_err(LinkedCompileError::Parse)?;
    let mut fragment = parse_source_for_stage(fragment_source, validate::ShaderStage::Fragment)
        .map_err(LinkedCompileError::Parse)?;
    let constants = |tu: &TranslationUnit| {
        let version = tu.effective_version();
        ShaderConstants::new(
            version,
            validate::StageLocationLimits::default(),
            validate::UniformVectorLimits::portable(version),
        )
    };
    for (tu, stage) in [
        (&mut vertex, validate::ShaderStage::Vertex),
        (&mut fragment, validate::ShaderStage::Fragment),
    ] {
        let limits = constants(tu);
        lower::resolve_global_bounds(tu, stage, limits).map_err(LinkedCompileError::Lower)?;
    }
    let vertex_checked = check::check_in_stage(&vertex, validate::ShaderStage::Vertex);
    if !vertex_checked.diagnostics.is_empty() {
        return Err(LinkedCompileError::Check(vertex_checked.diagnostics));
    }
    let fragment_checked = check::check_in_stage(&fragment, validate::ShaderStage::Fragment);
    if !fragment_checked.diagnostics.is_empty() {
        return Err(LinkedCompileError::Check(fragment_checked.diagnostics));
    }
    let vv = validate::validate_with_types(
        &vertex,
        vertex_source,
        validate::ShaderStage::Vertex,
        &vertex_checked,
    );
    let fv = validate::validate_with_types(
        &fragment,
        fragment_source,
        validate::ShaderStage::Fragment,
        &fragment_checked,
    );
    if vv.num_errors() > 0 || fv.num_errors() > 0 {
        return Err(LinkedCompileError::Validate(format!(
            "vertex: {}\nfragment: {}",
            vv.info_log, fv.info_log
        )));
    }
    let project = |tu: &mut TranslationUnit, checked, stage| {
        uniform_projection::prepare(tu, checked, stage, constants(tu)).map_err(LinkedCompileError::Lower)
    };
    let (vertex_checked, vi) = project(&mut vertex, vertex_checked, validate::ShaderStage::Vertex)?;
    let (fragment_checked, fi) = project(&mut fragment, fragment_checked, validate::ShaderStage::Fragment)?;
    let vertex = PreparedShader {
        interfaces: vi,
        source: vertex_source.to_owned(),
        stage: validate::ShaderStage::Vertex,
        constants: constants(&vertex),
        tu: vertex,
        extensions: ShaderExtensions::default(),
        types: vertex_checked.types,
        reachable_globals: vertex_checked.reachable_globals,
        call_outputs: vertex_checked.call_outputs,
        functions: vertex_checked.functions,
        reachable_array_sizes: vertex_checked.reachable_array_sizes,
        reachable_struct_fields: vertex_checked.reachable_struct_fields,
    };
    let fragment = PreparedShader {
        interfaces: fi,
        source: fragment_source.to_owned(),
        stage: validate::ShaderStage::Fragment,
        constants: constants(&fragment),
        tu: fragment,
        extensions: ShaderExtensions::default(),
        types: fragment_checked.types,
        reachable_globals: fragment_checked.reachable_globals,
        call_outputs: fragment_checked.call_outputs,
        functions: fragment_checked.functions,
        reachable_array_sizes: fragment_checked.reachable_array_sizes,
        reachable_struct_fields: fragment_checked.reachable_struct_fields,
    };
    let plan = plan_link(&vertex, &fragment)?;
    lower_linked(&vertex, &fragment, &plan)
}

/// Link already compiled shaders without reparsing, checking or validating.
/// Emission still runs under the pair's shared location and uniform plan.
pub fn link_compiled(
    vertex: &CompiledShader,
    fragment: &CompiledShader,
) -> Result<LinkedCompileResult, LinkedCompileError> {
    if vertex.stage() != validate::ShaderStage::Vertex
        || fragment.stage() != validate::ShaderStage::Fragment
    {
        return Err(LinkedCompileError::Link("shader stage mismatch".into()));
    }
    let plan = plan_link(&vertex.prepared, &fragment.prepared)?;
    lower_linked(&vertex.prepared, &fragment.prepared, &plan)
}

fn plan_link(
    vertex: &PreparedShader,
    fragment: &PreparedShader,
) -> Result<reflect::LinkedProgramPlan, LinkedCompileError> {
    let vertex_version = vertex.tu.effective_version();
    let fragment_version = fragment.tu.effective_version();
    if vertex_version != fragment_version {
        return Err(LinkedCompileError::Link(format!(
            "shader language version mismatch: vertex ESSL {vertex_version}, fragment ESSL {fragment_version}"
        )));
    }
    vertex
        .tu
        .check_invariant_link(&fragment.tu)
        .map_err(LinkedCompileError::Link)?;
    vertex.interfaces.check(&fragment.interfaces).map_err(LinkedCompileError::Link)?;
    shader_constants::validate_texture_use(vertex, fragment).map_err(LinkedCompileError::Link)?;
    let blocks = |shader: &PreparedShader| {
        reflect::std140::blocks(&shader.tu, shader.stage, &shader.types, shader.constants)
            .map_err(LinkedCompileError::Lower)
    };
    reflect::LinkedProgramPlan::build(vertex, fragment, blocks(vertex)?, blocks(fragment)?)
        .map_err(|_| LinkedCompileError::Link("stage interface or uniform type conflict".into()))
}

fn lower_linked(
    vertex: &PreparedShader,
    fragment: &PreparedShader,
    plan: &reflect::LinkedProgramPlan,
) -> Result<LinkedCompileResult, LinkedCompileError> {
    let (vertex_module, image_vertex_wgsl) =
        lower::lower_linked_vertex(vertex, plan).map_err(LinkedCompileError::Lower)?;
    let (fragment_module, fragment_without_depth_wgsl) =
        lower::lower_linked_fragment(fragment, plan).map_err(LinkedCompileError::Lower)?;
    let (vertex_layout, vertex_block_size) =
        lower::reflect_emitted_uniform_layout(&vertex_module.wgsl)
            .map_err(LinkedCompileError::Lower)?;
    let (fragment_layout, fragment_block_size) =
        lower::reflect_emitted_uniform_layout(&fragment_module.wgsl)
            .map_err(LinkedCompileError::Lower)?;
    if vertex_layout != fragment_layout || vertex_block_size != fragment_block_size {
        return Err(LinkedCompileError::Link(
            "linked stages emitted different uniform layouts".into(),
        ));
    }
    let vertex_reflection = reflect::reflect(&vertex.tu, vertex.stage);
    let mut uniforms = Vec::new();
    for uniform in plan.uniforms.iter().filter(|u| u.member_index.is_some()) {
        let logical_index = uniform.member_index.expect("filtered linked block member");
        let emitted = vertex_layout
            .iter()
            .find(|member| member.logical_index == logical_index)
            .ok_or_else(|| {
                LinkedCompileError::Link("emitted uniform block does not match linked plan".into())
            })?;
        uniforms.push(reflect::LinkedUniformLayout {
            name: uniform.name.clone(),
            kind: uniform.kind,
            member_index: emitted.member_index,
            byte_offset: emitted.offset,
            byte_size: emitted.size,
            array_length: uniform.array_length,
            array_stride: emitted.array_stride,
            matrix_stride: emitted.matrix_stride,
        });
    }
    let mut reflection = reflect::LinkedProgramReflection {
        attributes: vertex_reflection.inputs,
        uniforms,
        uniform_block_size: vertex_block_size,
        varyings: plan.varyings.clone(),
        samplers: plan.samplers.clone(),
        mip_sizes: plan.mip_sizes.clone(),
        fragment_float_precision: fragment.tu.fragment_float_precision(),
        ..Default::default()
    };
    reflection
        .record_activity(vertex, fragment, plan, &vertex_layout)
        .map_err(|_| {
            LinkedCompileError::Link("emitted uniform block does not match linked activity".into())
        })?;
    (reflection.uniform_blocks, reflection.block_uniforms) = plan
        .named_blocks
        .reflect(reflection.active_uniforms.len() as u32);
    Ok(LinkedCompileResult {
        point_raster: plan.point_raster,
        vertex_wgsl: vertex_module.wgsl,
        image_vertex_wgsl,
        fragment_wgsl: fragment_module.wgsl,
        fragment_without_depth_wgsl,
        fragment_window: fragment_module.fragment_window,
        depth_range: DepthRangeOverrides {
            vertex: vertex_module.depth_range,
            fragment: fragment_module.depth_range,
        },
        reflection,
    })
}

#[derive(Debug, Clone)]
pub struct LinkedCompileResult {
    pub point_raster: bool,
    pub vertex_wgsl: String,
    pub image_vertex_wgsl: String,
    pub fragment_wgsl: String,
    /// Only present for shaders that write `gl_FragDepth`. Use when the
    /// actual render pass does not provide a depth aspect. Shader execution
    /// still sees the depth value it wrote; this form does not export it.
    pub fragment_without_depth_wgsl: Option<String>,
    pub fragment_window: FragmentWindow,
    pub depth_range: DepthRangeOverrides,
    pub reflection: reflect::LinkedProgramReflection,
}

/// Viewport depth state needed by each linked stage. These values are
/// implementation state, independent of user-visible uniform reflection.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DepthRangeOverrides {
    pub vertex: bool,
    pub fragment: bool,
}

impl DepthRangeOverrides {
    pub(crate) const NEAR_ID: u16 = 2;
    pub(crate) const FAR_ID: u16 = 3;

    pub fn constants([near, far]: [f32; 2]) -> [(&'static str, f64); 2] {
        [("2", f64::from(near)), ("3", f64::from(far))]
    }
}

/// Pipeline constants visible to the fragment executable, independent of
/// user uniforms and swapchain/texture formats.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FragmentWindow {
    /// Required for GL window coordinates and the sign of GL Y derivatives.
    pub y_scale: bool,
    /// Required for GL window coordinates, not for derivatives alone.
    pub y_bias: bool,
}

impl FragmentWindow {
    // IDs are shared with the compiler's SPIR-V decorations and become
    // WGSL @id overrides, which wgpu identifies by their decimal strings.
    pub(crate) const Y_SCALE_ID: u16 = 0;
    pub(crate) const Y_BIAS_ID: u16 = 1;
    pub const Y_SCALE_KEY: &str = "0";
    pub const Y_BIAS_KEY: &str = "1";
}

#[derive(Debug)]
pub enum LinkedCompileError {
    Parse(Error),
    Check(Vec<check::TypeDiagnostic>),
    Validate(String),
    Lower(lower::LoweringError),
    Link(String),
}

/// Production-shaped entry: run the full ESSL → WGSL pipeline on
/// `source`. Stops at the first failing stage. Source text is
/// threaded through to the validator so info-log lines render with
/// real line numbers.
pub fn compile(source: &str, stage: validate::ShaderStage) -> Result<CompileResult, CompileError> {
    let compiled = compile_artifact(source, stage)?;
    Ok(CompileResult {
        wgsl: compiled.wgsl,
        info_log: compiled.info_log,
    })
}

/// Success result of [`compile`]. `info_log` carries any non-error
/// warnings; an empty string means a fully clean compile.
#[derive(Debug, Clone)]
pub struct CompileResult {
    pub wgsl: String,
    pub info_log: String,
}

/// Failure result of [`compile`]. Each variant identifies which
/// pipeline stage produced the failure; the inner payload is the
/// stage's native diagnostic shape so a caller that wants to render
/// `getShaderInfoLog` text has everything it needs.
#[derive(Debug)]
pub enum CompileError {
    Parse(Error),
    Check(Vec<check::TypeDiagnostic>),
    Validate(validate::ValidationResult),
    Lower(lower::LoweringError),
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompileError::Parse(e) => write!(f, "parse error: {:?}", e),
            CompileError::Check(diags) => {
                write!(f, "typecheck failed with {} diagnostic(s)", diags.len())
            },
            CompileError::Validate(r) => {
                write!(f, "validation failed with {} error(s)", r.num_errors())
            },
            CompileError::Lower(e) => write!(f, "lowering failed: {e}"),
        }
    }
}

/// Lex + parse `source` into a [`TranslationUnit`]. Convenience over
/// calling [`lex::lex`] and [`parse::parse`] separately.
///
/// A leading version directive and conditional branches are processed
/// before parsing. The tree retains the language version and maps rewritten
/// compiler spans back to their authored source for diagnostics.
pub fn parse_source(source: &str) -> Result<TranslationUnit, Error> {
    parse_source_for_stage(source, validate::ShaderStage::Vertex)
}

fn parse_source_for_stage(
    source: &str,
    stage: validate::ShaderStage,
) -> Result<TranslationUnit, Error> {
    parse_prepared(
        preprocess::prepare(source, ShaderExtensions::default(), None)?,
        stage == validate::ShaderStage::Fragment,
        1,
    )
}

fn parse_prepared(
    prepared: preprocess::Prepared,
    fragment: bool,
    draw_buffer_limit: u32,
) -> Result<TranslationUnit, Error> {
    let language = prepared.version.unwrap_or(100);
    let invariant_all = prepared.invariant_outputs(fragment)?;
    let mut tu = if fragment && language == 100 {
        let count = prepared
            .ext_draw_buffers_builtin
            .then_some(draw_buffer_limit);
        parse::parse_fragment(prepared.tokens, prepared.length, count)
    } else {
        parse::parse(prepared.tokens, prepared.length)
    }
    .map_err(|mut error| {
        error.span = prepared.source_map.original(error.span);
        error
    })?;
    tu.version = prepared.version;
    tu.invariant_all = invariant_all;
    tu.source_map = prepared.source_map;
    tu.ext_frag_depth_builtin = prepared.ext_frag_depth_builtin;
    tu.ext_shader_texture_lod_builtin = prepared.ext_shader_texture_lod_builtin;
    tu.oes_standard_derivatives_builtin = prepared.oes_standard_derivatives_builtin;
    tu.preprocessor_info = prepared.info_log;
    Ok(tu)
}
