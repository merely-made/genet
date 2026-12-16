/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Step 6 spike: lower a typechecked ESSL translation unit to WGSL via
//! path A (ESSL â†’ SPIR-V (rspirv) â†’ naga IR (`spv-in`) â†’ WGSL
//! (`wgsl-out`)).
//!
//! Widened from the first proof to handle:
//!
//! * `void main() { gl_FragColor = <expr>; }` (fragment)
//! * `void main() { gl_Position  = <expr>; }` (vertex)
//!
//! where `<expr>` is built from:
//!
//! * Float / int literals (int promoted to float at the SPIR-V seam).
//! * `attribute vec_n a_name;` references in vertex shaders, loaded
//!   via OpLoad from sequentially-Location-decorated Input variables.
//! * Numeric constructors over scalars, vectors, and square matrices.
//!
//! Unsupported shapes still return `LoweringError::UnsupportedShape`
//! with a descriptive message. Each follow-up extension (uniforms,
//! varyings, binary ops, function calls, swizzles, texture samples)
//! drops into the same expression-driven shape.

use std::collections::HashMap;
use std::rc::Rc;

use rspirv::binary::Assemble;
use rspirv::dr::{Builder, Module, Operand};
use rspirv::spirv::{
    AddressingModel, BuiltIn, Capability, Decoration, ExecutionMode, ExecutionModel,
    FunctionControl, LoopControl, MemoryModel, SelectionControl, StorageClass, Word,
};

use crate::PreparedShader;
use crate::ast::{
    BinOp, Expr, ExternalDecl, ForInit, FunctionDef, LocalDecl, ParamDirection, Stmt,
    TranslationUnit, TypeKind, UnaryOp,
};
use crate::check::FunctionFacts;
use crate::constructors::{matrix_product, numeric_constructor};
use crate::shader_constants::ShaderConstants;
use crate::span::Span;
use crate::validate::{ShaderStage, StageLocationLimits, UniformVectorLimits};

mod capture;
mod capture_compute;
mod constants;
pub(crate) use constants::fold_call_array_lengths;
pub(crate) use constants::fold_interface_dimensions;
pub(crate) use constants::interface_indices;
pub(crate) use constants::resolve_global_bounds;
mod assignment;
mod constructors;
mod draw_buffers;
mod equality;
mod fragment_depth;
mod fragment_window;
pub(crate) use fragment_window::uses_input;
pub mod points;
mod function_args;
mod geometric;
mod index;
mod integers;
mod logic;
mod named_uniforms;
mod raster_depth;
mod stage_io;
pub(crate) use draw_buffers::check_draw_buffers;
mod texture;
mod uniforms;
mod wgsl;

use fragment_depth::FragmentDepth;
use stage_io::{CaptureLocations, StageTypes};
use texture::SamplerBinding;

pub use capture_compute::{
    CAPTURE_WORKGROUP_SIZE, CaptureInput, CaptureShader, CaptureVarying, compile_capture,
};

#[derive(Debug)]
pub enum LoweringError {
    NoMain,
    UnsupportedShape {
        what: String,
    },
    SpirvBuild(String),
    NagaParse(String),
    NagaValidate(String),
    WgslEmit(String),
    /// Failed to spawn the 8 MB-stack worker thread for naga work.
    /// Effectively only possible under OS resource exhaustion.
    ThreadSpawn(String),
    /// The worker thread panicked before signaling completion. The
    /// payload, if it was a string, is captured.
    ThreadJoin(String),
    /// naga's SPIR-V frontend or validator panicked. Caught via
    /// `std::panic::catch_unwind`; mirrors ANGLE / mozangle's
    /// `catch_unwind` posture on the GLSLâ†’SPIR-V path. naga's
    /// recursive validator and a few WGSL-emit paths can throw on
    /// malformed intermediate IR; for adversarial input this boundary
    /// is load-bearing rather than just defensive.
    NagaPanic(String),
}

impl std::fmt::Display for LoweringError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoweringError::NoMain => write!(f, "no `main` function defined"),
            LoweringError::UnsupportedShape { what } => write!(f, "unsupported shape: {what}"),
            LoweringError::SpirvBuild(m) => write!(f, "SPIR-V build error: {m}"),
            LoweringError::NagaParse(m) => write!(f, "naga spv-in parse error: {m}"),
            LoweringError::NagaValidate(m) => write!(f, "naga validation error: {m}"),
            LoweringError::WgslEmit(m) => write!(f, "WGSL emit error: {m}"),
            LoweringError::ThreadSpawn(m) => write!(f, "failed to spawn naga worker thread: {m}"),
            LoweringError::ThreadJoin(m) => write!(f, "naga worker thread panicked at join: {m}"),
            LoweringError::NagaPanic(m) => write!(f, "naga panicked: {m}"),
        }
    }
}

/// Public entry: lower `tu` to WGSL.
pub fn lower_to_wgsl(tu: &TranslationUnit, stage: ShaderStage) -> Result<String, LoweringError> {
    lower_to_wgsl_with_plan(tu, stage, None)
}

/// Lower one linked stage using locations and uniform members assigned by the
/// pair linker. The unlinked entry point above remains the single-shader API.
pub(crate) fn lower_to_wgsl_with_plan(
    tu: &TranslationUnit,
    stage: ShaderStage,
    plan: Option<&crate::reflect::LinkedProgramPlan>,
) -> Result<String, LoweringError> {
    // Run the typecheck pass so the lowering can consult the per-span
    // type annotations when emitting SPIR-V opcodes that depend on
    // operand types (e.g. OpFMul vs OpVectorTimesScalar).
    // Other type diagnostics remain the caller's responsibility.
    let version = tu.effective_version();
    let constants = ShaderConstants::new(
        version,
        StageLocationLimits::default(),
        UniformVectorLimits::portable(version),
    );
    let normalized;
    let tu = if constants::has_unresolved_global_bounds(tu) {
        normalized = {
            let mut tu = tu.clone();
            resolve_global_bounds(&mut tu, stage, constants)?;
            tu
        };
        &normalized
    } else {
        tu
    };
    let checked = crate::check::check_with_constants(tu, Some(stage), constants);
    if let Some(diagnostic) = checked.diagnostics.iter().find(|diagnostic| {
        matches!(
            diagnostic.kind,
            crate::check::TypeDiagnosticKind::InvalidOutputArgument { .. }
                | crate::check::TypeDiagnosticKind::InvalidFunctionDeclaration { .. }
                | crate::check::TypeDiagnosticKind::MissingFunctionDefinition { .. }
                | crate::check::TypeDiagnosticKind::UnknownFunction { .. }
                | crate::check::TypeDiagnosticKind::CallSignatureMismatch { .. }
        )
    }) {
        return Err(LoweringError::UnsupportedShape {
            what: format!("{:?}", diagnostic.kind),
        });
    }
    lower_to_wgsl_with_types(tu, stage, &checked, plan, constants)
}

/// Lower with the compiler's checked types, without repeating the type pass.
pub(crate) fn lower_to_wgsl_with_types(
    tu: &TranslationUnit,
    stage: ShaderStage,
    checked: &crate::check::CheckResult,
    plan: Option<&crate::reflect::LinkedProgramPlan>,
    builtin_constants: ShaderConstants,
) -> Result<String, LoweringError> {
    let depth = FragmentDepth::for_shader(tu, stage, &checked.call_outputs);
    naga_pipeline(
        serialize_spirv(
            tu,
            stage,
            (&checked.types, &checked.functions),
            plan,
            depth,
            builtin_constants,
        )?,
        false,
    )
}

pub(crate) fn lower_linked_vertex(
    shader: &PreparedShader,
    plan: &crate::reflect::LinkedProgramPlan,
) -> Result<(RasterShader, String), LoweringError> {
    let bytes = serialize_spirv(
        &shader.tu,
        shader.stage,
        (&shader.types, &shader.functions),
        Some(plan),
        FragmentDepth::Unused,
        shader.constants,
    )?;
    let screen = naga_pipeline_with_window(bytes.clone(), false)?;
    let image = naga_pipeline(bytes, true)?;
    Ok((screen, image))
}

pub(crate) fn lower_linked_fragment(
    shader: &PreparedShader,
    plan: &crate::reflect::LinkedProgramPlan,
) -> Result<(RasterShader, Option<String>), LoweringError> {
    let depth = FragmentDepth::for_shader(&shader.tu, shader.stage, &shader.call_outputs);
    let emit = |mode| {
        naga_pipeline_with_window(
            serialize_spirv(
                &shader.tu,
                shader.stage,
                (&shader.types, &shader.functions),
                Some(plan),
                mode,
                shader.constants,
            )?,
            false,
        )
    };
    let fragment = emit(depth)?;
    let depthless = if depth == FragmentDepth::Export {
        Some(emit(FragmentDepth::Private)?.wgsl)
    } else {
        None
    };
    Ok((fragment, depthless))
}

fn serialize_spirv(
    tu: &TranslationUnit,
    stage: ShaderStage,
    checked: (&HashMap<Span, TypeKind>, &FunctionFacts),
    plan: Option<&crate::reflect::LinkedProgramPlan>,
    depth: FragmentDepth,
    builtin_constants: ShaderConstants,
) -> Result<Vec<u8>, LoweringError> {
    let spirv = build_spirv(tu, stage, checked, plan, None, depth, builtin_constants)?;
    if std::env::var("WEBGL_ESSL_DUMP_SPIRV").is_ok() {
        use rspirv::binary::Disassemble;
        eprintln!("--- SPIR-V ---\n{}\n", spirv.disassemble());
    }
    let words = spirv.assemble();
    Ok(words.iter().flat_map(|w| w.to_le_bytes()).collect())
}

/// Run naga's `spv-in` parser, validator, and WGSL emitter inside an
/// 8 MB-stack worker thread, capturing any panic via
/// `std::panic::catch_unwind`. Mirrors ANGLE's hardening posture on
/// the GLSL â†’ SPIR-V path: naga's recursive validator can overflow
/// Windows' default 1 MB stack on deeply nested IR, and a few WGSL
/// emit paths can panic on malformed intermediate IR. For adversarial
/// shader input the boundary is load-bearing, not just defensive.
fn naga_pipeline(bytes: Vec<u8>, image_rows: bool) -> Result<String, LoweringError> {
    naga_pipeline_with_window(bytes, image_rows).map(|shader| shader.wgsl)
}

pub(crate) struct RasterShader {
    pub(crate) wgsl: String,
    pub(crate) fragment_window: crate::FragmentWindow,
    pub(crate) depth_range: bool,
}

fn naga_pipeline_with_window(
    bytes: Vec<u8>,
    image_rows: bool,
) -> Result<RasterShader, LoweringError> {
    let join_result = std::thread::Builder::new()
        .name("webgl-essl-naga".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_naga(&bytes, image_rows)
            }))
        })
        .map_err(|e| LoweringError::ThreadSpawn(format!("{e}")))?
        .join()
        .map_err(|e| LoweringError::ThreadJoin(format!("{e:?}")))?;

    match join_result {
        Ok(r) => r,
        Err(payload) => Err(LoweringError::NagaPanic(panic_payload_msg(payload))),
    }
}

/// Read the actual emitted WGSL uniform block layout. Parsing runs in the same
/// panic-isolated, 8 MiB worker used for shader translation.
pub(crate) fn reflect_emitted_uniform_layout(
    wgsl: &str,
) -> Result<(Vec<EmittedUniformMember>, u32), LoweringError> {
    let source = wgsl.to_owned();
    let result = std::thread::Builder::new()
        .name("webgl-essl-wgsl-layout".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let module = naga::front::wgsl::parse_str(&source)
                    .map_err(|e| LoweringError::NagaParse(format!("WGSL layout parse: {e:?}")))?;
                naga::valid::Validator::new(
                    naga::valid::ValidationFlags::all(),
                    naga::valid::Capabilities::all(),
                )
                .validate(&module)
                .map_err(|e| {
                    LoweringError::NagaValidate(format!("WGSL layout validation: {e:?}"))
                })?;
                let mut layouter = naga::proc::Layouter::default();
                layouter
                    .update(module.to_ctx())
                    .map_err(|e| LoweringError::NagaValidate(format!("WGSL layout: {e:?}")))?;
                for (_, global) in module.global_variables.iter() {
                    if global.space != naga::AddressSpace::Uniform
                        || !global
                            .binding
                            .as_ref()
                            .is_some_and(|b| b.group == 0 && b.binding == 0)
                    {
                        continue;
                    }
                    let ty = &module.types[global.ty];
                    if let naga::TypeInner::Struct { members, span } = &ty.inner {
                        return Ok((
                            uniforms::emitted_members(&module, &layouter, members),
                            *span,
                        ));
                    }
                    return Err(LoweringError::NagaParse(
                        "uniform binding 0 is not a struct".into(),
                    ));
                }
                Ok((Vec::new(), 0))
            }))
        })
        .map_err(|e| LoweringError::ThreadSpawn(format!("{e}")))?
        .join()
        .map_err(|e| LoweringError::ThreadJoin(format!("{e:?}")))?;
    result.map_err(|payload| LoweringError::NagaPanic(panic_payload_msg(payload)))?
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(crate) struct EmittedUniformMember {
    pub(crate) logical_index: u32,
    pub(crate) member_index: u32,
    pub(crate) offset: u32,
    pub(crate) size: u32,
    pub(crate) array_stride: Option<u32>,
    pub(crate) matrix_stride: Option<u32>,
    pub(crate) fields: Vec<Self>,
}

fn run_naga(bytes: &[u8], image_rows: bool) -> Result<RasterShader, LoweringError> {
    // The intermediate keeps ESSL clip-space Y, which already points up
    // like WGSL clip-space Y on the screen. For framebuffer image rows,
    // negate only the final position Y so GL bottom maps to physical row 0.
    let options = naga::front::spv::Options {
        adjust_coordinate_space: image_rows,
        ..Default::default()
    };
    let mut module = naga::front::spv::parse_u8_slice(bytes, &options)
        .map_err(|e| LoweringError::NagaParse(format!("{e:?}")))?;
    raster_depth::map_clip_depth(&mut module)?;
    texture::complete_array_size_helpers(&mut module);
    Ok(RasterShader {
        fragment_window: fragment_window::overrides(&module),
        depth_range: fragment_window::has_depth_range(&module),
        wgsl: wgsl::emit(&mut module)?,
    })
}

fn panic_payload_msg(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "naga panicked with non-string payload".to_string()
    }
}

#[cfg(test)]
mod safety_boundary_tests {
    use super::*;

    #[test]
    fn panic_payload_msg_extracts_str_slice() {
        let payload: Box<dyn std::any::Any + Send> = Box::new("oops");
        assert_eq!(panic_payload_msg(payload), "oops");
    }

    #[test]
    fn panic_payload_msg_extracts_string() {
        let payload: Box<dyn std::any::Any + Send> = Box::new(String::from("longer message"));
        assert_eq!(panic_payload_msg(payload), "longer message");
    }

    #[test]
    fn panic_payload_msg_falls_back_on_non_string_payload() {
        let payload: Box<dyn std::any::Any + Send> = Box::new(42i64);
        let msg = panic_payload_msg(payload);
        assert!(msg.contains("non-string"), "got: {msg}");
    }

    #[test]
    fn worker_thread_returns_inner_ok_unchanged() {
        // Verify the thread + catch_unwind wrapper is transparent for
        // happy-path bytes. Build a tiny SPIR-V module by hand (the
        // canonical const-color fragment skeleton) and feed it
        // through `naga_pipeline`.
        let mut b = Builder::new();
        b.set_version(1, 0);
        b.capability(Capability::Shader);
        b.memory_model(AddressingModel::Logical, MemoryModel::GLSL450);
        let type_void = b.type_void();
        let type_float = b.type_float(32, None);
        let type_vec4 = b.type_vector(type_float, 4);
        let ptr_output = b.type_pointer(None, StorageClass::Output, type_vec4);
        let output_var = b.variable(ptr_output, None, StorageClass::Output, None);
        b.decorate(output_var, Decoration::Location, [Operand::LiteralBit32(0)]);
        let c1 = b.constant_bit32(type_float, 1.0f32.to_bits());
        let color = b.constant_composite(type_vec4, [c1, c1, c1, c1]);
        let fn_type = b.type_function(type_void, []);
        let main_fn = b
            .begin_function(type_void, None, FunctionControl::NONE, fn_type)
            .unwrap();
        b.begin_block(None).unwrap();
        b.store(output_var, color, None, []).unwrap();
        b.ret().unwrap();
        b.end_function().unwrap();
        b.entry_point(ExecutionModel::Fragment, main_fn, "main", [output_var]);
        b.execution_mode(main_fn, ExecutionMode::OriginUpperLeft, []);
        let words = b.module().assemble();
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let wgsl = naga_pipeline(bytes, false).expect("naga_pipeline round-trip");
        assert!(wgsl.contains("@fragment"));
    }

    #[test]
    fn worker_thread_reports_naga_parse_error_for_garbage_bytes() {
        // Bytes that are not valid SPIR-V should fail in `run_naga`
        // at the parse step â€” not panic. The boundary still
        // propagates the typed error rather than swallowing it.
        let bytes = vec![0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x01, 0x02, 0x03];
        let result = naga_pipeline(bytes, false);
        match result {
            Err(LoweringError::NagaParse(_)) => {},
            other => panic!("expected NagaParse, got {other:?}"),
        }
    }
}

// ---------- AST navigation --------------------------------------------

fn find_main(tu: &TranslationUnit) -> Result<&FunctionDef, LoweringError> {
    tu.decls
        .iter()
        .find_map(|d| match d {
            ExternalDecl::Function(f) if f.name == "main" => Some(f),
            _ => None,
        })
        .ok_or(LoweringError::NoMain)
}

// ---------- SPIR-V emission -------------------------------------------

struct Ctx<'a> {
    translation: &'a TranslationUnit,
    b: Builder,
    stage: ShaderStage,
    version: u32,
    builtin_constants: ShaderConstants,
    fragment_window: fragment_window::WindowConstants,
    points: Option<points::Raster>,
    type_void: Word,
    type_float: Word,
    type_int: Word,
    type_bool: Word,
    type_bvec2: Word,
    type_bvec3: Word,
    type_bvec4: Word,
    type_ivec2: Word,
    type_ivec3: Word,
    type_ivec4: Word,
    uint_types: [Word; 4],
    type_sampler: Word,
    type_vec2: Word,
    type_vec3: Word,
    type_vec4: Word,
    matrix_types: [[Word; 3]; 3],
    /// ESSL identifier name -> Input variable binding. Vertex
    /// attributes always live here; fragment varyings join when
    /// stage == Fragment.
    inputs: HashMap<String, InputBinding>,
    /// ESSL identifier name -> Output variable binding. Vertex
    /// varyings live here when stage == Vertex; fragment shaders use
    /// the single primary output (gl_FragColor) directly.
    outputs: HashMap<String, OutputBinding>,
    /// ESSL uniform name -> the member index of that uniform inside
    /// the per-shader uniform block. Empty when the shader declares
    /// no uniforms.
    uniforms: HashMap<String, UniformBinding>,
    named_uniforms: named_uniforms::Registry,
    interface_indices: HashMap<Span, i64>,
    local_arrays: Option<constants::LocalArrays>,
    /// ESSL sampler name -> its OpVariable in UniformConstant
    /// storage and the matching SPIR-V SampledImage type id.
    samplers: HashMap<String, SamplerBinding>,
    /// SPIR-V Word for the uniform-block OpVariable (the single struct
    /// holding all uniforms). `None` when the shader has no uniforms.
    uniform_block_var: Option<Word>,
    /// Cached `OpConstant int <i>` words for OpAccessChain indices.
    int_constants: HashMap<i32, Word>,
    global_constants: HashMap<String, Word>,
    private_globals: HashMap<String, VariableBinding>,
    /// User-defined function name -> list of overload bindings.
    /// Populated by the pre-pass before main is lowered. Each
    /// `Vec` entry is a distinct (name, param-kinds) signature so
    /// ESSL Â§6.1.1 overloads dispatch to the matching SPIR-V
    /// function id at the call site.
    user_fns: HashMap<Span, UserFnBinding>,
    functions: &'a FunctionFacts,
    /// While lowering a user function's body, parameter names map to
    /// read-only OpFunctionParameter values. Mutable inputs have local storage.
    fn_params: HashMap<String, Word>,
    /// Function-scope local variables in the body currently being
    /// lowered. Keyed by the declaration's `Span` so two distinct
    /// `int i` declarations in nested loops each get their own
    /// `OpVariable` (and the runtime semantics stay correct under
    /// shadowing). The pre-pass populates this map; the main pass
    /// reads it via `lookup_local`. Cleared on function exit.
    locals: HashMap<Span, VariableBinding>,
    /// Stack of name resolution scopes. Each scope maps an
    /// identifier name to the `Span` of the declaration it resolves
    /// to in the current lexical context. Pushed at every Block /
    /// for-init / function entry; popped on exit. `lookup_local`
    /// walks inner-out so an inner shadow correctly hides an outer
    /// binding without aliasing its `OpVariable`.
    scope_stack: Vec<HashMap<String, Span>>,
    /// Cached `OpTypePointer Function T` ids, one per value type.
    /// Avoids emitting duplicate pointer type decls each time a
    /// local variable is allocated.
    function_ptr_types: HashMap<TypeKind, Word>,
    /// Stack of `break;` target labels. Each `emit_loop_cfg` pushes
    /// the loop's merge; each `Stmt::Switch` pushes its merge.
    /// `Stmt::Break` branches to the innermost entry.
    break_targets: Vec<Word>,
    /// Stack of `continue;` target labels. Pushed by `emit_loop_cfg`
    /// only â€” a switch does not push a continue target, so
    /// `continue;` inside a switch falls through to the enclosing
    /// loop's continue block (or errors if no loop encloses).
    continue_targets: Vec<Word>,
    /// Per-span type annotations from the typecheck pass; used to
    /// dispatch on operand types in binary-op lowering.
    types: &'a HashMap<Span, TypeKind>,
    /// SPIR-V Word for the `GLSL.std.450` extended instruction set
    /// import. Lazily allocated on the first built-in call that
    /// uses it, so trivial shaders that never call sin/cos/etc.
    /// don't carry the import.
    glsl_std_450: Option<Word>,
    /// User-defined struct types. Index matches
    /// [`TypeKind::Struct`] (and the parser's struct-index
    /// assignment). Each entry caches the `OpTypeStruct` id and
    /// a field map for `s.field` access lowering.
    struct_types: Vec<Option<StructTypeInfo>>,
    logical_array_types: HashMap<(Word, u32), Word>,
    /// Struct tag name â†’ its registry index. Lets `Foo(args)`
    /// constructor calls resolve in `lower_expr`'s `Call`
    /// branch in O(1).
    struct_name_to_idx: HashMap<String, u32>,
}

#[derive(Clone)]
struct StructTypeInfo {
    type_id: Word,
    /// Field name â†’ (zero-based member index, ESSL type).
    fields: HashMap<String, (u32, TypeKind)>,
    field_types: Vec<TypeKind>,
    field_value_types: Vec<Word>,
    field_array_lengths: Vec<Option<u32>>,
}

struct InputBinding {
    /// SPIR-V `OpVariable` Words for this input. A non-matrix
    /// input has one entry; a matrix input is column-split into
    /// N entries (one per column), each a vec_n Input variable
    /// at sequential Locations. The Ident-lookup site loads each
    /// column and composite-constructs the matrix.
    vars: Vec<Word>,
    array: Option<VariableBinding>,
    /// SPIR-V type Word the `OpLoad` returns. For non-matrix
    /// inputs that's the value type; for matrix inputs it's the
    /// per-column vec_n type.
    pointee_type: Word,
    /// ESSL value type of the assembled binding. For a matrix
    /// input this is `Mat_n`, not the column type.
    kind: TypeKind,
    storage: StorageClass,
}

#[derive(Clone)]
struct OutputBinding {
    /// SPIR-V `OpVariable` Words for this output. One entry for
    /// a non-matrix output; N entries for a column-split matrix
    /// output (one per column, sequential Locations).
    vars: Vec<Word>,
    /// Private logical array, exported to flat interface locations on return.
    array: Option<VariableBinding>,
    /// ESSL value type of the assembled binding (matches the
    /// declared `varying`/`out` type).
    kind: TypeKind,
    storage: StorageClass,
}

struct UniformBinding {
    /// Zero-based index of this uniform inside the block struct.
    member_index: u32,
    /// SPIR-V Word for the value type of this member (used in
    /// OpAccessChain return type construction).
    pointee_type: Word,
    /// ESSL value type. Mirror of InputBinding::kind.
    kind: TypeKind,
    array: Option<UniformArray>,
    fields: Rc<[UniformField]>,
}

struct UniformField {
    member_index: u32,
    pointee_type: Word,
    fields: Rc<[UniformField]>,
}

fn logical_array_type(ctx: &mut Ctx, element: Word, length: u32) -> Word {
    stage_io::array_type(
        &mut ctx.b,
        ctx.uint_types[0],
        &mut ctx.logical_array_types,
        element,
        length,
    )
}

#[derive(Clone, Copy)]
struct UniformArray {
    length: u32,
    padded: bool,
}

#[derive(Clone)]
struct UserFnBinding {
    /// SPIR-V Word for the OpFunction (the callable id).
    func_id: Word,
    arguments: Vec<UserFnArgument>,
    /// Return type.
    result: TypeKind,
}

#[derive(Clone, Copy)]
struct UserFnArgument {
    value_type: Word,
    pointer_type: Word,
    direction: ParamDirection,
    array_length: Option<u32>,
}

#[derive(Clone, Copy)]
struct VariableBinding {
    /// SPIR-V Word for the `OpVariable` allocating mutable storage.
    var: Word,
    /// SPIR-V Word for the pointee (value) type. Used when emitting
    /// `OpLoad` to read the local.
    pointee_type: Word,
    /// ESSL value type. Mirror of `InputBinding::kind`. Used by
    /// LHS-swizzle lowering to dispatch on component count.
    kind: TypeKind,
    array_length: Option<u32>,
    storage: StorageClass,
}

fn build_spirv(
    tu: &TranslationUnit,
    stage: ShaderStage,
    (types, functions): (&HashMap<Span, TypeKind>, &FunctionFacts),
    plan: Option<&crate::reflect::LinkedProgramPlan>,
    capture: Option<CaptureLocations>,
    depth: FragmentDepth,
    builtin_constants: ShaderConstants,
) -> Result<Module, LoweringError> {
    let main = find_main(tu)?;

    let mut b = Builder::new();
    b.set_version(1, 0);
    b.capability(Capability::Shader);
    b.memory_model(AddressingModel::Logical, MemoryModel::GLSL450);

    let type_void = b.type_void();
    let type_float = b.type_float(32, None);
    let type_int = b.type_int(32, 1);
    let type_bool = b.type_bool();
    let type_bvec2 = b.type_vector(type_bool, 2);
    let type_bvec3 = b.type_vector(type_bool, 3);
    let type_bvec4 = b.type_vector(type_bool, 4);
    let type_ivec2 = b.type_vector(type_int, 2);
    let type_ivec3 = b.type_vector(type_int, 3);
    let type_ivec4 = b.type_vector(type_int, 4);
    let type_uint = b.type_int(32, 0);
    let uint_types = [
        type_uint,
        b.type_vector(type_uint, 2),
        b.type_vector(type_uint, 3),
        b.type_vector(type_uint, 4),
    ];
    let type_vec2 = b.type_vector(type_float, 2);
    let type_vec3 = b.type_vector(type_float, 3);
    let type_vec4 = b.type_vector(type_float, 4);
    let matrix_types = [2, 3, 4].map(|columns| {
        [type_vec2, type_vec3, type_vec4].map(|column_type| b.type_matrix(column_type, columns))
    });

    let type_sampler = b.type_sampler();

    let stage_types = StageTypes {
        float_types: [type_float, type_vec2, type_vec3, type_vec4],
        int_types: [type_int, type_ivec2, type_ivec3, type_ivec4],
        uint_types,
        matrix_types,
    };
    // Inputs: vertex attributes always; fragment varyings under
    // ShaderStage::Fragment.
    let reflection = crate::reflect::reflect(tu, stage);
    let mut array_types = HashMap::new();
    let mut inputs = register_inputs(
        &mut b,
        tu,
        stage,
        stage_types,
        plan,
        &reflection,
        &mut array_types,
    )?;
    let raster_points = stage == ShaderStage::Vertex && capture.is_none()
        && plan.is_some_and(|plan| plan.point_raster);
    if stage == ShaderStage::Vertex && (tu.effective_version() == 300 || raster_points) {
        inputs.insert(
            "gl_VertexID".into(),
            stage_io::builtin_input(&mut b, BuiltIn::VertexIndex, type_int, TypeKind::Int),
        );
        inputs.insert(
            "gl_InstanceID".into(),
            stage_io::builtin_input(&mut b, BuiltIn::InstanceIndex, type_int, TypeKind::Int),
        );
    }

    if stage == ShaderStage::Fragment {
        for (name, builtin, ty, kind) in [
            (
                crate::ast::FRAG_COORD,
                BuiltIn::FragCoord,
                type_vec4,
                TypeKind::Vec4,
            ),
            (
                crate::ast::FRONT_FACING,
                BuiltIn::FrontFacing,
                type_bool,
                TypeKind::Bool,
            ),
        ] {
            if fragment_window::uses_input(tu, name) {
                inputs.insert(
                    name.into(),
                    stage_io::builtin_input(&mut b, builtin, ty, kind),
                );
            }
        }
    }

    // Outputs: under ShaderStage::Vertex, varyings become Output
    // variables decorated with sequential Locations. Fragment shaders
    // use the single gl_FragColor output and don't register varyings
    // here.
    let mut outputs = register_varying_outputs(
        &mut b,
        tu,
        stage_types,
        &reflection.outputs,
        &mut array_types,
    )?;
    if stage == ShaderStage::Vertex {
        outputs.insert(
            "gl_PointSize".into(),
            stage_io::point_size(&mut b, capture, type_float),
        );
    }
    if stage == ShaderStage::Fragment && uses_input(tu, "gl_PointCoord") {
        let location = plan.and_then(|p| p.point_coord).unwrap_or_else(|| {
            reflection.inputs.iter().map(|i| {
                i.location + crate::reflect::location_span_for(i.kind) * i.array_length.unwrap_or(1)
            }).max().unwrap_or(0)
        });
        inputs.insert("gl_PointCoord".into(), points::input(&mut b, location, type_vec2));
    }
    let points = raster_points.then(|| {
        points::Raster::new(&mut b, &mut outputs, plan.and_then(|p| p.point_coord), type_float, type_vec2)
    });
    let mut private_globals = HashMap::new();
    if let Some(name) = tu.fragment_depth_name()
        && let Some(binding) = depth.allocate(&mut b, type_float, name)
    {
        if depth == FragmentDepth::Export {
            outputs.insert(
                name.into(),
                OutputBinding {
                    vars: vec![binding.var],
                    array: None,
                    kind: TypeKind::Float,
                    storage: StorageClass::Output,
                },
            );
        } else {
            private_globals.insert(name.into(), binding);
        }
    }

    // Uniforms wrapped in a single Block-decorated struct.
    let (uniforms, uniform_block_var) = uniforms::register(&mut b, tu, stage_types, plan)?;

    // Sampler uniforms live in their own `UniformConstant`
    // storage class â€” they cannot go inside the Block-decorated
    // struct. Each ESSL sampler becomes a pair of SPIR-V
    // variables (image + sampler) decorated with consecutive
    // bindings starting at 1 (Binding 0 is the uniform block
    // when present).
    let samplers = texture::register(&mut b, tu, stage_types, type_sampler, plan)?;
    let standalone_blocks;
    let named_blocks = if let Some(plan) = plan {
        plan.named_blocks.stage(stage)
    } else {
        standalone_blocks = crate::reflect::std140::standalone(
            tu,
            stage,
            types,
            1 + 2 * samplers.len() as u32,
            builtin_constants,
        )?;
        &standalone_blocks
    };
    let named_uniforms = named_uniforms::register(&mut b, stage_types, named_blocks);
    let interface_indices = if named_blocks.is_empty() {
        HashMap::new()
    } else {
        constants::interface_indices(tu, types, builtin_constants)
    };

    // ESSL 300 has no implicit color output, even when the shader only
    // writes depth or discards. This also permits a real depth-only draw.
    let primary_output: Option<Word> =
        if stage == ShaderStage::Vertex || tu.effective_version() == 100 {
            let ptr_output = b.type_pointer(None, StorageClass::Output, type_vec4);
            let var = b.variable(ptr_output, None, StorageClass::Output, None);
            match stage {
                ShaderStage::Vertex => {
                    if let Some(locations) = capture {
                        b.decorate(
                            var,
                            Decoration::Location,
                            [Operand::LiteralBit32(locations.position)],
                        );
                    } else {
                        b.decorate(
                            var,
                            Decoration::BuiltIn,
                            [Operand::BuiltIn(BuiltIn::Position)],
                        );
                        if tu.invariant_all || tu.invariants.contains_key("gl_Position") {
                            b.decorate(var, Decoration::Invariant, []);
                        }
                    }
                },
                ShaderStage::Fragment => {
                    b.decorate(var, Decoration::Location, [Operand::LiteralBit32(0)]);
                },
            }
            Some(var)
        } else {
            None
        };
    if let Some(var) = primary_output {
        let name = match stage {
            ShaderStage::Vertex => "gl_Position",
            ShaderStage::Fragment => "gl_FragColor",
        };
        let binding = OutputBinding {
            vars: vec![var],
            array: None,
            kind: TypeKind::Vec4,
            storage: StorageClass::Output,
        };
        if stage == ShaderStage::Fragment && tu.effective_version() == 100 {
            if let Some(count) = tu.draw_buffers {
                let data =
                    draw_buffers::register(&mut b, stage_types, &mut array_types, var, count)?;
                outputs.insert("gl_FragData".into(), data);
            } else {
                outputs.insert(crate::ast::LEGACY_FRAG_DATA_ZERO.into(), binding.clone());
            }
        }
        outputs.insert(name.into(), binding);
    }

    let mut ctx = Ctx {
        b,
        points,
        stage,
        version: tu.effective_version(),
        builtin_constants,
        fragment_window: fragment_window::WindowConstants::default(),
        type_void,
        type_float,
        type_int,
        type_bool,
        type_bvec2,
        type_bvec3,
        type_bvec4,
        type_ivec2,
        type_ivec3,
        type_ivec4,
        uint_types,
        type_sampler,
        type_vec2,
        type_vec3,
        type_vec4,
        matrix_types,
        inputs,
        outputs,
        uniforms,
        named_uniforms,
        interface_indices,
        translation: tu,
        local_arrays: None,
        samplers,
        uniform_block_var,
        int_constants: HashMap::new(),
        global_constants: HashMap::new(),
        private_globals,
        user_fns: HashMap::new(),
        functions,
        fn_params: HashMap::new(),
        locals: HashMap::new(),
        scope_stack: Vec::new(),
        function_ptr_types: HashMap::new(),
        break_targets: Vec::new(),
        continue_targets: Vec::new(),
        types,
        glsl_std_450: None,
        struct_types: Vec::new(),
        logical_array_types: array_types,
        struct_name_to_idx: HashMap::new(),
    };

    // Allocate `OpTypeStruct` for each user struct, in source
    // order so the registry index matches the parser's
    // `TypeKind::Struct(i)` assignment. Fields fall back to
    // their member types via `spv_type_for_kind`.
    let dimensions = fold_interface_dimensions(tu, types, builtin_constants)?;
    for d in &tu.decls {
        let ExternalDecl::Struct(s) = d else { continue };
        let mut field_types: Vec<Word> = Vec::with_capacity(s.fields.len());
        let mut field_array_lengths = Vec::with_capacity(s.fields.len());
        let mut fields: HashMap<String, (u32, TypeKind)> = HashMap::new();
        let mut ok = true;
        for (i, f) in s.fields.iter().enumerate() {
            match spv_type_for_kind(&ctx, f.ty.kind) {
                Some(mut ty) => {
                    let length = f
                        .array_length
                        .as_ref()
                        .map(|bound| dimensions[&bound.span()]);
                    if let Some(length) = length {
                        ty = logical_array_type(&mut ctx, ty, length);
                    }
                    field_types.push(ty);
                    field_array_lengths.push(length);
                    fields.insert(f.name.clone(), (i as u32, f.ty.kind));
                },
                None => {
                    ok = false;
                    break;
                },
            }
        }
        // A struct containing an opaque field has no SPIR-V value type.
        // Its projected uniform leaves are registered separately. Keep the
        // parser's index so subsequent numeric struct types stay addressable.
        if !ok {
            ctx.struct_types.push(None);
            continue;
        }
        let type_id = ctx.b.type_struct(field_types.iter().copied());
        let idx = ctx.struct_types.len() as u32;
        if let Some(n) = &s.name {
            ctx.struct_name_to_idx.insert(n.clone(), idx);
        }
        ctx.struct_types.push(Some(StructTypeInfo {
            type_id,
            fields,
            field_types: s.fields.iter().map(|field| field.ty.kind).collect(),
            field_value_types: field_types,
            field_array_lengths,
        }));
    }

    constants::lower_globals(&mut ctx, tu)?;

    // Emit user function definitions before main, so OpFunctionCall
    // in main can reference them by id. ESSL allows forward
    // references; this matches that ordering.
    emit_user_functions(&mut ctx, tu)?;

    // void main() { ... }
    let fn_type = ctx.b.type_function(type_void, []);
    let main_fn = ctx
        .b
        .begin_function(type_void, None, FunctionControl::NONE, fn_type)
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    ctx.b
        .begin_block(None)
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;

    lower_main_body(&mut ctx, main, stage, primary_output)?;
    if ctx.b.selected_block().is_some() {
        stage_io::write_output_arrays(&mut ctx)?;
        points::finish(&mut ctx)?;
        ctx.b
            .ret()
            .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    }
    ctx.b
        .end_function()
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;

    // Entry-point interface: every input and every output variable
    // the shader exposes. Uniforms are bound via DescriptorSet and
    // are not in the interface list.
    let execution_model = match stage {
        ShaderStage::Vertex => ExecutionModel::Vertex,
        ShaderStage::Fragment => ExecutionModel::Fragment,
    };
    let mut interface: Vec<Word> = Vec::new();
    for b in ctx.inputs.values() {
        if b.storage == StorageClass::Input {
            interface.extend(b.vars.iter().copied());
        }
    }
    for b in ctx.outputs.values() {
        if b.storage == StorageClass::Output {
            interface.extend(b.vars.iter().copied());
        }
    }
    for s in ctx.samplers.values() {
        interface.push(s.image_var);
        interface.push(s.sampler_var);
    }
    interface.sort_unstable();
    interface.dedup();
    ctx.b
        .entry_point(execution_model, main_fn, "main", interface);
    if stage == ShaderStage::Fragment {
        ctx.b
            .execution_mode(main_fn, ExecutionMode::OriginUpperLeft, []);
        if depth == FragmentDepth::Export {
            ctx.b
                .execution_mode(main_fn, ExecutionMode::DepthReplacing, []);
        }
    }

    Ok(ctx.b.module())
}

fn register_varying_outputs(
    b: &mut Builder,
    tu: &TranslationUnit,
    types: StageTypes,
    reflected: &[crate::reflect::OutputBinding],
    array_types: &mut HashMap<(Word, u32), Word>,
) -> Result<HashMap<String, OutputBinding>, LoweringError> {
    let mut outputs = HashMap::new();
    // Output storage qualifiers per stage:
    //   Vertex   stage: `varying` (ESSL 1.00) + `out` (ESSL 3.00).
    //   Fragment stage: `out` only (ESSL 3.00); `gl_FragColor`
    //                   is the implicit ESSL 1.00 output and is
    //                   handled separately as the primary.
    for d in &tu.decls {
        let ExternalDecl::Global(g) = d else { continue };
        let Some(binding) = reflected.iter().find(|binding| binding.name == g.name) else {
            continue;
        };
        let kind = g.ty.kind;
        let Some((column_type, column_count)) = types.location_type(kind) else {
            continue;
        };
        let base_location = binding.location;
        let ptr_ty = b.type_pointer(None, StorageClass::Output, column_type);
        let count = stage_io::location_count(binding.array_length, column_count)?;
        let mut vars = Vec::with_capacity(count as usize);
        for column in 0..count {
            let var = b.variable(ptr_ty, None, StorageClass::Output, None);
            b.decorate(
                var,
                Decoration::Location,
                [Operand::LiteralBit32(base_location + column)],
            );
            stage_io::interpolation(b, var, g);
            vars.push(var);
        }
        let array = binding.array_length.map(|length| {
            stage_io::private_array(b, types, array_types, kind, column_type, length)
        });
        outputs.insert(
            g.name.clone(),
            OutputBinding {
                vars,
                array,
                kind,
                storage: StorageClass::Output,
            },
        );
    }
    Ok(outputs)
}

/// Context describing main's special output target. Threaded
/// through `lower_stmt` so an assignment to `gl_Position` /
/// `gl_FragColor` resolves to `primary_output` instead of an
/// undefined identifier.
struct MainCtx {
    /// `(name, var)` of the implicit primary output:
    /// `("gl_Position", var)` for Vertex, `("gl_FragColor", var)`
    /// for Fragment under ESSL 1.00. `None` when the shader is
    /// an ESSL 3.00 fragment that declares its own `out`
    /// variables â€” assignments then route through `ctx.outputs`.
    primary: Option<(&'static str, Word)>,
}

fn lower_main_body(
    ctx: &mut Ctx,
    main: &FunctionDef,
    stage: ShaderStage,
    primary_output: Option<Word>,
) -> Result<(), LoweringError> {
    let main_ctx = MainCtx {
        primary: match (stage, primary_output) {
            (ShaderStage::Vertex, Some(v)) => Some(("gl_Position", v)),
            (ShaderStage::Fragment, Some(v)) => Some(("gl_FragColor", v)),
            _ => None,
        },
    };
    // Hoist all locals declared anywhere in the body (including
    // nested If branches) into the entry block. SPIR-V requires
    // Function-storage OpVariables to live in the function's
    // first block.
    pre_allocate_locals(ctx, &main.body.stmts)?;
    stage_io::read_input_arrays(ctx)?;
    // Push main's outermost lexical scope so top-level locals
    // declared directly in the function body (not in a nested
    // Block) have somewhere to register.
    ctx.scope_stack.push(HashMap::new());
    let mut walk_result = Ok(());
    for stmt in &main.body.stmts {
        if let Err(e) = lower_stmt(ctx, stmt, Some(&main_ctx)) {
            walk_result = Err(e);
            break;
        }
        if ctx.b.selected_block().is_none() {
            break;
        }
    }
    ctx.scope_stack.pop();
    walk_result
}

/// Pre-pass over a function body: walk every nested `Stmt::Decl`
/// (including those inside If branches, Block bodies, and For
/// inits) and allocate the matching `OpVariable` with Function
/// storage in the current (entry) block. Subsequent `lower_stmt`
/// calls then only emit the initializer `OpStore`.
fn pre_allocate_locals(ctx: &mut Ctx, stmts: &[Stmt]) -> Result<(), LoweringError> {
    for s in stmts {
        scan_stmt_for_decls(ctx, s)?;
    }
    Ok(())
}

fn scan_stmt_for_decls(ctx: &mut Ctx, s: &Stmt) -> Result<(), LoweringError> {
    match s {
        Stmt::Decl(d) => allocate_local(ctx, d),
        Stmt::DeclList { declarations, .. } => {
            declarations.iter().try_for_each(|d| allocate_local(ctx, d))
        },
        Stmt::Block(b) => pre_allocate_locals(ctx, &b.stmts),
        Stmt::If { then, else_, .. } => {
            scan_stmt_for_decls(ctx, then)?;
            if let Some(e) = else_ {
                scan_stmt_for_decls(ctx, e)?;
            }
            Ok(())
        },
        Stmt::While { body, .. } => scan_stmt_for_decls(ctx, body),
        Stmt::Do { body, .. } => scan_stmt_for_decls(ctx, body),
        Stmt::Switch { body, .. } => pre_allocate_locals(ctx, &body.stmts),
        Stmt::For { init, body, .. } => {
            match init {
                ForInit::Decl(d) => allocate_local(ctx, d)?,
                ForInit::DeclList(declarations) => {
                    declarations
                        .iter()
                        .try_for_each(|d| allocate_local(ctx, d))?;
                },
                ForInit::Empty | ForInit::Expr(_) => {},
            }
            scan_stmt_for_decls(ctx, body)
        },
        _ => Ok(()),
    }
}

/// Allocate one `OpVariable` per source-level declaration. Keyed
/// by `d.span` (every Decl has a unique span), so two `int i`
/// declarations in nested scopes each get their own variable and
/// never alias.
fn allocate_local(ctx: &mut Ctx, d: &crate::ast::LocalDecl) -> Result<(), LoweringError> {
    if ctx.locals.contains_key(&d.span) {
        return Ok(());
    }
    let element_type =
        spv_type_for_kind(ctx, d.ty.kind).ok_or_else(|| LoweringError::UnsupportedShape {
            what: format!("local `{}` type {:?} is not lowered", d.name, d.ty.kind),
        })?;
    let (ptr_ty, pointee_type, array_length) =
        if let Some(length) = &d.array_length {
            let arrays = known_array_constants(ctx);
            let size = *arrays.lengths.get(&length.span()).ok_or_else(|| {
                LoweringError::UnsupportedShape {
                    what: format!(
                        "local array `{}` needs a positive integral constant length",
                        d.name
                    ),
                }
            })?;
            let array_type = logical_array_type(ctx, element_type, size);
            let pointer = ctx.b.type_pointer(None, StorageClass::Function, array_type);
            (pointer, array_type, Some(size))
        } else {
            (function_ptr_for(ctx, d.ty.kind)?, element_type, None)
        };
    let var = ctx.b.variable(ptr_ty, None, StorageClass::Function, None);
    ctx.locals.insert(
        d.span,
        VariableBinding {
            var,
            pointee_type,
            kind: d.ty.kind,
            array_length,
            storage: StorageClass::Function,
        },
    );
    Ok(())
}

/// Resolve `name` against the active lexical scope stack, walking
/// inner-out so a shadowing inner declaration hides any outer one.
fn lookup_local(ctx: &Ctx, name: &str) -> Option<VariableBinding> {
    for scope in ctx.scope_stack.iter().rev() {
        if let Some(span) = scope.get(name) {
            if let Some(binding) = ctx.locals.get(span).copied() {
                return Some(binding);
            }
        }
    }
    None
}

fn lookup_writable_variable(ctx: &Ctx, name: &str) -> Option<VariableBinding> {
    lookup_local(ctx, name).or_else(|| {
        if ctx.fn_params.contains_key(name) {
            return None;
        }
        ctx.private_globals
            .get(name)
            .copied()
            .or_else(|| ctx.outputs.get(name).and_then(|output| output.array))
    })
}

fn known_array_constants<'ctx>(ctx: &'ctx mut Ctx<'_>) -> &'ctx constants::LocalArrays {
    ctx.local_arrays.get_or_insert_with(|| {
        constants::local_arrays(ctx.translation, ctx.types, ctx.builtin_constants)
    })
}

fn lower_local_decl(ctx: &mut Ctx, decl: &LocalDecl) -> Result<(), LoweringError> {
    let binding = *ctx
        .locals
        .get(&decl.span)
        .ok_or_else(|| LoweringError::UnsupportedShape {
            what: format!("local `{}` was not pre-allocated", decl.name),
        })?;
    // The name becomes visible after its initializer, which can still
    // refer to an enclosing declaration of the same name.
    if let Some(init) = &decl.init {
        if binding.array_length.is_some() && ctx.version < 300 {
            return Err(LoweringError::UnsupportedShape {
                what: format!("array initializer for `{}` requires ESSL 300", decl.name),
            });
        }
        let value = lower_expr(ctx, init)?;
        ctx.b
            .store(binding.var, value, None, [])
            .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))?;
    }
    ctx.scope_stack
        .last_mut()
        .ok_or_else(|| LoweringError::UnsupportedShape {
            what: format!("local `{}` declared outside any lexical scope", decl.name),
        })?
        .insert(decl.name.clone(), decl.span);
    Ok(())
}

fn lower_scoped_stmt(
    ctx: &mut Ctx,
    stmt: &Stmt,
    main_ctx: Option<&MainCtx>,
) -> Result<(), LoweringError> {
    ctx.scope_stack.push(HashMap::new());
    let result = lower_stmt(ctx, stmt, main_ctx);
    ctx.scope_stack.pop();
    result
}

/// Lower a single statement. `main_ctx` is `Some` when lowering the
/// entry-point body, providing the special-case routing for
/// `gl_Position` / `gl_FragColor` writes. `None` when lowering a
/// user function body.
fn lower_stmt(ctx: &mut Ctx, stmt: &Stmt, main_ctx: Option<&MainCtx>) -> Result<(), LoweringError> {
    match stmt {
        Stmt::Decl(d) => lower_local_decl(ctx, d),
        Stmt::DeclList { declarations, .. } => declarations
            .iter()
            .try_for_each(|d| lower_local_decl(ctx, d)),
        Stmt::Expr(Expr::Assign { op, lhs, rhs, .. }) => {
            assignment::assign(ctx, *op, lhs, rhs, main_ctx).map(|_| ())
        },
        Stmt::Expr(expr) => {
            // Side-effecting expressions as statements: increment /
            // decrement on a local (`++i;`), or any other expression
            // whose value is discarded. lower_expr emits the side
            // effects; we drop the result.
            let _ = lower_expr(ctx, expr)?;
            Ok(())
        },
        Stmt::Return { value: Some(e), .. } => {
            if main_ctx.is_some() {
                return Err(LoweringError::UnsupportedShape {
                    what: "`return <expr>;` in main is not lowered".into(),
                });
            }
            let v = lower_expr(ctx, e)?;
            ctx.b
                .ret_value(v)
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
            Ok(())
        },
        Stmt::Return { value: None, .. } => {
            if main_ctx.is_some() {
                stage_io::write_output_arrays(ctx)?;
                points::finish(ctx)?;
            }
            ctx.b
                .ret()
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
            Ok(())
        },
        Stmt::Discard { .. } => {
            // ESSL fragment-only. The validator's R2 already
            // rejects discard in vertex stage, so we don't gate
            // on `main_ctx.stage` here. OpKill is a block
            // terminator.
            ctx.b
                .kill()
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
            Ok(())
        },
        Stmt::Break { .. } => {
            let target =
                *ctx.break_targets
                    .last()
                    .ok_or_else(|| LoweringError::UnsupportedShape {
                        what: "`break;` outside of a loop or switch is not lowered".into(),
                    })?;
            ctx.b
                .branch(target)
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
            Ok(())
        },
        Stmt::Continue { .. } => {
            let target =
                *ctx.continue_targets
                    .last()
                    .ok_or_else(|| LoweringError::UnsupportedShape {
                        what: "`continue;` outside of a loop is not lowered".into(),
                    })?;
            ctx.b
                .branch(target)
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
            Ok(())
        },
        Stmt::Block(b) => {
            // Push a fresh lexical scope so locals declared inside
            // the block don't leak. The Function-storage
            // `OpVariable`s still live for the entire function (per
            // SPIR-V rules), but their name resolution is now
            // scoped â€” a shadowed inner `int i` resolves to its
            // own variable, distinct from any outer `i`.
            ctx.scope_stack.push(HashMap::new());
            let mut walk_result = Ok(());
            for s in &b.stmts {
                if let Err(e) = lower_stmt(ctx, s, main_ctx) {
                    walk_result = Err(e);
                    break;
                }
                if ctx.b.selected_block().is_none() {
                    break;
                }
            }
            ctx.scope_stack.pop();
            walk_result
        },
        Stmt::If {
            cond, then, else_, ..
        } => {
            let cond_id = lower_expr(ctx, cond)?;
            let merge_label = ctx.b.id();
            let then_label = ctx.b.id();
            let else_label = if else_.is_some() {
                ctx.b.id()
            } else {
                merge_label
            };
            ctx.b
                .selection_merge(merge_label, SelectionControl::NONE)
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
            ctx.b
                .branch_conditional(cond_id, then_label, else_label, [])
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;

            // SPIR-V allows exactly one terminator per block. If
            // the then- or else-stmt already emitted its own
            // (Return / Discard), skip the unconditional branch
            // to `merge_label`; otherwise the block would carry
            // two terminators and naga's spv-in rejects on parse.
            let then_terminates = stmt_definitely_terminates(then);
            ctx.b
                .begin_block(Some(then_label))
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
            lower_scoped_stmt(ctx, then, main_ctx)?;
            if !then_terminates {
                ctx.b
                    .branch(merge_label)
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
            }

            let else_terminates = else_.as_deref().is_some_and(stmt_definitely_terminates);
            if let Some(else_stmt) = else_ {
                ctx.b
                    .begin_block(Some(else_label))
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
                lower_scoped_stmt(ctx, else_stmt, main_ctx)?;
                if !else_terminates {
                    ctx.b
                        .branch(merge_label)
                        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
                }
            }

            ctx.b
                .begin_block(Some(merge_label))
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
            if then_terminates && else_terminates {
                ctx.b
                    .unreachable()
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
            }
            Ok(())
        },
        Stmt::For {
            init,
            cond,
            step,
            body,
            ..
        } => {
            // For-init introduces a new lexical scope: the loop
            // variable is visible in cond / step / body but not
            // outside the loop. Two nested loops can each declare
            // `int i` without aliasing.
            ctx.scope_stack.push(HashMap::new());
            let result = (|| -> Result<(), LoweringError> {
                match init {
                    ForInit::Decl(d) => lower_local_decl(ctx, d)?,
                    ForInit::DeclList(declarations) => {
                        declarations
                            .iter()
                            .try_for_each(|d| lower_local_decl(ctx, d))?;
                    },
                    ForInit::Expr(e) => {
                        let _ = lower_expr(ctx, e)?;
                    },
                    ForInit::Empty => {},
                }
                emit_loop_cfg(ctx, cond.as_ref(), step.as_ref(), body, main_ctx)
            })();
            ctx.scope_stack.pop();
            result
        },
        Stmt::While { cond, body, .. } => emit_loop_cfg(ctx, Some(cond), None, body, main_ctx),
        Stmt::Do { body, cond, .. } => emit_do_while_cfg(ctx, body, cond, main_ctx),
        Stmt::Switch {
            discriminant, body, ..
        } => emit_switch_cfg(ctx, discriminant, body, main_ctx),
        _ => Err(LoweringError::UnsupportedShape {
            what: "stmt shape not lowered".into(),
        }),
    }
}

/// Emit the SPIR-V CFG for a `switch` statement. The body's
/// stmts are scanned and split into per-case segments at each
/// `Stmt::Case` / `Stmt::Default` label. Each segment becomes a
/// block; segments that don't end in a terminator fall through
/// to the next segment's block (matching ESSL semantics).
///
/// First-pass restriction: case values must be `IntLit`s (the
/// validator's R10 already enforces this).
fn emit_switch_cfg(
    ctx: &mut Ctx,
    discriminant: &Expr,
    body: &crate::ast::Block,
    main_ctx: Option<&MainCtx>,
) -> Result<(), LoweringError> {
    let disc_id = lower_expr(ctx, discriminant)?;

    // Segment the body stmts into [(label_value, label, stmts)]
    // groups at each Case / Default. `label_value == None` is the
    // default segment.
    struct Segment<'a> {
        value: Option<i64>,
        label: Word,
        stmts: Vec<&'a Stmt>,
    }
    let mut segments: Vec<Segment> = Vec::new();
    for stmt in &body.stmts {
        match stmt {
            Stmt::Case { value, .. } => {
                let v = match value {
                    Expr::IntLit { value, .. } => *value,
                    _ => {
                        return Err(LoweringError::UnsupportedShape {
                            what: "switch case value must be a literal integer".into(),
                        });
                    },
                };
                segments.push(Segment {
                    value: Some(v),
                    label: ctx.b.id(),
                    stmts: Vec::new(),
                });
            },
            Stmt::Default { .. } => {
                segments.push(Segment {
                    value: None,
                    label: ctx.b.id(),
                    stmts: Vec::new(),
                });
            },
            other => {
                if let Some(seg) = segments.last_mut() {
                    seg.stmts.push(other);
                }
            },
        }
    }

    let merge_label = ctx.b.id();
    let default_label = segments
        .iter()
        .find(|s| s.value.is_none())
        .map(|s| s.label)
        .unwrap_or(merge_label);
    let case_pairs: Vec<(Operand, Word)> = segments
        .iter()
        .filter_map(|s| s.value.map(|v| (Operand::LiteralBit32(v as u32), s.label)))
        .collect();

    ctx.b
        .selection_merge(merge_label, SelectionControl::NONE)
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    ctx.b
        .switch(disc_id, default_label, case_pairs)
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;

    // A switch only adds a break target â€” `continue;` falls
    // through to whatever loop (if any) encloses the switch.
    ctx.break_targets.push(merge_label);
    let mut result = Ok(());
    for (idx, seg) in segments.iter().enumerate() {
        if let Err(e) = ctx.b.begin_block(Some(seg.label)) {
            result = Err(LoweringError::SpirvBuild(format!("{e:?}")));
            break;
        }
        let mut terminated = false;
        for stmt in &seg.stmts {
            if let Err(e) = lower_stmt(ctx, stmt, main_ctx) {
                result = Err(e);
                break;
            }
            if stmt_definitely_terminates(stmt) {
                terminated = true;
            }
        }
        if result.is_err() {
            break;
        }
        if !terminated {
            // Fall through to the next segment's block, or to
            // the merge if this was the last segment.
            let next = segments
                .get(idx + 1)
                .map(|s| s.label)
                .unwrap_or(merge_label);
            if let Err(e) = ctx.b.branch(next) {
                result = Err(LoweringError::SpirvBuild(format!("{e:?}")));
                break;
            }
        }
    }
    ctx.break_targets.pop();
    result?;

    ctx.b
        .begin_block(Some(merge_label))
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    Ok(())
}

/// Emit the SPIR-V CFG for a `do { body } while (cond);` loop.
/// Differs from `for`/`while` in that the body always runs at
/// least once and the condition is evaluated at the continue
/// block (after each iteration of the body) rather than the
/// header. The loop header is a structural-only block that
/// unconditionally branches into the body so naga's structured-
/// flow recognition keeps working.
fn emit_do_while_cfg(
    ctx: &mut Ctx,
    body: &Stmt,
    cond: &Expr,
    main_ctx: Option<&MainCtx>,
) -> Result<(), LoweringError> {
    let header = ctx.b.id();
    let body_label = ctx.b.id();
    let cont = ctx.b.id();
    let merge = ctx.b.id();

    ctx.b
        .branch(header)
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;

    ctx.b
        .begin_block(Some(header))
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    ctx.b
        .loop_merge(merge, cont, LoopControl::NONE, [])
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    ctx.b
        .branch(body_label)
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;

    let body_terminates = stmt_definitely_terminates(body);
    ctx.break_targets.push(merge);
    ctx.continue_targets.push(cont);
    ctx.b
        .begin_block(Some(body_label))
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    let body_result = lower_scoped_stmt(ctx, body, main_ctx);
    ctx.break_targets.pop();
    ctx.continue_targets.pop();
    body_result?;
    if !body_terminates {
        ctx.b
            .branch(cont)
            .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    }

    ctx.b
        .begin_block(Some(cont))
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    let cond_id = lower_expr(ctx, cond)?;
    ctx.b
        .branch_conditional(cond_id, header, merge, [])
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;

    ctx.b
        .begin_block(Some(merge))
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    Ok(())
}

/// Emit the SPIR-V CFG for a `for` or `while` loop body. Init has
/// already been emitted in the predecessor block. The CFG shape is
/// the SPIR-V canonical four-block loop: header â†’ body â†’ continue
/// â†’ header, with `merge` as the exit target.
fn emit_loop_cfg(
    ctx: &mut Ctx,
    cond: Option<&Expr>,
    step: Option<&Expr>,
    body: &Stmt,
    main_ctx: Option<&MainCtx>,
) -> Result<(), LoweringError> {
    let header = ctx.b.id();
    let body_label = ctx.b.id();
    let cont = ctx.b.id();
    let merge = ctx.b.id();

    // Predecessor (current block) â†’ header.
    ctx.b
        .branch(header)
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;

    // The loop header remains structural: OpLoopMerge must immediately
    // precede the branch. A condition can emit its own nested selection.
    ctx.b
        .begin_block(Some(header))
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    ctx.b
        .loop_merge(merge, cont, LoopControl::NONE, [])
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    match cond {
        Some(c) => {
            let condition = ctx.b.id();
            ctx.b
                .branch(condition)
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
            ctx.b
                .begin_block(Some(condition))
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
            let cond_id = lower_expr(ctx, c)?;
            ctx.b
                .branch_conditional(cond_id, body_label, merge, [])
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
        },
        None => {
            ctx.b
                .branch(body_label)
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
        },
    }

    // Body: lower the body stmt, then jump to the continue block.
    // Push the (break -> merge, continue -> cont) labels so any
    // `break;` / `continue;` inside the body resolves to these.
    let body_terminates = stmt_definitely_terminates(body);
    ctx.break_targets.push(merge);
    ctx.continue_targets.push(cont);
    ctx.b
        .begin_block(Some(body_label))
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    let body_result = lower_scoped_stmt(ctx, body, main_ctx);
    ctx.break_targets.pop();
    ctx.continue_targets.pop();
    body_result?;
    if !body_terminates {
        ctx.b
            .branch(cont)
            .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    }

    // Continue: emit the for-loop step (if any), then jump back
    // to the header.
    ctx.b
        .begin_block(Some(cont))
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    if let Some(s) = step {
        let _ = lower_expr(ctx, s)?;
    }
    ctx.b
        .branch(header)
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;

    // Merge: lowering continues here after the loop exits.
    ctx.b
        .begin_block(Some(merge))
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    Ok(())
}

/// Allocate one SPIR-V function ID per definition before emitting any
/// body. Checked calls may refer forward only through a visible prototype.
fn emit_user_functions(ctx: &mut Ctx, tu: &TranslationUnit) -> Result<(), LoweringError> {
    let mut prototypes: Vec<(&FunctionDef, FnPrototype)> = Vec::new();
    for d in &tu.decls {
        let ExternalDecl::Function(f) = d else {
            continue;
        };
        if f.name == "main" {
            continue;
        }
        let proto = build_user_fn_prototype(ctx, f)?;
        let arguments = f
            .params
            .iter()
            .zip(&proto.param_types_spv)
            .zip(&proto.parameter_pointers)
            .map(|((param, &value_type), &pointer_type)| UserFnArgument {
                value_type,
                pointer_type,
                direction: param.direction,
                array_length: ctx.functions.param_lengths.get(&param.span).copied(),
            })
            .collect();
        ctx.user_fns.insert(
            f.name_span,
            UserFnBinding {
                func_id: proto.func_id,
                arguments,
                result: proto.return_kind,
            },
        );
        prototypes.push((f, proto));
    }
    for (f, proto) in prototypes {
        emit_user_function_body(ctx, f, &proto)?;
    }
    Ok(())
}

/// Pre-validated, pre-allocated state for a user function. Phase 1
/// of [`emit_user_functions`] builds these; phase 2 emits the
/// matching body using `func_id` so forward calls resolve.
struct FnPrototype {
    func_id: Word,
    fn_type: Word,
    return_ty: Word,
    return_kind: TypeKind,
    parameter_pointers: Vec<Word>,
    param_types_spv: Vec<Word>,
    arguments_abi: Vec<Word>,
}

fn build_user_fn_prototype(ctx: &mut Ctx, f: &FunctionDef) -> Result<FnPrototype, LoweringError> {
    let return_kind = f.return_ty.kind;
    let return_ty = if return_kind == TypeKind::Void {
        ctx.type_void
    } else {
        spv_type_for_kind(ctx, return_kind).ok_or_else(|| LoweringError::UnsupportedShape {
            what: format!(
                "function `{}` return type {return_kind:?} is not lowered",
                f.name
            ),
        })?
    };
    let mut param_types_spv: Vec<Word> = Vec::new();
    let mut parameter_pointers = Vec::new();
    let mut arguments_abi = Vec::new();
    for p in &f.params {
        let pt =
            spv_type_for_kind(ctx, p.ty.kind).ok_or_else(|| LoweringError::UnsupportedShape {
                what: format!(
                    "function `{}` parameter `{}` type {:?} is not lowered",
                    f.name, p.name, p.ty.kind,
                ),
            })?;
        let (pt, pointer) = if let Some(&length) = ctx.functions.param_lengths.get(&p.span) {
            let array = logical_array_type(ctx, pt, length);
            (
                array,
                ctx.b.type_pointer(None, StorageClass::Function, array),
            )
        } else {
            (pt, function_ptr_for(ctx, p.ty.kind)?)
        };
        param_types_spv.push(pt);
        parameter_pointers.push(pointer);
        arguments_abi.push(if p.direction.writes() { pointer } else { pt });
    }
    let fn_type = ctx.b.type_function(return_ty, arguments_abi.clone());
    let func_id = ctx.b.id();
    Ok(FnPrototype {
        func_id,
        fn_type,
        return_ty,
        return_kind,
        parameter_pointers,
        param_types_spv,
        arguments_abi,
    })
}

fn emit_user_function_body(
    ctx: &mut Ctx,
    f: &FunctionDef,
    proto: &FnPrototype,
) -> Result<(), LoweringError> {
    ctx.b
        .begin_function(
            proto.return_ty,
            Some(proto.func_id),
            FunctionControl::NONE,
            proto.fn_type,
        )
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;

    let build_error = |error| LoweringError::SpirvBuild(format!("{error:?}"));
    let mut arguments = Vec::with_capacity(f.params.len());
    for &ty in &proto.arguments_abi {
        arguments.push(ctx.b.function_parameter(ty).map_err(build_error)?);
    }

    ctx.b.begin_block(None).map_err(build_error)?;

    let saved_params = std::mem::take(&mut ctx.fn_params);
    let saved_locals = std::mem::take(&mut ctx.locals);
    let saved_scopes = std::mem::replace(&mut ctx.scope_stack, vec![HashMap::new()]);
    let body_result = lower_user_body(ctx, f, proto, &arguments);
    ctx.fn_params = saved_params;
    ctx.locals = saved_locals;
    ctx.scope_stack = saved_scopes;
    body_result?;

    ctx.b
        .end_function()
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    Ok(())
}

/// Walk a user function's body statements via `lower_stmt`. Adds
/// the implicit `OpReturn` terminator for void functions whose
/// body did not explicitly return.
fn lower_user_body(
    ctx: &mut Ctx,
    f: &FunctionDef,
    proto: &FnPrototype,
    arguments: &[Word],
) -> Result<(), LoweringError> {
    // Only private caller scratch is passed as a pointer. The mutable
    // input-only form still uses an independent callee-local copy.
    let mut initializers = Vec::new();
    for (((param, &argument), &pointee_type), &pointer) in f
        .params
        .iter()
        .zip(arguments)
        .zip(&proto.param_types_spv)
        .zip(&proto.parameter_pointers)
    {
        if param.name.is_empty() {
            continue;
        }
        let array_length = ctx.functions.param_lengths.get(&param.span).copied();
        if param.is_const && array_length.is_none() {
            ctx.fn_params.insert(param.name.clone(), argument);
            continue;
        }
        let kind = param.ty.kind;
        let var = if param.direction.writes() {
            argument
        } else {
            let var = ctx.b.variable(pointer, None, StorageClass::Function, None);
            initializers.push((var, argument));
            var
        };
        ctx.locals.insert(
            param.span,
            VariableBinding {
                var,
                pointee_type,
                kind,
                array_length,
                storage: StorageClass::Function,
            },
        );
        ctx.scope_stack[0].insert(param.name.clone(), param.span);
    }
    // SPIR-V requires every local variable declaration ahead of stores.
    pre_allocate_locals(ctx, &f.body.stmts)?;
    for (var, argument) in initializers {
        ctx.b
            .store(var, argument, None, [])
            .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    }
    for s in &f.body.stmts {
        lower_stmt(ctx, s, None)?;
        if ctx.b.selected_block().is_none() {
            break;
        }
    }
    if ctx.b.selected_block().is_some() {
        let return_kind = proto.return_kind;
        if return_kind == TypeKind::Void {
            ctx.b
                .ret()
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
        } else {
            return Err(LoweringError::UnsupportedShape {
                what: format!(
                    "function `{}` returns {return_kind:?} but body has no terminating return",
                    f.name
                ),
            });
        }
    }
    Ok(())
}

/// True when `s` is guaranteed to leave its block via a SPIR-V
/// terminator. Used by the `If` arm and loop bodies to decide
/// whether to emit a trailing branch (which would otherwise
/// double-terminate the block).
///
/// Counts as terminating: `return`, `discard` (OpKill),
/// `break` and `continue` (each emits an OpBranch), and a Block
/// whose last stmt terminates, and an If whose then- and
/// else-branches both terminate.
fn stmt_definitely_terminates(s: &Stmt) -> bool {
    match s {
        Stmt::Return { .. } | Stmt::Discard { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => {
            true
        },
        Stmt::Block(b) => b.stmts.last().is_some_and(stmt_definitely_terminates),
        Stmt::If {
            then,
            else_: Some(else_),
            ..
        } => stmt_definitely_terminates(then) && stmt_definitely_terminates(else_),
        _ => false,
    }
}

fn register_inputs(
    b: &mut Builder,
    tu: &TranslationUnit,
    stage: ShaderStage,
    types: StageTypes,
    plan: Option<&crate::reflect::LinkedProgramPlan>,
    reflection: &crate::reflect::ProgramReflection,
    array_types: &mut HashMap<(Word, u32), Word>,
) -> Result<HashMap<String, InputBinding>, LoweringError> {
    let mut inputs = HashMap::new();
    for d in &tu.decls {
        let ExternalDecl::Global(g) = d else { continue };
        // Per-stage input filter:
        //   Vertex stage: `attribute` (ESSL 1.00) + `in` (ESSL 3.00)
        //   Fragment stage: `varying` (ESSL 1.00) + `in` (ESSL 3.00)
        let Some(binding) = reflection
            .inputs
            .iter()
            .find(|binding| binding.name == g.name)
        else {
            continue;
        };
        // Matrix inputs are column-split: a `mat_n` is emitted as
        // N separate vec_n Input variables at sequential
        // Locations. The Ident-lookup site loads each column and
        // composite-constructs the matrix.
        let kind = g.ty.kind;
        let Some((column_type, column_count)) = types.location_type(kind) else {
            continue;
        };
        let linked_varying = plan.and_then(|plan| plan.varyings.iter().find(|v| v.name == g.name));
        let base_location = if stage == ShaderStage::Vertex {
            binding.location
        } else {
            linked_varying.map_or(binding.location, |varying| varying.location)
        };
        // An unread fragment input need not have a matching vertex output.
        // An uncalled function may still mention it in emitted code, so keep
        // a private value without exposing an unlinked stage input.
        let storage =
            if stage == ShaderStage::Fragment && plan.is_some() && linked_varying.is_none() {
                StorageClass::Private
            } else {
                StorageClass::Input
            };
        let ptr_ty = b.type_pointer(None, storage, column_type);
        let count = stage_io::location_count(binding.array_length, column_count)?;
        let mut vars = Vec::with_capacity(count as usize);
        for column in 0..count {
            let var = b.variable(ptr_ty, None, storage, None);
            if storage == StorageClass::Input {
                b.decorate(
                    var,
                    Decoration::Location,
                    [Operand::LiteralBit32(base_location + column)],
                );
                stage_io::interpolation(b, var, g);
            }
            vars.push(var);
        }
        let array = binding.array_length.map(|length| {
            stage_io::private_array(b, types, array_types, kind, column_type, length)
        });
        inputs.insert(
            g.name.clone(),
            InputBinding {
                vars,
                array,
                pointee_type: column_type,
                kind,
                storage,
            },
        );
    }
    Ok(inputs)
}

/// Best-effort AST-side classification of an expression's lowered
/// type, using the typecheck pass's span->type map when present and
/// falling back to AST inspection.
fn classify_arg_kind(ctx: &Ctx, e: &Expr) -> Option<TypeKind> {
    if let Some(ty) = ctx.types.get(&e.span()).copied() {
        return Some(ty);
    }
    match e {
        Expr::FloatLit { .. } | Expr::IntLit { .. } => Some(TypeKind::Float),
        Expr::Ident { name, .. } => ctx
            .inputs
            .get(name)
            .map(|b| b.kind)
            .or_else(|| ctx.uniforms.get(name).map(|u| u.kind)),
        Expr::Call { callee, .. } => match callee.as_str() {
            "vec2" => Some(TypeKind::Vec2),
            "vec3" => Some(TypeKind::Vec3),
            "vec4" => Some(TypeKind::Vec4),
            _ => None,
        },
        _ => None,
    }
}

/// GLSL.std.450 instruction-set numbers for ESSL Â§8 built-ins that
/// the lowering supports today. Coverage skips textures (samplers
/// not yet plumbed) and matrix built-ins (matrixCompMult etc.);
/// `dot` is the one ESSL Â§8 built-in that maps to a core SPIR-V
/// opcode (OpDot) rather than a GLSL.std.450 extended instruction,
/// so it is dispatched separately in `lower_expr`.
fn builtin_glsl450_opcode(name: &str) -> Option<u32> {
    Some(match name {
        // Â§8.1 Angle and trigonometry.
        "radians" => 11,
        "degrees" => 12,
        "sin" => 13,
        "cos" => 14,
        "tan" => 15,
        "asin" => 16,
        "acos" => 17,
        "atan" => 18,
        // Â§8.2 Exponential.
        "pow" => 26,
        "exp" => 27,
        "log" => 28,
        "exp2" => 29,
        "log2" => 30,
        "sqrt" => 31,
        "inversesqrt" => 32,
        // Â§8.3 Common.
        "abs" => 4,
        "sign" => 6,
        "floor" => 8,
        "ceil" => 9,
        "fract" => 10,
        // `mod` deliberately omitted: naga's spv-in rejects
        // GLSL.std.450 FMod (35) with `UnsupportedExtInst(35)`.
        // Future widening: inline as `x - y * floor(x/y)`.
        "min" => 37,
        "max" => 40,
        "clamp" => 43,
        "mix" => 46,
        "step" => 48,
        "smoothstep" => 49,
        // Â§8.4 Geometric (length / distance return scalar â€” that
        // shape is handled by the call's typecheck result kind).
        "length" => 66,
        "distance" => 67,
        "cross" => 68,
        "normalize" => 69,
        "faceforward" => 70,
        "reflect" => 71,
        "refract" => 72,
        _ => return None,
    })
}

/// For ESSL built-ins with mixed scalar / vector overloads
/// (clamp / mix / step / smoothstep / min / max), returns true if
/// the argument at `arg_idx` is one of the positions where ESSL
/// permits a scalar arg that broadcasts to the result type. The
/// lowering then splats a scalar arg into a vector before passing
/// it to GLSL.std.450 FClamp / FMix / Step / etc., which require
/// homogeneous operands.
///
/// Positions for the splat-eligible built-ins are taken from the
/// ESSL 1.00 Â§8.3 registry:
/// - clamp(T, T, T)      and clamp(T, float, float)
/// - mix(T, T, T)        and mix(T, T, float)
/// - step(T, T)          and step(float, T)
/// - smoothstep(T,T,T)   and smoothstep(float, float, T)
/// - min / max(T, T)     and min / max(T, float)
///
/// `refract(T, T, float)` is NOT splat-eligible at position 2; its
/// trailing float (eta) is genuinely scalar.
fn should_splat_scalar_for_builtin(name: &str, arg_idx: usize) -> bool {
    match name {
        "clamp" => arg_idx == 1 || arg_idx == 2,
        "mix" => arg_idx == 2,
        "step" => arg_idx == 0,
        "smoothstep" => arg_idx == 0 || arg_idx == 1,
        "min" | "max" => arg_idx == 1,
        _ => false,
    }
}

/// Emit scalar or vector arithmetic for both expressions and compound
/// assignments. ESSL broadcasts a scalar of the same element type.
fn emit_binary_on_values(
    ctx: &mut Ctx,
    op: BinOp,
    lhs_id: Word,
    lhs_kind: TypeKind,
    rhs_id: Word,
    rhs_kind: TypeKind,
    result_ty: Word,
) -> Result<Word, LoweringError> {
    if integers::width(lhs_kind).is_some() && integers::width(rhs_kind).is_some() {
        return integers::emit(ctx, op, (lhs_kind, lhs_id), (rhs_kind, rhs_id), result_ty);
    }
    let invalid = || LoweringError::UnsupportedShape {
        what: format!("binary `{op:?}` on {lhs_kind:?} and {rhs_kind:?} is not lowered"),
    };
    let emit_error = |error| LoweringError::SpirvBuild(format!("{error:?}"));
    let vector_and_scalar = match (lhs_kind, rhs_kind) {
        (TypeKind::Float, kind) if is_float_vector(kind) => Some((rhs_id, lhs_id, kind)),
        (kind, TypeKind::Float) if is_float_vector(kind) => Some((lhs_id, rhs_id, kind)),
        _ => None,
    };
    let (lhs, rhs) = if let Some((vector, scalar, kind)) = vector_and_scalar {
        if op == BinOp::Mul {
            // SPIR-V provides multiplication's vector-scalar fast path.
            return ctx
                .b
                .vector_times_scalar(result_ty, None, vector, scalar)
                .map_err(emit_error);
        }
        let broadcast = splat_scalar_to_vector(ctx, scalar, kind)?;
        // Preserve order for subtraction and division.
        if lhs_kind == TypeKind::Float {
            (broadcast, vector)
        } else {
            (vector, broadcast)
        }
    } else if lhs_kind == rhs_kind && (lhs_kind == TypeKind::Float || is_float_vector(lhs_kind)) {
        (lhs_id, rhs_id)
    } else {
        return Err(invalid());
    };
    let result = match op {
        BinOp::Add => ctx.b.f_add(result_ty, None, lhs, rhs),
        BinOp::Sub => ctx.b.f_sub(result_ty, None, lhs, rhs),
        BinOp::Mul => ctx.b.f_mul(result_ty, None, lhs, rhs),
        BinOp::Div => ctx.b.f_div(result_ty, None, lhs, rhs),
        _ => return Err(invalid()),
    };
    result.map_err(emit_error)
}

fn is_float_vector(kind: TypeKind) -> bool {
    matches!(kind, TypeKind::Vec2 | TypeKind::Vec3 | TypeKind::Vec4)
}

/// Lower a struct field read: `s.x` (or nested `s.inner.x`).
/// Emits `OpAccessChain` to the leaf member then `OpLoad`.
fn lower_struct_field_read(
    ctx: &mut Ctx,
    base: &Expr,
    field: &str,
    struct_idx: u32,
) -> Result<Word, LoweringError> {
    let structure = ctx.struct_types[struct_idx as usize].as_ref().ok_or_else(|| LoweringError::UnsupportedShape { what: "opaque structure value".into() })?;
    let &(index, _) =
        structure
            .fields
            .get(field)
            .ok_or_else(|| LoweringError::UnsupportedShape {
                what: format!("unknown field `{field}`"),
            })?;
    let leaf_ty = structure.field_value_types[index as usize];
    let value = lower_expr(ctx, base)?;
    ctx.b
        .composite_extract(leaf_ty, None, value, [index])
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))
}

/// Resolve an assignment LHS to its `OpVariable`, ESSL value
/// type, and SPIR-V storage class. Used by the write-side
/// swizzle path to locate the variable so an `OpAccessChain` can
/// be built into one of its components.
struct LhsTarget {
    var: Word,
    kind: TypeKind,
    storage: StorageClass,
}

fn resolve_lhs_target(ctx: &Ctx, name: &str, main_ctx: Option<&MainCtx>) -> Option<LhsTarget> {
    if let Some(variable) = lookup_writable_variable(ctx, name) {
        return Some(LhsTarget {
            var: variable.var,
            kind: variable.kind,
            storage: variable.storage,
        });
    }
    if ctx.fn_params.contains_key(name) {
        return None;
    }
    if let Some(out) = ctx.outputs.get(name) {
        // LHS-swizzle on matrix outputs would need per-column
        // OpAccessChain plumbing; not yet supported. Fall back to
        // the single-var path only for non-matrix outputs.
        if out.array.is_none() && out.vars.len() == 1 {
            return Some(LhsTarget {
                var: out.vars[0],
                kind: out.kind,
                storage: out.storage,
            });
        }
    }
    if let Some(mc) = main_ctx {
        if let Some((pname, pvar)) = mc.primary {
            if name == pname {
                return Some(LhsTarget {
                    var: pvar,
                    kind: TypeKind::Vec4,
                    storage: StorageClass::Output,
                });
            }
        }
    }
    None
}

/// Lower ESSL Â§8.6 vector relational built-ins. Two-arg
/// comparison ops emit an ordered-float compare with a `bvec`
/// result; `any` / `all` reduce a `bvec` to a `bool`; `not`
/// negates a `bvec` component-wise.
fn lower_vector_relational(
    ctx: &mut Ctx,
    callee: &str,
    args: &[Expr],
    call_span: Span,
) -> Result<Word, LoweringError> {
    let result_kind =
        ctx.types
            .get(&call_span)
            .copied()
            .ok_or_else(|| LoweringError::UnsupportedShape {
                what: format!("Â§8.6 `{callee}` has no typecheck result"),
            })?;
    let result_ty =
        spv_type_for_kind(ctx, result_kind).ok_or_else(|| LoweringError::UnsupportedShape {
            what: format!("Â§8.6 `{callee}` returns {result_kind:?} which is not lowered"),
        })?;
    match callee {
        "lessThan" | "lessThanEqual" | "greaterThan" | "greaterThanEqual" | "equal"
        | "notEqual" => {
            if args.len() != 2 {
                return Err(LoweringError::UnsupportedShape {
                    what: format!("Â§8.6 `{callee}` expects 2 args, got {}", args.len()),
                });
            }
            let arg_kind = classify_arg_kind(ctx, &args[0]).ok_or_else(|| {
                LoweringError::UnsupportedShape {
                    what: format!("Â§8.6 `{callee}` could not classify first arg"),
                }
            })?;
            let lhs = lower_expr(ctx, &args[0])?;
            let rhs = lower_expr(ctx, &args[1])?;
            // ivec inputs use the signed-integer compare ops; vec
            // inputs use the ordered-float ops.
            let is_int_vec = matches!(
                arg_kind,
                TypeKind::Ivec2 | TypeKind::Ivec3 | TypeKind::Ivec4
            );
            // Boolean vectors support equality only, with one result per lane.
            let boolean = matches!(
                arg_kind,
                TypeKind::Bvec2 | TypeKind::Bvec3 | TypeKind::Bvec4
            );
            let r = match (callee, is_int_vec) {
                ("equal", _) if boolean => ctx.b.logical_equal(result_ty, None, lhs, rhs),
                ("notEqual", _) if boolean => ctx.b.logical_not_equal(result_ty, None, lhs, rhs),
                ("lessThan", false) => ctx.b.f_ord_less_than(result_ty, None, lhs, rhs),
                ("lessThan", true) => ctx.b.s_less_than(result_ty, None, lhs, rhs),
                ("lessThanEqual", false) => ctx.b.f_ord_less_than_equal(result_ty, None, lhs, rhs),
                ("lessThanEqual", true) => ctx.b.s_less_than_equal(result_ty, None, lhs, rhs),
                ("greaterThan", false) => ctx.b.f_ord_greater_than(result_ty, None, lhs, rhs),
                ("greaterThan", true) => ctx.b.s_greater_than(result_ty, None, lhs, rhs),
                ("greaterThanEqual", false) => {
                    ctx.b.f_ord_greater_than_equal(result_ty, None, lhs, rhs)
                },
                ("greaterThanEqual", true) => ctx.b.s_greater_than_equal(result_ty, None, lhs, rhs),
                ("equal", false) => ctx.b.f_ord_equal(result_ty, None, lhs, rhs),
                ("equal", true) => ctx.b.i_equal(result_ty, None, lhs, rhs),
                ("notEqual", false) => ctx.b.f_ord_not_equal(result_ty, None, lhs, rhs),
                ("notEqual", true) => ctx.b.i_not_equal(result_ty, None, lhs, rhs),
                _ => unreachable!(),
            };
            r.map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))
        },
        "any" | "all" => {
            if args.len() != 1 {
                return Err(LoweringError::UnsupportedShape {
                    what: format!("Â§8.6 `{callee}` expects 1 arg, got {}", args.len()),
                });
            }
            let v = lower_expr(ctx, &args[0])?;
            let r = if callee == "any" {
                ctx.b.any(result_ty, None, v)
            } else {
                ctx.b.all(result_ty, None, v)
            };
            r.map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))
        },
        "not" => {
            if args.len() != 1 {
                return Err(LoweringError::UnsupportedShape {
                    what: format!("`not` expects 1 arg, got {}", args.len()),
                });
            }
            let v = lower_expr(ctx, &args[0])?;
            ctx.b
                .logical_not(result_ty, None, v)
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))
        },
        _ => unreachable!(),
    }
}

/// Lower `outerProduct(c, r)` by hand: column j of the result
/// is `c * r[j]`, computed via `OpVectorTimesScalar`. Avoids
/// `OpOuterProduct` because naga's WGSL backend rejects it.
fn lower_outer_product_expansion(
    ctx: &mut Ctx,
    args: &[Expr],
    call_span: Span,
) -> Result<Word, LoweringError> {
    let c = lower_expr(ctx, &args[0])?;
    let r = lower_expr(ctx, &args[1])?;
    let result_kind =
        ctx.types
            .get(&call_span)
            .copied()
            .ok_or_else(|| LoweringError::UnsupportedShape {
                what: "outerProduct has no typecheck result".into(),
            })?;
    let (n, rows) =
        result_kind
            .matrix_dimensions()
            .ok_or_else(|| LoweringError::UnsupportedShape {
                what: format!("outerProduct result {result_kind:?} is not a matrix"),
            })?;
    let column_kind = TypeKind::float_vector(rows).expect("matrix column kind");
    let col_ty = spv_type_for_kind(ctx, column_kind).expect("matrix column");
    let mat_ty = spv_type_for_kind(ctx, result_kind).expect("matrix");
    let mut columns: Vec<Word> = Vec::with_capacity(n as usize);
    for j in 0..n {
        let r_j = ctx
            .b
            .composite_extract(ctx.type_float, None, r, [j])
            .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
        let col = ctx
            .b
            .vector_times_scalar(col_ty, None, c, r_j)
            .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
        columns.push(col);
    }
    ctx.b
        .composite_construct(mat_ty, None, columns)
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))
}

/// Lower `matrixCompMult(a, b)` as a column-by-column
/// element-wise multiply: extract each column from both
/// matrices, `OpFMul` them, then `OpCompositeConstruct` the
/// result matrix. SPIR-V does not have a single opcode for
/// matrix component-wise multiplication; GLSL.std.450 has no
/// equivalent either.
fn lower_matrix_comp_mult(
    ctx: &mut Ctx,
    args: &[Expr],
    call_span: Span,
) -> Result<Word, LoweringError> {
    let a = lower_expr(ctx, &args[0])?;
    let b = lower_expr(ctx, &args[1])?;
    let result_kind =
        ctx.types
            .get(&call_span)
            .copied()
            .ok_or_else(|| LoweringError::UnsupportedShape {
                what: "matrixCompMult has no typecheck result".into(),
            })?;
    let (n, rows) =
        result_kind
            .matrix_dimensions()
            .ok_or_else(|| LoweringError::UnsupportedShape {
                what: format!("matrixCompMult result {result_kind:?} is not a matrix"),
            })?;
    let column_kind = TypeKind::float_vector(rows).expect("matrix column kind");
    let col_ty = spv_type_for_kind(ctx, column_kind).expect("matrix column");
    let mat_ty = spv_type_for_kind(ctx, result_kind).expect("matrix");
    let mut columns: Vec<Word> = Vec::with_capacity(n as usize);
    for i in 0..n {
        let a_col = ctx
            .b
            .composite_extract(col_ty, None, a, [i])
            .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
        let b_col = ctx
            .b
            .composite_extract(col_ty, None, b, [i])
            .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
        let prod = ctx
            .b
            .f_mul(col_ty, None, a_col, b_col)
            .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
        columns.push(prod);
    }
    ctx.b
        .composite_construct(mat_ty, None, columns)
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))
}

/// Inline ESSL `mod(x, y)` as `x - y * floor(x / y)`. The
/// GLSL.std.450 `FMod` opcode would be cleaner, but naga's
/// `spv-in` rejects it with `UnsupportedExtInst(35)`. The
/// expansion runs over float and vec_n; the `mod(vec_n, float)`
/// overload splats `y` to the vector width first.
fn lower_mod_expansion(
    ctx: &mut Ctx,
    args: &[Expr],
    call_span: Span,
) -> Result<Word, LoweringError> {
    if args.len() != 2 {
        return Err(LoweringError::UnsupportedShape {
            what: format!("`mod` expects 2 args, got {}", args.len()),
        });
    }
    let result_kind =
        ctx.types
            .get(&call_span)
            .copied()
            .ok_or_else(|| LoweringError::UnsupportedShape {
                what: "`mod` has no typecheck result kind".into(),
            })?;
    let result_ty =
        spv_type_for_kind(ctx, result_kind).ok_or_else(|| LoweringError::UnsupportedShape {
            what: format!("`mod` returns {result_kind:?} which is not lowered"),
        })?;
    let x = lower_expr(ctx, &args[0])?;
    let mut y = lower_expr(ctx, &args[1])?;
    // Splat scalar y to vector result.
    if matches!(
        result_kind,
        TypeKind::Vec2 | TypeKind::Vec3 | TypeKind::Vec4
    ) {
        if classify_arg_kind(ctx, &args[1]) == Some(TypeKind::Float) {
            y = splat_scalar_to_vector(ctx, y, result_kind)?;
        }
    }
    let div = ctx
        .b
        .f_div(result_ty, None, x, y)
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    let set_id = glsl_std_450_id(ctx);
    let floor = ctx
        .b
        .ext_inst(result_ty, None, set_id, 8, vec![Operand::IdRef(div)])
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    let prod = ctx
        .b
        .f_mul(result_ty, None, y, floor)
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    ctx.b
        .f_sub(result_ty, None, x, prod)
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))
}

/// Emit an `OpCompositeConstruct` that broadcasts `scalar_id` to
/// every component of `target_kind`. `target_kind` must be one of
/// Vec2 / Vec3 / Vec4; other kinds error.
fn splat_scalar_to_vector(
    ctx: &mut Ctx,
    scalar_id: Word,
    target_kind: TypeKind,
) -> Result<Word, LoweringError> {
    let (target_ty, count) = match target_kind {
        TypeKind::Vec2 => (ctx.type_vec2, 2usize),
        TypeKind::Vec3 => (ctx.type_vec3, 3),
        TypeKind::Vec4 => (ctx.type_vec4, 4),
        _ => {
            return Err(LoweringError::UnsupportedShape {
                what: format!("scalar splat target {target_kind:?} is not lowered"),
            });
        },
    };
    let constituents: Vec<Word> = std::iter::repeat(scalar_id).take(count).collect();
    ctx.b
        .composite_construct(target_ty, None, constituents)
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))
}

/// Lazily allocate the `GLSL.std.450` `OpExtInstImport` and cache
/// its id on `ctx`. The first built-in call that needs it pays the
/// allocation; subsequent calls reuse the cached id.
fn glsl_std_450_id(ctx: &mut Ctx) -> Word {
    if let Some(id) = ctx.glsl_std_450 {
        return id;
    }
    let id = ctx.b.ext_inst_import("GLSL.std.450");
    ctx.glsl_std_450 = Some(id);
    id
}

fn spv_type_for_kind(ctx: &Ctx, kind: TypeKind) -> Option<Word> {
    Some(match kind {
        TypeKind::Float => ctx.type_float,
        TypeKind::Int => ctx.type_int,
        TypeKind::Uint => ctx.uint_types[0],
        TypeKind::Bool => ctx.type_bool,
        TypeKind::Vec2 => ctx.type_vec2,
        TypeKind::Vec3 => ctx.type_vec3,
        TypeKind::Vec4 => ctx.type_vec4,
        TypeKind::Bvec2 => ctx.type_bvec2,
        TypeKind::Bvec3 => ctx.type_bvec3,
        TypeKind::Bvec4 => ctx.type_bvec4,
        TypeKind::Ivec2 => ctx.type_ivec2,
        TypeKind::Ivec3 => ctx.type_ivec3,
        TypeKind::Ivec4 => ctx.type_ivec4,
        TypeKind::Uvec2 => ctx.uint_types[1],
        TypeKind::Uvec3 => ctx.uint_types[2],
        TypeKind::Uvec4 => ctx.uint_types[3],
        TypeKind::Struct(idx) => {
            return ctx.struct_types.get(idx as usize).and_then(Option::as_ref).map(|s| s.type_id);
        },
        _ => {
            let (columns, rows) = kind.matrix_dimensions()?;
            ctx.matrix_types[columns as usize - 2][rows as usize - 2]
        },
    })
}

/// Get (or lazily allocate) the SPIR-V `OpTypePointer Function T`
/// id for `kind`. Used when emitting `OpVariable` for a local. Each
/// pointer type is allocated at most once per `Ctx`.
fn function_ptr_for(ctx: &mut Ctx, kind: TypeKind) -> Result<Word, LoweringError> {
    if let Some(&w) = ctx.function_ptr_types.get(&kind) {
        return Ok(w);
    }
    let value_ty = spv_type_for_kind(ctx, kind).ok_or_else(|| LoweringError::UnsupportedShape {
        what: format!("function-scope pointer to {kind:?} is not lowered"),
    })?;
    let ptr = ctx.b.type_pointer(None, StorageClass::Function, value_ty);
    ctx.function_ptr_types.insert(kind, ptr);
    Ok(ptr)
}

fn int_constant(ctx: &mut Ctx, value: i32) -> Word {
    if let Some(&w) = ctx.int_constants.get(&value) {
        return w;
    }
    let w = ctx.b.constant_bit32(ctx.type_int, value as u32);
    ctx.int_constants.insert(value, w);
    w
}

fn lower_expr(ctx: &mut Ctx, expr: &Expr) -> Result<Word, LoweringError> {
    if let Some(value) = named_uniforms::lower_access(ctx, expr)? {
        return Ok(value);
    }
    match expr {
        Expr::FloatLit { value, .. } => Ok(ctx
            .b
            .constant_bit32(ctx.type_float, (*value as f32).to_bits())),
        Expr::IntLit { value, span } => {
            // Choose the constant's type from the typecheck. ESSL
            // assigns Int to IntLit; the historical Float-promotion
            // hack misfired for loop counters and is now gated to
            // contexts that explicitly want Float (which we don't
            // produce today, but the branch leaves the door open).
            let kind = ctx.types.get(span).copied().unwrap_or(TypeKind::Int);
            match kind {
                TypeKind::Int => Ok(ctx.b.constant_bit32(ctx.type_int, *value as u32)),
                TypeKind::Float => Ok(ctx
                    .b
                    .constant_bit32(ctx.type_float, (*value as f32).to_bits())),
                _ => Err(LoweringError::UnsupportedShape {
                    what: format!("int literal in {kind:?} context is not lowered"),
                }),
            }
        },
        Expr::BoolLit { value, .. } => {
            let bool_ty = ctx.type_bool;
            Ok(if *value {
                ctx.b.constant_true(bool_ty)
            } else {
                ctx.b.constant_false(bool_ty)
            })
        },
        Expr::UintLit { value, .. } => Ok(ctx.b.constant_bit32(ctx.uint_types[0], *value)),
        Expr::Ident { name, .. } => {
            // Inner lexical scopes can shadow a function parameter.
            if let Some(variable) = lookup_writable_variable(ctx, name) {
                return ctx
                    .b
                    .load(variable.pointee_type, None, variable.var, None, [])
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
            }
            if let Some(&value) = ctx.fn_params.get(name) {
                return Ok(value);
            }
            if let Some(value) = ctx.builtin_constants.get(name) {
                return Ok(int_constant(ctx, value));
            }
            if name == crate::ast::DEPTH_RANGE {
                return fragment_window::depth_range(ctx);
            }
            if let Some(&constant) = ctx.global_constants.get(name) {
                return Ok(constant);
            }
            if let Some(binding) = ctx.inputs.get(name) {
                if let Some(array) = binding.array {
                    return ctx
                        .b
                        .load(array.pointee_type, None, array.var, None, [])
                        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
                }
                let pointee = binding.pointee_type;
                if binding.vars.len() == 1 {
                    let var = binding.vars[0];
                    let value = ctx
                        .b
                        .load(pointee, None, var, None, [])
                        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
                    return if name == crate::ast::FRAG_COORD {
                        fragment_window::gl_position(ctx, value)
                    } else if let Some(points) = ctx.points
                        && matches!(name.as_str(), "gl_VertexID" | "gl_InstanceID")
                    {
                        points.logical_id(ctx, name, value)
                    } else {
                        Ok(value)
                    };
                }
                // Matrix input: load each column, composite-
                // construct the matrix.
                let kind = binding.kind;
                let vars: Vec<Word> = binding.vars.clone();
                let mut columns: Vec<Word> = Vec::with_capacity(vars.len());
                for v in vars {
                    let col = ctx
                        .b
                        .load(pointee, None, v, None, [])
                        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
                    columns.push(col);
                }
                let result_ty = spv_type_for_kind(ctx, kind).ok_or_else(|| {
                    LoweringError::UnsupportedShape {
                        what: format!("input `{name}` of type {kind:?} has no SPIR-V matrix type"),
                    }
                })?;
                return ctx
                    .b
                    .composite_construct(result_ty, None, columns)
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
            }
            // Reading from a varying output in the vertex stage
            // is spec-legal (ESSL 1.00 / 3.00: vertex outputs
            // are mutable, not write-only). The compound-assign
            // path needs this to compose `v += rhs` as
            // `load(v); add; store`. For column-split matrix
            // outputs, the load assembles the matrix from its
            // column variables.
            if let Some(out) = ctx.outputs.get(name) {
                if out.vars.len() == 1 {
                    let kind = out.kind;
                    let ty = spv_type_for_kind(ctx, kind).ok_or_else(|| {
                        LoweringError::UnsupportedShape {
                            what: format!("output `{name}` type {kind:?} not lowered"),
                        }
                    })?;
                    let var = out.vars[0];
                    return ctx
                        .b
                        .load(ty, None, var, None, [])
                        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
                }
                let kind = out.kind;
                let column_kind =
                    kind.matrix_column()
                        .ok_or_else(|| LoweringError::UnsupportedShape {
                            what: format!(
                                "output {name} of kind {kind:?} cannot be read as a column-split"
                            ),
                        })?;
                let col_ty = spv_type_for_kind(ctx, column_kind).expect("vec kind");
                let vars: Vec<Word> = out.vars.clone();
                let mut columns: Vec<Word> = Vec::with_capacity(vars.len());
                for v in vars {
                    let col = ctx
                        .b
                        .load(col_ty, None, v, None, [])
                        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
                    columns.push(col);
                }
                let result_ty = spv_type_for_kind(ctx, kind).ok_or_else(|| {
                    LoweringError::UnsupportedShape {
                        what: format!("output `{name}` of type {kind:?} has no SPIR-V matrix type"),
                    }
                })?;
                return ctx
                    .b
                    .composite_construct(result_ty, None, columns)
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
            }
            if let Some(sampler) = ctx.samplers.get(name).copied() {
                return sampler.sampled_image(ctx);
            }
            if let Some(binding) = ctx.uniforms.get(name) {
                if binding.array.is_some() {
                    return Err(LoweringError::UnsupportedShape {
                        what: format!("uniform array `{name}` must be subscripted"),
                    });
                }
                let pointee = binding.pointee_type;
                let member_idx = binding.member_index as i32;
                let fields = Rc::clone(&binding.fields);
                let block_var = ctx.uniform_block_var.ok_or_else(|| {
                    LoweringError::SpirvBuild(
                        "uniform binding present without block variable".into(),
                    )
                })?;
                let idx_const = int_constant(ctx, member_idx);
                let ptr_ty = ctx.b.type_pointer(None, StorageClass::Uniform, pointee);
                let access = ctx
                    .b
                    .access_chain(ptr_ty, None, block_var, [idx_const])
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
                let kind = classify_arg_kind(ctx, expr).expect("typechecked uniform reference");
                return uniforms::load_value(ctx, kind, pointee, access, &fields);
            }
            Err(LoweringError::UnsupportedShape {
                what: format!(
                    "identifier `{name}` is not a registered input, uniform, or function parameter"
                ),
            })
        },
        Expr::Binary { op, lhs, rhs, span } => lower_binary(ctx, *op, lhs, rhs, *span),
        Expr::ArithmeticChain { first, steps, .. } => {
            let shape = |span| LoweringError::UnsupportedShape {
                what: format!("could not classify arithmetic at {span:?}"),
            };
            let mut kind = classify_arg_kind(ctx, first).ok_or_else(|| shape(first.span()))?;
            let mut value = lower_expr(ctx, first)?;
            for step in steps {
                let rhs_kind =
                    classify_arg_kind(ctx, &step.rhs).ok_or_else(|| shape(step.rhs.span()))?;
                let rhs = lower_expr(ctx, &step.rhs)?;
                let result = ctx
                    .types
                    .get(&step.span)
                    .copied()
                    .ok_or_else(|| shape(step.span))?;
                value = emit_typed_binary(ctx, step.op, (kind, value), (rhs_kind, rhs), result)?;
                kind = result;
            }
            Ok(value)
        },
        Expr::Sequence { operands, .. } => {
            let (last, preceding) = operands.split_last().expect("sequence operands");
            for operand in preceding {
                lower_expr(ctx, operand)?;
            }
            lower_expr(ctx, last)
        },
        Expr::Ternary {
            cond, then, else_, ..
        } => logic::lower_ternary(ctx, cond, then, else_),
        Expr::Call {
            callee, args, span, ..
        } => {
            if let Some(overload) = ctx
                .functions
                .calls
                .get(span)
                .and_then(|definition| ctx.user_fns.get(definition))
                .cloned()
            {
                return function_args::call(ctx, callee, &overload, args);
            }
            // ESSL Â§8 built-ins (sin/cos/dot/...) dispatch first.
            // Most map to GLSL.std.450 OpExtInst; `dot` is the one
            // that uses a core SPIR-V opcode (OpDot). User-defined
            // function calls go through OpFunctionCall next.
            // Constructor calls (vec2 / vec3 / vec4) fall through
            // to the composite-construct path below.
            if ctx.stage == ShaderStage::Fragment
                && ctx.translation.derivatives_available()
                && crate::ast::is_derivative(callee)
            {
                return fragment_window::derivative(ctx, callee, args, *span);
            }
            if geometric::needs_scalar_formula(callee)
                && args.first().and_then(|arg| classify_arg_kind(ctx, arg)) == Some(TypeKind::Float)
            {
                return geometric::lower_scalar(ctx, callee, args);
            }
            if callee == "dot" {
                if args.len() != 2 {
                    return Err(LoweringError::UnsupportedShape {
                        what: format!("`dot` expects 2 args, got {}", args.len()),
                    });
                }
                let a = lower_expr(ctx, &args[0])?;
                let b = lower_expr(ctx, &args[1])?;
                return ctx
                    .b
                    .dot(ctx.type_float, None, a, b)
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
            }
            if callee == "mod" {
                // naga's spv-in rejects GLSL.std.450 FMod (35). Inline
                // as `x - y * floor(x / y)`, splatting y to vector
                // width when the overload is `mod(vec_n, float)`.
                return lower_mod_expansion(ctx, args, *span);
            }
            // ESSL Â§8.5 matrix built-ins.
            if ctx.version >= 300 && callee == "transpose" && args.len() == 1 {
                let m = lower_expr(ctx, &args[0])?;
                let result_kind = ctx.types.get(span).copied().ok_or_else(|| {
                    LoweringError::UnsupportedShape {
                        what: "transpose has no typecheck result".into(),
                    }
                })?;
                let result_ty = spv_type_for_kind(ctx, result_kind).ok_or_else(|| {
                    LoweringError::UnsupportedShape {
                        what: format!("transpose returns {result_kind:?} which is not lowered"),
                    }
                })?;
                return ctx
                    .b
                    .transpose(result_ty, None, m)
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
            }
            if ctx.version >= 300 && callee == "outerProduct" && args.len() == 2 {
                // naga rejects OpOuterProduct's WGSL emit. Inline
                // as N columns where column j = c * r[j] (i.e.
                // OpVectorTimesScalar of the first vector by each
                // component of the second).
                return lower_outer_product_expansion(ctx, args, *span);
            }
            if ctx.version >= 300 && callee == "inverse" && args.len() == 1 {
                // GLSL.std.450 MatrixInverse (34).
                let m = lower_expr(ctx, &args[0])?;
                let result_kind = ctx.types.get(span).copied().ok_or_else(|| {
                    LoweringError::UnsupportedShape {
                        what: "inverse has no typecheck result".into(),
                    }
                })?;
                let result_ty = spv_type_for_kind(ctx, result_kind).ok_or_else(|| {
                    LoweringError::UnsupportedShape {
                        what: format!("inverse returns {result_kind:?} which is not lowered"),
                    }
                })?;
                let set_id = glsl_std_450_id(ctx);
                return ctx
                    .b
                    .ext_inst(result_ty, None, set_id, 34, [Operand::IdRef(m)])
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
            }
            if callee == "matrixCompMult" && args.len() == 2 {
                // No single SPIR-V opcode â€” component-wise mul
                // means OpFMul on each column, then
                // OpCompositeConstruct the result matrix.
                return lower_matrix_comp_mult(ctx, args, *span);
            }
            if let Some(sample) = texture::lower_call(ctx, callee, args) {
                return sample;
            }
            // ESSL Â§8.6 vector relational. lessThan / equal / etc.
            // map to ordered-float compares with a bvec result;
            // any / all reduce a bvec to a bool; not negates a bvec
            // component-wise.
            if matches!(
                callee.as_str(),
                "lessThan"
                    | "lessThanEqual"
                    | "greaterThan"
                    | "greaterThanEqual"
                    | "equal"
                    | "notEqual"
                    | "any"
                    | "all"
                    | "not"
            ) {
                return lower_vector_relational(ctx, callee, args, *span);
            }
            if let Some(mut opcode) = builtin_glsl450_opcode(callee) {
                // `atan(y, x)` (2-arg form) maps to GLSL.std.450
                // Atan2 (25), not the 1-arg Atan (18) the table
                // returns by name. Disambiguate by arity here.
                if callee == "atan" && args.len() == 2 {
                    opcode = 25;
                }
                let result_kind = ctx.types.get(span).copied().ok_or_else(|| {
                    LoweringError::UnsupportedShape {
                        what: format!("built-in `{callee}` has no typecheck result"),
                    }
                })?;
                let result_ty = spv_type_for_kind(ctx, result_kind).ok_or_else(|| {
                    LoweringError::UnsupportedShape {
                        what: format!(
                            "built-in `{callee}` returns {result_kind:?} which is not lowered"
                        ),
                    }
                })?;
                // Lower each arg, splatting scalars into the result
                // type when the built-in's signature admits scalar
                // broadcast at this position. GLSL.std.450
                // FClamp / FMix / Step / etc. require homogeneous
                // operands, so the ESSL `clamp(vec3, float, float)`
                // overload has to splat the bounds to vec3 first.
                let mut arg_ids = Vec::with_capacity(args.len());
                let result_is_vector = matches!(
                    result_kind,
                    TypeKind::Vec2 | TypeKind::Vec3 | TypeKind::Vec4
                );
                for (idx, a) in args.iter().enumerate() {
                    let mut id = lower_expr(ctx, a)?;
                    if result_is_vector && should_splat_scalar_for_builtin(callee, idx) {
                        let arg_kind = classify_arg_kind(ctx, a);
                        if arg_kind == Some(TypeKind::Float) {
                            id = splat_scalar_to_vector(ctx, id, result_kind)?;
                        }
                    }
                    arg_ids.push(id);
                }
                let set_id = glsl_std_450_id(ctx);
                let operands: Vec<Operand> = arg_ids.iter().map(|w| Operand::IdRef(*w)).collect();
                return ctx
                    .b
                    .ext_inst(result_ty, None, set_id, opcode, operands)
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
            }
            // Struct constructor `Foo(args)`. Each arg is
            // lowered in order and `OpCompositeConstruct`
            // packages them into the struct value. The
            // typechecker has already verified the arg types
            // against the declared field order.
            if let Some(&struct_idx) = ctx.struct_name_to_idx.get(callee.as_str()) {
                let type_id = ctx.struct_types[struct_idx as usize].as_ref().expect("registered constructor").type_id;
                let mut constituents: Vec<Word> = Vec::with_capacity(args.len());
                for a in args {
                    constituents.push(lower_expr(ctx, a)?);
                }
                return ctx
                    .b
                    .composite_construct(type_id, None, constituents)
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
            }
            if let Some((kind, shape)) = numeric_constructor(callee, ctx.version) {
                return constructors::lower_constructor(ctx, kind, shape, args);
            }
            Err(LoweringError::UnsupportedShape {
                what: format!("call `{callee}` is not a constructor or registered user function"),
            })
        },
        Expr::Member {
            base, field, span, ..
        } => {
            // Read a struct field or vector swizzle from the base value.
            if let Some(TypeKind::Struct(idx)) = classify_arg_kind(ctx, base) {
                return lower_struct_field_read(ctx, base, field, idx);
            }
            lower_swizzle(ctx, base, field, *span)
        },
        Expr::Index { base, index, .. } => index::lower_index_rhs(ctx, base, index),
        Expr::Unary { op, expr, .. } => lower_unary(ctx, *op, expr),
        Expr::Assign { op, lhs, rhs, .. } => assignment::assign(ctx, *op, lhs, rhs, None),
    }
}

/// Lower a unary expression. First-pass coverage: arithmetic
/// negation on float/int (OpFNegate / OpSNegate), pre/post
/// increment / decrement on a local variable of int or float
/// type, and logical NOT on bool (OpLogicalNot). Other shapes
/// (BitNot, vector negation on a non-local) are queued.
fn lower_unary(ctx: &mut Ctx, op: UnaryOp, expr: &Expr) -> Result<Word, LoweringError> {
    match op {
        UnaryOp::Pos => lower_expr(ctx, expr),
        UnaryOp::Neg => {
            let kind =
                classify_arg_kind(ctx, expr).ok_or_else(|| LoweringError::UnsupportedShape {
                    what: "could not classify unary `-` operand".into(),
                })?;
            let id = lower_expr(ctx, expr)?;
            let ty =
                spv_type_for_kind(ctx, kind).ok_or_else(|| LoweringError::UnsupportedShape {
                    what: format!("unary `-` result type {kind:?} is not lowered"),
                })?;
            match kind {
                kind if kind.is_unsigned() => {
                    let zero = ctx.b.constant_null(ty);
                    ctx.b
                        .i_sub(ty, None, zero, id)
                        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))
                },
                TypeKind::Int | TypeKind::Ivec2 | TypeKind::Ivec3 | TypeKind::Ivec4 => ctx
                    .b
                    .s_negate(ty, None, id)
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}"))),
                TypeKind::Float | TypeKind::Vec2 | TypeKind::Vec3 | TypeKind::Vec4 => ctx
                    .b
                    .f_negate(ty, None, id)
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}"))),
                kind if kind.matrix_dimensions().is_some() => {
                    // OpFNegate has no matrix overload. Scaling by -1 is
                    // component-wise and keeps the operand evaluated once.
                    let negative_one = ctx.b.constant_bit32(ctx.type_float, (-1.0_f32).to_bits());
                    ctx.b
                        .matrix_times_scalar(ty, None, id, negative_one)
                        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))
                },
                _ => Err(LoweringError::UnsupportedShape {
                    what: format!("unary `-` on {kind:?} is not lowered"),
                }),
            }
        },
        UnaryOp::Not => {
            let id = lower_expr(ctx, expr)?;
            let bool_ty = ctx.type_bool;
            ctx.b
                .logical_not(bool_ty, None, id)
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))
        },
        UnaryOp::PreInc | UnaryOp::PreDec | UnaryOp::PostInc | UnaryOp::PostDec => {
            assignment::increment(ctx, op, expr)
        },
        UnaryOp::BitNot => {
            let kind =
                classify_arg_kind(ctx, expr).ok_or_else(|| LoweringError::UnsupportedShape {
                    what: "could not classify bitwise complement operand".into(),
                })?;
            let ty = spv_type_for_kind(ctx, kind).expect("integer operand type");
            let value = lower_expr(ctx, expr)?;
            ctx.b
                .not(ty, None, value)
                .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))
        },
    }
}

/// Store `value` to an output binding. For a single-var
/// output, this is a plain `OpStore`. For a column-split
/// matrix output, this `OpCompositeExtract`s each column from
/// `value` and `OpStore`s it to the matching column variable.
fn store_to_output(
    ctx: &mut Ctx,
    out: &OutputBinding,
    name: &str,
    value: Word,
) -> Result<(), LoweringError> {
    if out.vars.len() == 1 {
        ctx.b
            .store(out.vars[0], value, None, [])
            .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
        return Ok(());
    }
    let column_kind = out
        .kind
        .matrix_column()
        .ok_or_else(|| LoweringError::UnsupportedShape {
            what: format!("output {name} of type {:?} has no column kind", out.kind),
        })?;
    let column_ty =
        spv_type_for_kind(ctx, column_kind).ok_or_else(|| LoweringError::UnsupportedShape {
            what: format!("column type {column_kind:?} for output `{name}` is not lowered"),
        })?;
    for (idx, col_var) in out.vars.iter().enumerate() {
        let col_val = ctx
            .b
            .composite_extract(column_ty, None, value, [idx as u32])
            .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
        ctx.b
            .store(*col_var, col_val, None, [])
            .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))?;
    }
    Ok(())
}

fn lower_swizzle(
    ctx: &mut Ctx,
    base: &Expr,
    field: &str,
    span: Span,
) -> Result<Word, LoweringError> {
    let base_id = lower_expr(ctx, base)?;
    let base_kind =
        classify_arg_kind(ctx, base).ok_or_else(|| LoweringError::UnsupportedShape {
            what: "swizzle base type unknown".into(),
        })?;
    let base_size = match base_kind {
        TypeKind::Vec2 | TypeKind::Bvec2 | TypeKind::Ivec2 | TypeKind::Uvec2 => 2u32,
        TypeKind::Vec3 | TypeKind::Bvec3 | TypeKind::Ivec3 | TypeKind::Uvec3 => 3,
        TypeKind::Vec4 | TypeKind::Bvec4 | TypeKind::Ivec4 | TypeKind::Uvec4 => 4,
        _ => {
            return Err(LoweringError::UnsupportedShape {
                what: format!("swizzle on non-vector base type {base_kind:?}"),
            });
        },
    };
    let indices =
        parse_swizzle_indices(field, base_size).ok_or_else(|| LoweringError::UnsupportedShape {
            what: format!("invalid swizzle `.{field}` on {base_kind:?}"),
        })?;
    let result_kind = ctx.types.get(&span).copied().unwrap_or_else(|| {
        match indices.len() {
            1 => TypeKind::Float,
            2 => TypeKind::Vec2,
            3 => TypeKind::Vec3,
            4 => TypeKind::Vec4,
            _ => TypeKind::Float, // unreachable from parse_swizzle_indices
        }
    });
    let result_ty =
        spv_type_for_kind(ctx, result_kind).ok_or_else(|| LoweringError::UnsupportedShape {
            what: format!("swizzle result type {result_kind:?} not lowered"),
        })?;
    if indices.len() == 1 {
        // Single-component access: OpCompositeExtract result_ty base [idx].
        ctx.b
            .composite_extract(result_ty, None, base_id, [indices[0]])
            .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))
    } else {
        // Multi-component shuffle: OpVectorShuffle result_ty base
        // base [indices...]. We pass the same base as both operands
        // since we are picking from one vector.
        ctx.b
            .vector_shuffle(result_ty, None, base_id, base_id, indices)
            .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))
    }
}

fn parse_swizzle_indices(field: &str, base_size: u32) -> Option<Vec<u32>> {
    if field.is_empty() || field.len() > 4 {
        return None;
    }
    const SETS: [&[char]; 3] = [
        &['x', 'y', 'z', 'w'],
        &['r', 'g', 'b', 'a'],
        &['s', 't', 'p', 'q'],
    ];
    let chars: Vec<char> = field.chars().collect();
    let set = SETS.iter().find(|s| chars.iter().all(|c| s.contains(c)))?;
    let mut out = Vec::with_capacity(chars.len());
    for c in &chars {
        let idx = set.iter().position(|sc| sc == c)? as u32;
        if idx >= base_size {
            return None;
        }
        out.push(idx);
    }
    Some(out)
}

fn lower_binary(
    ctx: &mut Ctx,
    op: BinOp,
    lhs: &Expr,
    rhs: &Expr,
    span: Span,
) -> Result<Word, LoweringError> {
    let lhs_kind = classify_arg_kind(ctx, lhs).ok_or_else(|| LoweringError::UnsupportedShape {
        what: format!("could not classify lhs of binary `{op:?}`"),
    })?;
    let rhs_kind = classify_arg_kind(ctx, rhs).ok_or_else(|| LoweringError::UnsupportedShape {
        what: format!("could not classify rhs of binary `{op:?}`"),
    })?;
    if lhs_kind == TypeKind::Bool && rhs_kind == TypeKind::Bool {
        match op {
            BinOp::LogAnd | BinOp::LogOr => {
                return logic::lower_short_circuit(ctx, op == BinOp::LogAnd, lhs, rhs);
            },
            BinOp::LogXor => {
                let left = lower_expr(ctx, lhs)?;
                let right = lower_expr(ctx, rhs)?;
                return ctx
                    .b
                    .logical_not_equal(ctx.type_bool, None, left, right)
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
            },
            _ => {},
        }
    }
    if matches!(op, BinOp::Eq | BinOp::Ne) && lhs_kind == rhs_kind {
        let left = lower_expr(ctx, lhs)?;
        let right = lower_expr(ctx, rhs)?;
        return equality::compare(ctx, lhs_kind, left, right, op == BinOp::Eq);
    }
    let product_kind = matrix_product(lhs_kind, rhs_kind);
    let result_kind = ctx.types.get(&span).copied().or_else(|| {
        // Fall back to a structural rule if typecheck did not annotate
        // (e.g. when no diagnostics were emitted but the span did not
        // make it into the types map). Conservative.
        match (op, lhs_kind, rhs_kind) {
            (BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, TypeKind::Float, k)
            | (BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, k, TypeKind::Float)
                if is_float_vector(k) =>
            {
                Some(k)
            },
            (BinOp::Mul, _, _) if product_kind.is_some() => product_kind,
            _ if lhs_kind == rhs_kind => Some(lhs_kind),
            _ => None,
        }
    });
    let result_kind = result_kind.ok_or_else(|| LoweringError::UnsupportedShape {
        what: format!("could not infer result type for `{lhs_kind:?} {op:?} {rhs_kind:?}`"),
    })?;
    let lhs_id = lower_expr(ctx, lhs)?;
    let rhs_id = lower_expr(ctx, rhs)?;
    emit_typed_binary(ctx, op, (lhs_kind, lhs_id), (rhs_kind, rhs_id), result_kind)
}

fn emit_typed_binary(
    ctx: &mut Ctx,
    op: BinOp,
    (lhs_kind, lhs_id): (TypeKind, Word),
    (rhs_kind, rhs_id): (TypeKind, Word),
    result_kind: TypeKind,
) -> Result<Word, LoweringError> {
    let result_ty =
        spv_type_for_kind(ctx, result_kind).ok_or_else(|| LoweringError::UnsupportedShape {
            what: format!("result type {result_kind:?} not representable in SPIR-V emitter"),
        })?;
    let product_kind = matrix_product(lhs_kind, rhs_kind);
    let scalar_lhs = matches!(lhs_kind, TypeKind::Float);
    let scalar_rhs = matches!(rhs_kind, TypeKind::Float);
    let vec_lhs = is_float_vector(lhs_kind);
    let vec_rhs = is_float_vector(rhs_kind);
    let mat_lhs = lhs_kind.matrix_dimensions().is_some();
    let mat_rhs = rhs_kind.matrix_dimensions().is_some();
    if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div)
        && (scalar_lhs || vec_lhs)
        && (scalar_rhs || vec_rhs)
    {
        return emit_binary_on_values(ctx, op, lhs_id, lhs_kind, rhs_id, rhs_kind, result_ty);
    }

    match op {
        BinOp::Add | BinOp::Sub | BinOp::Div
            if (mat_lhs || mat_rhs)
                && (lhs_kind == result_kind || scalar_lhs)
                && (rhs_kind == result_kind || scalar_rhs) =>
        {
            let (columns, rows) = result_kind.matrix_dimensions().expect("matrix result");
            let col_kind = TypeKind::float_vector(rows).expect("matrix column kind");
            let col_ty = spv_type_for_kind(ctx, col_kind).expect("matrix column type");
            let build_error = |e| LoweringError::SpirvBuild(format!("{e:?}"));
            let mut values = Vec::with_capacity(columns as usize);
            // SPIR-V arithmetic operates on scalar or vector operands;
            // emit matrix component-wise arithmetic one column at a time.
            for column in 0..columns {
                let mut operand = |matrix, kind, id| {
                    if matrix {
                        ctx.b
                            .composite_extract(col_ty, None, id, [column])
                            .map(|value| (col_kind, value))
                            .map_err(build_error)
                    } else {
                        Ok((kind, id))
                    }
                };
                let (left_kind, left) = operand(mat_lhs, lhs_kind, lhs_id)?;
                let (right_kind, right) = operand(mat_rhs, rhs_kind, rhs_id)?;
                values.push(emit_binary_on_values(
                    ctx, op, left, left_kind, right, right_kind, col_ty,
                )?);
            }
            return ctx
                .b
                .composite_construct(result_ty, None, values)
                .map_err(build_error);
        },
        BinOp::Mul => {
            // mat_n * vec_n -> OpMatrixTimesVector when dimensions
            // match (mat4 * vec4, mat3 * vec3, mat2 * vec2).
            if mat_lhs && vec_rhs && product_kind.is_some() {
                return ctx
                    .b
                    .matrix_times_vector(result_ty, None, lhs_id, rhs_id)
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
            }
            // vec_n * mat_n -> OpVectorTimesMatrix (row-vector mul).
            if vec_lhs && mat_rhs && product_kind.is_some() {
                return ctx
                    .b
                    .vector_times_matrix(result_ty, None, lhs_id, rhs_id)
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
            }
            // mat_n * mat_n (same n) -> OpMatrixTimesMatrix.
            if mat_lhs && mat_rhs && product_kind.is_some() {
                return ctx
                    .b
                    .matrix_times_matrix(result_ty, None, lhs_id, rhs_id)
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
            }
            // mat_n * float -> OpMatrixTimesScalar.
            if lhs_kind.matrix_dimensions().is_some() && scalar_rhs {
                return ctx
                    .b
                    .matrix_times_scalar(result_ty, None, lhs_id, rhs_id)
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
            }
            if scalar_lhs && rhs_kind.matrix_dimensions().is_some() {
                return ctx
                    .b
                    .matrix_times_scalar(result_ty, None, rhs_id, lhs_id)
                    .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
            }
        },
        BinOp::Eq | BinOp::Ne if vec_lhs && lhs_kind == rhs_kind => {
            let bool_vector = match lhs_kind {
                TypeKind::Vec2 => ctx.type_bvec2,
                TypeKind::Vec3 => ctx.type_bvec3,
                TypeKind::Vec4 => ctx.type_bvec4,
                _ => unreachable!("checked float vector"),
            };
            let error = |e| LoweringError::SpirvBuild(format!("{e:?}"));
            let components = ctx
                .b
                .f_ord_equal(bool_vector, None, lhs_id, rhs_id)
                .map_err(error)?;
            let equal = ctx.b.all(ctx.type_bool, None, components).map_err(error)?;
            return if op == BinOp::Eq {
                Ok(equal)
            } else {
                ctx.b.logical_not(ctx.type_bool, None, equal).map_err(error)
            };
        },
        // Relational vector builtins return a boolean vector; GLSL equality
        // operators instead compare all components and return one Bool.
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne
            if scalar_lhs && scalar_rhs =>
        {
            let bool_ty = ctx.type_bool;
            let r = match op {
                BinOp::Lt => ctx.b.f_ord_less_than(bool_ty, None, lhs_id, rhs_id),
                BinOp::Le => ctx.b.f_ord_less_than_equal(bool_ty, None, lhs_id, rhs_id),
                BinOp::Gt => ctx.b.f_ord_greater_than(bool_ty, None, lhs_id, rhs_id),
                BinOp::Ge => ctx
                    .b
                    .f_ord_greater_than_equal(bool_ty, None, lhs_id, rhs_id),
                BinOp::Eq => ctx.b.f_ord_equal(bool_ty, None, lhs_id, rhs_id),
                BinOp::Ne => ctx.b.f_ord_not_equal(bool_ty, None, lhs_id, rhs_id),
                _ => unreachable!(),
            };
            return r.map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")));
        },
        _ => {},
    }
    if integers::width(lhs_kind).is_some() && integers::width(rhs_kind).is_some() {
        return integers::emit(ctx, op, (lhs_kind, lhs_id), (rhs_kind, rhs_id), result_ty);
    }
    Err(LoweringError::UnsupportedShape {
        what: format!("binary `{op:?}` on {lhs_kind:?} and {rhs_kind:?} not lowered"),
    })
}
