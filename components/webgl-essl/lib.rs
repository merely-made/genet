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

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ShaderExtensions {
    pub ext_frag_depth: bool,
    pub ext_draw_buffers: bool,
    pub ext_shader_texture_lod: bool,
    pub oes_standard_derivatives: bool,
}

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

    pub fn version(&self) -> u32 {
        self.prepared.tu.effective_version()
    }
}

pub fn compile_artifact(
    source: &str,
    stage: validate::ShaderStage,
) -> Result<CompiledShader, CompileError> {
    compile_artifact_with_location_limits(source, stage, validate::StageLocationLimits::default())
}

pub fn compile_artifact_with_location_limits(
    source: &str,
    stage: validate::ShaderStage,
    limits: validate::StageLocationLimits,
) -> Result<CompiledShader, CompileError> {
    compile_artifact_with_limits(source, stage, limits, None)
}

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
    pub fragment_without_depth_wgsl: Option<String>,
    pub fragment_window: FragmentWindow,
    pub depth_range: DepthRangeOverrides,
    pub reflection: reflect::LinkedProgramReflection,
}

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

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FragmentWindow {
    pub y_scale: bool,
    pub y_bias: bool,
}

impl FragmentWindow {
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

pub fn compile(source: &str, stage: validate::ShaderStage) -> Result<CompileResult, CompileError> {
    let compiled = compile_artifact(source, stage)?;
    Ok(CompileResult {
        wgsl: compiled.wgsl,
        info_log: compiled.info_log,
    })
}

#[derive(Debug, Clone)]
pub struct CompileResult {
    pub wgsl: String,
    pub info_log: String,
}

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
