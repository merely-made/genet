/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! First typecheck pass: symbol resolution, literal types, identifier
//! types.
//!
//! Implements [`Visitor`] over the parse AST, carrying a scope stack
//! and a `HashMap<Span, TypeKind>` of resolved types. Emits
//! [`TypeDiagnostic`]s for unresolved identifiers; binary-op result
//! types, l-value rules, constructor signatures, and the built-in
//! function registry are Step 4b work (per the design sketch
//! `genet/design_docs/archive_docs/2026-12-07/2026-05-28_webgl_essl_typecheck_visitor_design.md`).
//!
//! ANGLE-shaped `getError()` diagnostics arrive at Step 5 (the WebGL
//! validator layer above this pass); the diagnostics this module emits
//! are the parser-side equivalents.

use std::collections::{HashMap, HashSet};
use std::fmt;

use crate::ast::*;
use crate::shader_constants::ShaderConstants;
use crate::span::{Span, line_column};
use crate::validate::{ShaderStage, StageLocationLimits, UniformVectorLimits, lvalue_name};
use crate::visit::{Visit, Visitor, Walk, walk_translation_unit};

mod functions;
pub(crate) use functions::FunctionFacts;
mod registry;
mod typing;
mod uses;

use crate::constructors::ConstructorShape;
pub use registry::Signature;
use registry::{LookupOutcome, Registry};
use typing::{binary_result, constructor_result, swizzle_result, unary_result};
use uses::ShaderUses;

pub(crate) fn is_constant_builtin(name: &str, args: &[TypeKind], version: u32) -> bool {
    use std::sync::LazyLock;
    static ESSL100: LazyLock<Registry> = LazyLock::new(|| Registry::with_builtins(100));
    static ESSL300: LazyLock<Registry> = LazyLock::new(|| Registry::with_builtins(300));
    let builtins = if version >= 300 { &ESSL300 } else { &ESSL100 };
    !args
        .first()
        .is_some_and(|kind| kind.sampler_type().is_some())
        && matches!(builtins.lookup(name, args), LookupOutcome::Match(_))
}

/// Public entry: run the first typecheck pass over a parsed
/// translation unit. The result holds resolved types keyed by node
/// span plus any diagnostics produced along the way.
pub fn check(tu: &TranslationUnit) -> CheckResult {
    check_with_stage(tu, None)
}

pub(crate) fn check_in_stage(tu: &TranslationUnit, stage: ShaderStage) -> CheckResult {
    check_with_stage(tu, Some(stage))
}

fn check_with_stage(tu: &TranslationUnit, stage: Option<ShaderStage>) -> CheckResult {
    let version = tu.effective_version();
    check_with_constants(
        tu,
        stage,
        ShaderConstants::new(
            version,
            StageLocationLimits::default(),
            UniformVectorLimits::portable(version),
        ),
    )
}

pub(crate) fn check_with_constants(
    tu: &TranslationUnit,
    stage: Option<ShaderStage>,
    constants: ShaderConstants,
) -> CheckResult {
    let first = run_check(tu, stage, &HashMap::new());
    let has_array_formal = tu.decls.iter().any(|decl| match decl {
        ExternalDecl::Function(f) => f.params.iter().any(|param| param.array_length.is_some()),
        ExternalDecl::FunctionPrototype(p) => {
            p.params.iter().any(|param| param.array_length.is_some())
        },
        _ => false,
    });
    if !has_array_formal {
        return first;
    }
    let lengths = crate::lower::fold_call_array_lengths(tu, &first.types, constants);
    if lengths.is_empty() {
        first
    } else {
        run_check(tu, stage, &lengths)
    }
}

fn run_check(
    tu: &TranslationUnit,
    stage: Option<ShaderStage>,
    lengths: &HashMap<Span, u32>,
) -> CheckResult {
    let mut tc = TypeChecker::new(tu.effective_version(), stage, tu.fragment_depth_name());
    tc.lengths = lengths.clone();
    if stage != Some(ShaderStage::Vertex) && tu.ext_shader_texture_lod_builtin {
        tc.registry.register_texture_lod_ext();
    }
    if stage != Some(ShaderStage::Vertex) && tu.derivatives_available() {
        tc.registry.register_derivatives();
    }
    walk_translation_unit(&mut tc, tu);
    let uses = tc.uses.reachable_globals();
    for diagnostic in &mut tc.diagnostics {
        diagnostic.span = tu.source_map.original(diagnostic.span);
    }
    CheckResult {
        types: tc.types,
        diagnostics: tc.diagnostics,
        call_outputs: tc.call_outputs,
        functions: tc.functions,
        reachable_globals: uses.globals,
        reachable_array_sizes: uses.array_sizes,
        reachable_struct_fields: uses.struct_fields,
    }
}

#[derive(Debug, Default)]
pub struct CheckResult {
    /// Resolved type for each annotated node, keyed by the node's
    /// span. Spans are unique enough for the AST shapes this pass
    /// touches; if a collision is ever possible (e.g., the parser
    /// emits a synthetic node sharing a real node's span) the key
    /// will need to grow into a node id.
    pub types: HashMap<Span, TypeKind>,
    pub diagnostics: Vec<TypeDiagnostic>,
    pub(crate) call_outputs: HashSet<Span>,
    pub(crate) functions: FunctionFacts,
    pub(crate) reachable_globals: std::collections::HashSet<Span>,
    pub(crate) reachable_array_sizes: HashMap<Span, u32>,
    pub(crate) reachable_struct_fields: HashMap<Span, std::collections::HashSet<Vec<u32>>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeDiagnostic {
    pub kind: TypeDiagnosticKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypeDiagnosticKind {
    /// Identifier appears in expression position without a matching
    /// declaration in the scope stack at that point.
    UnknownIdentifier {
        name: String,
    },
    RedeclaredLocal {
        name: String,
    },
    InvalidUniformBlock {
        name: String,
        reason: &'static str,
    },
    /// Binary operator does not accept the operand pair under ESSL
    /// rules (e.g., `bool + bool` or `mat3 * mat4`).
    BinaryOpMismatch {
        op: BinOp,
        lhs: TypeKind,
        rhs: TypeKind,
    },
    /// Unary operator does not accept this operand type (e.g., `!float`).
    UnaryOpMismatch {
        op: UnaryOp,
        operand: TypeKind,
    },
    /// Assignment LHS / RHS type mismatch.
    AssignTypeMismatch {
        lhs: TypeKind,
        rhs: TypeKind,
    },
    InvalidArrayAssignment,
    InvalidFunctionDeclaration {
        name: String,
        reason: &'static str,
    },
    MissingFunctionDefinition {
        name: String,
    },
    InvalidOutputArgument {
        name: String,
        reason: &'static str,
    },
    /// Ternary condition is not `bool`.
    TernaryCondNotBool {
        cond: TypeKind,
    },
    /// Ternary then / else_ branches resolve to different types.
    TernaryBranchMismatch {
        then: TypeKind,
        else_: TypeKind,
    },
    /// `.field` on a base that is not a vec, or a field that is not a
    /// valid swizzle for the base's component count.
    InvalidSwizzle {
        base: TypeKind,
        field: String,
    },
    /// A subscript must have an integer type.
    IndexTypeMismatch {
        index: TypeKind,
    },
    /// `name(args)` where `name` is not a constructor, not a built-in,
    /// and not in scope as a user-defined function.
    UnknownFunction {
        name: String,
    },
    /// `name(args)` where overloads of `name` exist but none match the
    /// actual argument types.
    CallSignatureMismatch {
        name: String,
        candidates: Vec<Signature>,
        actual: Vec<TypeKind>,
    },
    /// `.field` access on a struct base where the struct has no
    /// member named `field`.
    UnknownStructField {
        struct_name: Option<String>,
        field: String,
    },
    StructNestingTooDeep {
        depth: usize,
        limit: usize,
    },
}

impl TypeDiagnostic {
    pub fn display<'a>(&'a self, src: &'a str) -> DiagnosticDisplay<'a> {
        DiagnosticDisplay { diag: self, src }
    }
}

pub struct DiagnosticDisplay<'a> {
    diag: &'a TypeDiagnostic,
    src: &'a str,
}

impl fmt::Display for DiagnosticDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (line, col) = line_column(self.src, self.diag.span.start);
        match &self.diag.kind {
            TypeDiagnosticKind::UnknownIdentifier { name } => {
                write!(f, "{line}:{col}: unknown identifier `{name}`")
            },
            TypeDiagnosticKind::RedeclaredLocal { name } => {
                write!(
                    f,
                    "{line}:{col}: `{name}` is already declared in this scope"
                )
            },
            TypeDiagnosticKind::InvalidUniformBlock { name, reason } => {
                write!(f, "{line}:{col}: uniform block `{name}`: {reason}")
            },
            TypeDiagnosticKind::InvalidArrayAssignment => {
                write!(
                    f,
                    "{line}:{col}: whole-array assignment requires ESSL 300 and matching arrays"
                )
            },
            TypeDiagnosticKind::InvalidFunctionDeclaration { name, reason } => {
                write!(f, "{line}:{col}: declaration of `{name}`: {reason}")
            },
            TypeDiagnosticKind::MissingFunctionDefinition { name } => {
                write!(
                    f,
                    "{line}:{col}: called function `{name}` has no definition"
                )
            },
            TypeDiagnosticKind::InvalidOutputArgument { name, reason } => {
                write!(f, "{line}:{col}: output argument to `{name}`: {reason}")
            },
            TypeDiagnosticKind::BinaryOpMismatch { op, lhs, rhs } => {
                write!(
                    f,
                    "{line}:{col}: binary `{op:?}` does not accept {lhs:?} and {rhs:?}"
                )
            },
            TypeDiagnosticKind::UnaryOpMismatch { op, operand } => {
                write!(
                    f,
                    "{line}:{col}: unary `{op:?}` does not accept {operand:?}"
                )
            },
            TypeDiagnosticKind::AssignTypeMismatch { lhs, rhs } => {
                write!(f, "{line}:{col}: cannot assign {rhs:?} to {lhs:?}")
            },
            TypeDiagnosticKind::TernaryCondNotBool { cond } => {
                write!(
                    f,
                    "{line}:{col}: ternary condition must be bool, got {cond:?}"
                )
            },
            TypeDiagnosticKind::TernaryBranchMismatch { then, else_ } => {
                write!(
                    f,
                    "{line}:{col}: ternary branches differ: then is {then:?}, else is {else_:?}"
                )
            },
            TypeDiagnosticKind::InvalidSwizzle { base, field } => {
                write!(f, "{line}:{col}: invalid swizzle `.{field}` on {base:?}")
            },
            TypeDiagnosticKind::IndexTypeMismatch { index } => {
                write!(
                    f,
                    "{line}:{col}: subscript must be an integer, got {index:?}"
                )
            },
            TypeDiagnosticKind::UnknownFunction { name } => {
                write!(f, "{line}:{col}: unknown function `{name}`")
            },
            TypeDiagnosticKind::CallSignatureMismatch {
                name,
                candidates,
                actual,
            } => {
                let actual_str = actual
                    .iter()
                    .map(|t| format!("{t:?}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                write!(
                    f,
                    "{line}:{col}: no overload of `{name}` accepts ({actual_str}); {n} candidate{s} known",
                    n = candidates.len(),
                    s = if candidates.len() == 1 { "" } else { "s" },
                )
            },
            TypeDiagnosticKind::UnknownStructField { struct_name, field } => {
                let tag = struct_name.as_deref().unwrap_or("<anonymous>");
                write!(f, "{line}:{col}: struct `{tag}` has no field `{field}`")
            },
            TypeDiagnosticKind::StructNestingTooDeep { depth, limit } => {
                write!(
                    f,
                    "{line}:{col}: struct nesting of {depth} exceeds the WebGL limit of {limit}"
                )
            },
        }
    }
}

// ---------- symbol table ----------------------------------------------

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum SymbolKind {
    Var,
    Param,
    Global,
    BlockUniform,
    Function,
    Builtin,
}

#[derive(Debug, Clone)]
pub struct ScopeEntry {
    pub ty: TypeKind,
    pub decl_span: Span,
    pub kind: SymbolKind,
    array: Option<ArrayExtent>,
    writable: bool,
    /// Function signature when `kind` is `Function` or `Builtin`; None
    /// for vars / params / globals / scalar built-ins.
    pub signature: Option<Signature>,
}

impl ScopeEntry {
    fn var(ty: TypeKind, decl_span: Span, kind: SymbolKind) -> Self {
        Self {
            ty,
            decl_span,
            kind,
            array: None,
            writable: matches!(
                kind,
                SymbolKind::Var | SymbolKind::Param | SymbolKind::Global
            ),
            signature: None,
        }
    }
}

#[derive(Default)]
struct Scope {
    entries: HashMap<String, ScopeEntry>,
}

impl Scope {
    fn define(&mut self, name: &str, entry: ScopeEntry) {
        self.entries.insert(name.to_string(), entry);
    }

    fn lookup(&self, name: &str) -> Option<&ScopeEntry> {
        self.entries.get(name)
    }
}

// ---------- the typechecker visitor -----------------------------------

struct TypeChecker {
    fragment_depth_name: Option<&'static str>,
    version: u32,
    stage: Option<ShaderStage>,
    scopes: Vec<Scope>,
    types: HashMap<Span, TypeKind>,
    arrays: HashMap<Span, ArrayExtent>,
    diagnostics: Vec<TypeDiagnostic>,
    registry: Registry,
    uses: ShaderUses,
    /// User-defined function signatures, accumulated by the
    /// forward-reference pre-pass. Keyed by name with a `Vec` per
    /// entry so two `float helper(...)` declarations with
    /// distinct parameter types overload rather than overwriting
    /// each other.
    user_functions: functions::Overloads,
    functions: FunctionFacts,
    lengths: HashMap<Span, u32>,
    call_outputs: HashSet<Span>,
    for_loop_counters: HashSet<Span>,
    /// User-defined struct registry. Index matches
    /// [`TypeKind::Struct`]'s index; each entry stores the field
    /// list in source order. Built at translation-unit Pre time
    /// from `ExternalDecl::Struct` entries.
    structs: Vec<StructEntry>,
    uniform_blocks: Vec<StructEntry>,
    /// Struct tag name → its registry index. Populated alongside
    /// `structs`. Anonymous structs are not registered here.
    struct_name_to_idx: HashMap<String, u32>,
}

#[derive(Clone)]
struct StructEntry {
    /// Optional tag name; matches `StructDecl::name`.
    name: Option<String>,
    fields: Vec<AggregateField>,
    depth: usize,
}

#[derive(Clone)]
struct AggregateField {
    name: String,
    ty: TypeKind,
    array: Option<ArrayExtent>,
}

impl From<&StructField> for AggregateField {
    fn from(field: &StructField) -> Self {
        Self {
            name: field.name.clone(),
            ty: field.ty.kind,
            array: ArrayExtent::from_length(field.array_length.as_ref()),
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum ArrayExtent {
    Fixed(u32),
    Expression,
}

impl ArrayExtent {
    fn from_length(length: Option<&Expr>) -> Option<Self> {
        let length = length?;
        Some(
            length
                .integer_literal()
                .and_then(|length| u32::try_from(length).ok())
                .map_or(Self::Expression, Self::Fixed),
        )
    }

    fn fixed(self) -> Option<u32> {
        match self {
            Self::Fixed(length) => Some(length),
            Self::Expression => None,
        }
    }
}

impl TypeChecker {
    fn new(
        version: u32,
        stage: Option<ShaderStage>,
        fragment_depth_name: Option<&'static str>,
    ) -> Self {
        Self {
            fragment_depth_name,
            version,
            stage,
            scopes: Vec::new(),
            types: HashMap::new(),
            arrays: HashMap::new(),
            diagnostics: Vec::new(),
            registry: Registry::with_builtins(version),
            uses: ShaderUses::default(),
            user_functions: HashMap::new(),
            functions: FunctionFacts::default(),
            lengths: HashMap::new(),
            call_outputs: HashSet::new(),
            for_loop_counters: HashSet::new(),
            structs: Vec::new(),
            uniform_blocks: Vec::new(),
            struct_name_to_idx: HashMap::new(),
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(Scope::default());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn define_in_current(&mut self, name: &str, entry: ScopeEntry) {
        if let Some(top) = self.scopes.last_mut() {
            if let Some(previous) = top.lookup(name)
                && (matches!(
                    entry.kind,
                    SymbolKind::Var | SymbolKind::Param | SymbolKind::BlockUniform
                ) || previous.kind == SymbolKind::BlockUniform
                    || (entry.kind == SymbolKind::Global && previous.kind == SymbolKind::Global))
            {
                self.diagnostics.push(TypeDiagnostic {
                    kind: TypeDiagnosticKind::RedeclaredLocal {
                        name: name.to_owned(),
                    },
                    span: entry.decl_span,
                });
            } else {
                top.define(name, entry);
            }
        }
    }

    fn lookup(&self, name: &str) -> Option<&ScopeEntry> {
        self.scopes.iter().rev().find_map(|s| s.lookup(name))
    }

    fn can_compare(&self, kind: TypeKind, checked: &mut HashMap<TypeKind, bool>) -> bool {
        if let Some(&result) = checked.get(&kind) {
            return result;
        }
        let result = if let TypeKind::Struct(index) = kind {
            self.structs.get(index as usize).is_some_and(|structure| {
                structure.fields.iter().all(|field| {
                    (self.version == 300 || field.array.is_none())
                        && self.can_compare(field.ty, checked)
                })
            })
        } else {
            kind != TypeKind::Void && kind.sampler_type().is_none()
        };
        checked.insert(kind, result);
        result
    }

    fn record_binary(
        &mut self,
        op: BinOp,
        lhs: TypeKind,
        rhs: TypeKind,
        span: Span,
    ) -> Option<TypeKind> {
        let result =
            if matches!(op, BinOp::Eq | BinOp::Ne) && !self.can_compare(lhs, &mut HashMap::new()) {
                None
            } else {
                binary_result(op, lhs, rhs)
            };
        if let Some(result) = result {
            self.types.insert(span, result);
        } else {
            self.diagnostics.push(TypeDiagnostic {
                kind: TypeDiagnosticKind::BinaryOpMismatch { op, lhs, rhs },
                span,
            });
        }
        result
    }

    /// Seed the global scope with built-in variables before authored code.
    fn seed_global_builtins(&mut self) {
        let zero = Span::new(0, 0);
        let seed = |this: &mut Self, name: &str, ty: TypeKind, writable: bool| {
            let mut entry = ScopeEntry::var(ty, zero, SymbolKind::Builtin);
            entry.writable = writable;
            this.define_in_current(name, entry);
        };
        for name in crate::shader_constants::names(self.version) {
            seed(self, name, TypeKind::Int, false);
        }
        let vertex = self.stage != Some(ShaderStage::Fragment);
        let fragment = self.stage != Some(ShaderStage::Vertex);
        seed(self, "gl_Position", TypeKind::Vec4, vertex);
        seed(self, "gl_PointSize", TypeKind::Float, vertex);
        seed(self, "gl_VertexID", TypeKind::Int, false);
        seed(self, "gl_InstanceID", TypeKind::Int, false);
        if self.version == 100 {
            seed(self, "gl_FragColor", TypeKind::Vec4, fragment);
            seed(self, LEGACY_FRAG_DATA_ZERO, TypeKind::Vec4, fragment);
        }
        if let Some(name) = self.fragment_depth_name
            && fragment
        {
            seed(self, name, TypeKind::Float, true);
        }
        if fragment {
            seed(self, crate::ast::FRAG_COORD, TypeKind::Vec4, false);
            seed(self, crate::ast::FRONT_FACING, TypeKind::Bool, false);
        }
        seed(self, "gl_PointCoord", TypeKind::Vec2, false);
        if let Some(&index) = self.struct_name_to_idx.get(crate::ast::DEPTH_RANGE_TYPE) {
            let mut entry = ScopeEntry::var(
                TypeKind::Struct(index),
                crate::ast::DEPTH_RANGE_DECL,
                SymbolKind::Builtin,
            );
            entry.writable = false;
            self.define_in_current(crate::ast::DEPTH_RANGE, entry);
        }
    }

    /// Pre-pass: build the typechecker's struct registry from
    /// `ExternalDecl::Struct` entries. The index assigned here
    /// matches the parser's `TypeKind::Struct(i)`.
    fn collect_structs(&mut self, tu: &TranslationUnit) {
        // WebGL, Maximum Nesting of Structures in GLSL Shaders.
        const MAX_STRUCT_DEPTH: usize = 4;
        for decl in &tu.decls {
            if let ExternalDecl::Struct(s) = decl {
                let depth = 1 + s
                    .fields
                    .iter()
                    .filter_map(|field| match field.ty.kind {
                        TypeKind::Struct(index) => {
                            self.structs.get(index as usize).map(|child| child.depth)
                        },
                        _ => None,
                    })
                    .max()
                    .unwrap_or(0);
                if depth > MAX_STRUCT_DEPTH {
                    self.diagnostics.push(TypeDiagnostic {
                        span: s.span,
                        kind: TypeDiagnosticKind::StructNestingTooDeep {
                            depth,
                            limit: MAX_STRUCT_DEPTH,
                        },
                    });
                }
                let fields = s.fields.iter().map(AggregateField::from).collect();
                let idx = self.structs.len() as u32;
                if let Some(n) = &s.name {
                    self.struct_name_to_idx.insert(n.clone(), idx);
                }
                self.structs.push(StructEntry {
                    name: s.name.clone(),
                    fields,
                    depth,
                });
            }
        }
    }

    fn check_output_args(&mut self, name: &str, args: &[Expr], directions: &[ParamDirection]) {
        for (arg, direction) in args.iter().zip(directions) {
            if !direction.writes() {
                continue;
            }
            let binding = lvalue_name(arg).and_then(|root| self.lookup(root));
            let reason = match binding {
                Some(binding) if self.for_loop_counters.contains(&binding.decl_span) => {
                    Some("an ESSL 100 loop counter may not be an out or inout argument")
                },
                Some(binding) if binding.writable => None,
                _ => Some("out and inout require a writable value location"),
            };
            if let Some(reason) = reason {
                self.diagnostics.push(TypeDiagnostic {
                    kind: TypeDiagnosticKind::InvalidOutputArgument {
                        name: name.to_owned(),
                        reason,
                    },
                    span: arg.span(),
                });
            } else {
                self.call_outputs.insert(arg.span());
            }
        }
    }

    fn array_extent(&self, array: Option<&Expr>) -> Option<ArrayExtent> {
        let expr = array?;
        self.lengths
            .get(&expr.span())
            .copied()
            .map(ArrayExtent::Fixed)
            .or_else(|| ArrayExtent::from_length(array))
    }

    fn resolve_user_call(&mut self, name: &str, args: &[Expr], kinds: &[TypeKind], span: Span) {
        let overloads = self
            .user_functions
            .get(name)
            .into_iter()
            .flatten()
            .filter(|overload| functions::visible(overload, span));
        let shapes: Vec<_> = args
            .iter()
            .map(|arg| self.arrays.get(&arg.span()).copied())
            .collect();
        let overloads: Vec<_> = overloads.collect();
        let hidden = self.lookup(name).is_some();
        let candidate = overloads
            .iter()
            .copied()
            .find(|overload| {
                !hidden
                    && overload.arguments.len() == kinds.len()
                    && overload.arguments.iter().zip(kinds).zip(&shapes).all(
                        |((formal, &kind), shape)| {
                            formal.kind == kind
                                && match (formal.length, shape) {
                                    (None, None) => true,
                                    (Some(a), Some(ArrayExtent::Fixed(b))) => a == *b,
                                    _ => false,
                                }
                        },
                    )
            })
            .cloned();
        if let Some(overload) = candidate {
            self.types.insert(span, overload.signature.result);
            if let Some(definition) = overload.definition {
                self.functions.calls.insert(span, definition);
                self.uses.call(definition);
            } else {
                self.diagnostics.push(TypeDiagnostic {
                    kind: TypeDiagnosticKind::MissingFunctionDefinition {
                        name: name.to_owned(),
                    },
                    span,
                });
            }
            self.check_output_args(name, args, &overload.directions);
        } else if name != "<computed>" {
            let kind = if overloads.is_empty() || hidden {
                TypeDiagnosticKind::UnknownFunction {
                    name: name.to_owned(),
                }
            } else {
                TypeDiagnosticKind::CallSignatureMismatch {
                    name: name.to_owned(),
                    candidates: overloads.into_iter().map(|o| o.signature.clone()).collect(),
                    actual: kinds.to_vec(),
                }
            };
            self.diagnostics.push(TypeDiagnostic { kind, span });
        }
    }
}

impl<'tree> Visitor<'tree> for TypeChecker {
    fn visit_translation_unit(&mut self, tu: &'tree TranslationUnit, visit: Visit) -> Walk {
        match visit {
            Visit::Pre => {
                self.push_scope();
                // Pre-pass: build the struct registry by walking
                // `ExternalDecl::Struct` in source order — the
                // index matches the parser's `TypeKind::Struct(i)`
                // assignment.
                self.collect_structs(tu);
                self.seed_global_builtins();
                if let Some(count) = tu.draw_buffers {
                    let mut data =
                        ScopeEntry::var(TypeKind::Vec4, Span::new(0, 0), SymbolKind::Builtin);
                    data.array = Some(ArrayExtent::Fixed(count));
                    data.writable = true;
                    self.define_in_current("gl_FragData", data);
                }
                let (overloads, param_lengths) = functions::collect(
                    tu,
                    self.stage,
                    &self.registry,
                    &self.lengths,
                    &mut self.diagnostics,
                );
                self.user_functions = overloads;
                self.functions.param_lengths = param_lengths;
            },
            Visit::Post => self.pop_scope(),
            Visit::In => {},
        }
        Walk::Continue
    }

    fn visit_global_decl(&mut self, g: &'tree GlobalDecl, visit: Visit) -> Walk {
        if visit == Visit::Post {
            if let Some(init) = &g.init
                && let Some(&rhs) = self.types.get(&init.span())
                && g.ty.kind != rhs
            {
                self.diagnostics.push(TypeDiagnostic {
                    kind: TypeDiagnosticKind::AssignTypeMismatch {
                        lhs: g.ty.kind,
                        rhs,
                    },
                    span: init.span(),
                });
            }
            let mut entry = ScopeEntry::var(g.ty.kind, g.name_span, SymbolKind::Global);
            entry.array = g.array_length.map(ArrayExtent::Fixed).or_else(|| {
                g.array_length_expr
                    .as_ref()
                    .map(|_| ArrayExtent::Expression)
            });
            entry.writable = match g.storage {
                StorageQualifier::None | StorageQualifier::Out => true,
                StorageQualifier::Varying => self.stage != Some(ShaderStage::Fragment),
                _ => false,
            };
            self.define_in_current(&g.name, entry);
        }
        Walk::Continue
    }

    fn visit_uniform_block(&mut self, block: &'tree UniformBlockDecl, visit: Visit) -> Walk {
        if visit != Visit::Post {
            return Walk::Continue;
        }
        let error = if self.version < 300 {
            Some("requires ESSL 3.00")
        } else if self
            .uniform_blocks
            .iter()
            .any(|entry| entry.name.as_ref() == Some(&block.name))
        {
            Some("the block name is already declared")
        } else if block.members.iter().any(|member| {
            member.field.ty.kind == TypeKind::Void || member.field.ty.kind.sampler_type().is_some()
        }) {
            Some("block members cannot be void or opaque")
        } else {
            let mut names = std::collections::HashSet::new();
            (!block
                .members
                .iter()
                .all(|member| names.insert(&member.field.name)))
            .then_some("a member name is duplicated")
        };
        if let Some(reason) = error {
            self.diagnostics.push(TypeDiagnostic {
                kind: TypeDiagnosticKind::InvalidUniformBlock {
                    name: block.name.clone(),
                    reason,
                },
                span: block.name_span,
            });
        }
        let index = self.uniform_blocks.len() as u32;
        let fields = block
            .members
            .iter()
            .map(|member| AggregateField::from(&member.field))
            .collect();
        self.uniform_blocks.push(StructEntry {
            name: Some(block.name.clone()),
            fields,
            depth: 0,
        });
        if let Some(instance) = &block.instance {
            let mut entry = ScopeEntry::var(
                TypeKind::UniformBlock(index),
                instance.name_span,
                SymbolKind::BlockUniform,
            );
            entry.array = ArrayExtent::from_length(instance.array_length.as_ref());
            self.define_in_current(&instance.name, entry);
        } else {
            for member in &block.members {
                let field = &member.field;
                let mut entry =
                    ScopeEntry::var(field.ty.kind, field.name_span, SymbolKind::BlockUniform);
                entry.array = ArrayExtent::from_length(field.array_length.as_ref());
                self.define_in_current(&field.name, entry);
            }
        }
        Walk::Continue
    }

    fn visit_function_def(&mut self, fd: &'tree FunctionDef, visit: Visit) -> Walk {
        match visit {
            Visit::Pre => {
                self.uses.enter(fd);
                for p in fd.params.iter().filter(|p| !p.name.is_empty()) {
                    let mut entry = ScopeEntry::var(p.ty.kind, p.span, SymbolKind::Param);
                    entry.writable = !p.is_const;
                    entry.array = self.array_extent(p.array_length.as_ref());
                    self.define_in_current(&p.name, entry);
                }
            },
            Visit::Post => {
                self.uses.leave();
            },
            Visit::In => {},
        }
        Walk::Continue
    }

    fn visit_scope(&mut self, visit: Visit) {
        match visit {
            Visit::Pre => self.push_scope(),
            Visit::Post => self.pop_scope(),
            Visit::In => {},
        }
    }

    fn visit_local_decl(&mut self, d: &'tree LocalDecl, visit: Visit) -> Walk {
        // The initializer sees the enclosing value of `name`, not
        // the new one. Following declarators see the new definition.
        if visit == Visit::Post {
            let mut entry = ScopeEntry::var(d.ty.kind, d.name_span, SymbolKind::Var);
            entry.writable = !d.is_const;
            entry.array = self.array_extent(d.array_length.as_ref());
            self.define_in_current(&d.name, entry);
        }
        Walk::Continue
    }

    fn visit_stmt(&mut self, stmt: &'tree Stmt, visit: Visit) -> Walk {
        if self.version == 100
            && visit == Visit::Pre
            && let Stmt::For {
                init: ForInit::Decl(counter),
                ..
            } = stmt
        {
            self.for_loop_counters.insert(counter.name_span);
        }
        Walk::Continue
    }

    fn visit_expr(&mut self, e: &'tree Expr, visit: Visit) -> Walk {
        if visit == Visit::Post {
            match e {
                Expr::IntLit { span, .. } => {
                    self.types.insert(*span, TypeKind::Int);
                },
                Expr::UintLit { span, .. } => {
                    self.types.insert(*span, TypeKind::Uint);
                },
                Expr::FloatLit { span, .. } => {
                    self.types.insert(*span, TypeKind::Float);
                },
                Expr::BoolLit { span, .. } => {
                    self.types.insert(*span, TypeKind::Bool);
                },
                Expr::Ident { name, span } => {
                    let resolved = self
                        .lookup(name)
                        .map(|e| (e.ty, e.decl_span, e.kind, e.array));
                    match resolved {
                        Some((ty, declaration, kind, array)) => {
                            self.types.insert(*span, ty);
                            if let Some(array) = array {
                                self.arrays.insert(*span, array);
                            }
                            if matches!(kind, SymbolKind::Global | SymbolKind::BlockUniform)
                                || (kind == SymbolKind::Builtin && name == crate::ast::DEPTH_RANGE)
                            {
                                self.uses.reference(
                                    declaration,
                                    *span,
                                    array.and_then(ArrayExtent::fixed),
                                    matches!(ty, TypeKind::Struct(_)),
                                );
                            }
                        },
                        None => {
                            self.diagnostics.push(TypeDiagnostic {
                                kind: TypeDiagnosticKind::UnknownIdentifier { name: name.clone() },
                                span: *span,
                            });
                        },
                    }
                },
                Expr::Binary { op, lhs, rhs, span } => {
                    let lt = self.types.get(&lhs.span()).copied();
                    let rt = self.types.get(&rhs.span()).copied();
                    if let (Some(lt), Some(rt)) = (lt, rt) {
                        if (self.arrays.contains_key(&lhs.span())
                            || self.arrays.contains_key(&rhs.span()))
                            && matches!(op, BinOp::Eq | BinOp::Ne)
                        {
                            // Whole array value comparison is separate from comparing
                            // the fields inside a single structure value.
                            self.diagnostics.push(TypeDiagnostic {
                                kind: TypeDiagnosticKind::BinaryOpMismatch {
                                    op: *op,
                                    lhs: lt,
                                    rhs: rt,
                                },
                                span: *span,
                            });
                        } else {
                            self.record_binary(*op, lt, rt, *span);
                        }
                    }
                },
                Expr::ArithmeticChain { first, steps, .. } => {
                    let mut result = self.types.get(&first.span()).copied();
                    for step in steps {
                        let rhs = self.types.get(&step.rhs.span()).copied();
                        let (Some(lhs), Some(rhs)) = (result, rhs) else {
                            break;
                        };
                        result = self.record_binary(step.op, lhs, rhs, step.span);
                    }
                },
                Expr::Sequence { operands, span } => {
                    if let Some(last) = operands.last() {
                        let last = last.span();
                        if let Some(&kind) = self.types.get(&last) {
                            self.types.insert(*span, kind);
                        }
                        if let Some(&extent) = self.arrays.get(&last) {
                            self.arrays.insert(*span, extent);
                        }
                    }
                },
                Expr::Unary { op, expr, span } => {
                    if let Some(t) = self.types.get(&expr.span()).copied() {
                        match unary_result(*op, t) {
                            Some(result) => {
                                self.types.insert(*span, result);
                            },
                            None => {
                                self.diagnostics.push(TypeDiagnostic {
                                    kind: TypeDiagnosticKind::UnaryOpMismatch {
                                        op: *op,
                                        operand: t,
                                    },
                                    span: *span,
                                });
                            },
                        }
                    }
                },
                Expr::Assign { op, lhs, rhs, span } => {
                    let lhs_array = self.arrays.get(&lhs.span()).copied();
                    let rhs_array = self.arrays.get(&rhs.span()).copied();
                    if lhs_array.is_some() || rhs_array.is_some() {
                        match (lhs_array, rhs_array) {
                            (Some(lhs), Some(rhs))
                                if self.version >= 300
                                    && *op == AssignOp::Assign
                                    && !matches!((lhs.fixed(), rhs.fixed()),
                                        (Some(left), Some(right)) if left != right) =>
                            {
                                self.arrays.insert(*span, lhs);
                            },
                            _ => self.diagnostics.push(TypeDiagnostic {
                                kind: TypeDiagnosticKind::InvalidArrayAssignment,
                                span: *span,
                            }),
                        }
                    }
                    // Result of an assignment is the LHS's type.
                    // For compound assigns, the effective rhs is
                    // `binary_result(lhs, <op>, rhs)` — so
                    // `vec3 *= float` is legal because
                    // `binary_result(Vec3, Mul, Float) == Vec3`.
                    let lt = self.types.get(&lhs.span()).copied();
                    let rt = self.types.get(&rhs.span()).copied();
                    if let Some(lt) = lt {
                        self.types.insert(*span, lt);
                        if let Some(rt) = rt {
                            let effective_rhs = match op {
                                AssignOp::Assign => Some(rt),
                                AssignOp::AddAssign => binary_result(BinOp::Add, lt, rt),
                                AssignOp::SubAssign => binary_result(BinOp::Sub, lt, rt),
                                AssignOp::MulAssign => binary_result(BinOp::Mul, lt, rt),
                                AssignOp::DivAssign => binary_result(BinOp::Div, lt, rt),
                            };
                            match effective_rhs {
                                Some(eff) if eff == lt => {},
                                _ => {
                                    self.diagnostics.push(TypeDiagnostic {
                                        kind: TypeDiagnosticKind::AssignTypeMismatch {
                                            lhs: lt,
                                            rhs: rt,
                                        },
                                        span: *span,
                                    });
                                },
                            }
                        }
                    }
                },
                Expr::Ternary {
                    cond,
                    then,
                    else_,
                    span,
                } => {
                    let ct = self.types.get(&cond.span()).copied();
                    let tt = self.types.get(&then.span()).copied();
                    let et = self.types.get(&else_.span()).copied();
                    if let Some(ct) = ct {
                        if ct != TypeKind::Bool {
                            self.diagnostics.push(TypeDiagnostic {
                                kind: TypeDiagnosticKind::TernaryCondNotBool { cond: ct },
                                span: *span,
                            });
                        }
                    }
                    if let (Some(tt), Some(et)) = (tt, et) {
                        if tt == et {
                            self.types.insert(*span, tt);
                        } else {
                            self.diagnostics.push(TypeDiagnostic {
                                kind: TypeDiagnosticKind::TernaryBranchMismatch {
                                    then: tt,
                                    else_: et,
                                },
                                span: *span,
                            });
                        }
                    }
                },
                Expr::Member {
                    base, field, span, ..
                } => {
                    if let Some(bt) = self.types.get(&base.span()).copied() {
                        // Dispatch on base kind: struct → field
                        // lookup; vector → swizzle. Anything else
                        // becomes InvalidSwizzle.
                        if let Some(entry) = match bt {
                            TypeKind::Struct(idx) => self.structs.get(idx as usize),
                            TypeKind::UniformBlock(idx) => self.uniform_blocks.get(idx as usize),
                            _ => None,
                        } {
                            let resolved = entry
                                .fields
                                .iter()
                                .enumerate()
                                .find(|(_, member)| &member.name == field);
                            match resolved {
                                Some((field_index, member)) => {
                                    self.types.insert(*span, member.ty);
                                    if let Some(array) = member.array {
                                        self.arrays.insert(*span, array);
                                    }
                                    if let Some(root) = structure_reference_root(base) {
                                        self.uses.project_structure(root, field_index as u32);
                                    }
                                },
                                None => {
                                    self.diagnostics.push(TypeDiagnostic {
                                        kind: TypeDiagnosticKind::UnknownStructField {
                                            struct_name: entry.name.clone(),
                                            field: field.clone(),
                                        },
                                        span: *span,
                                    });
                                },
                            }
                        } else {
                            match swizzle_result(bt, field) {
                                Some(result) => {
                                    self.types.insert(*span, result);
                                },
                                None => {
                                    self.diagnostics.push(TypeDiagnostic {
                                        kind: TypeDiagnosticKind::InvalidSwizzle {
                                            base: bt,
                                            field: field.clone(),
                                        },
                                        span: *span,
                                    });
                                },
                            }
                        }
                    }
                },
                Expr::Call {
                    callee, args, span, ..
                } => {
                    let arg_types: Option<Vec<TypeKind>> = args
                        .iter()
                        .map(|a| self.types.get(&a.span()).copied())
                        .collect();
                    let arg_types = match arg_types {
                        Some(v) => v,
                        None => return Walk::Continue,
                    };

                    // 1. Constructor.
                    if let Some(result) = constructor_result(callee, &arg_types, self.version) {
                        self.types.insert(*span, result);
                        return Walk::Continue;
                    }

                    // 1b. Struct constructor. `Foo(args)` builds
                    // a struct of type `Foo` when the arg types
                    // match the declared field types in order.
                    if let Some(&struct_idx) = self.struct_name_to_idx.get(callee) {
                        let entry = &self.structs[struct_idx as usize];
                        let field_kinds: Vec<TypeKind> =
                            entry.fields.iter().map(|field| field.ty).collect();
                        if arg_types == field_kinds {
                            self.types.insert(*span, TypeKind::Struct(struct_idx));
                            return Walk::Continue;
                        }
                        // Argument-list mismatch — reuse the
                        // CallSignatureMismatch diagnostic with a
                        // synthetic single candidate matching the
                        // struct's field types.
                        let synthetic = Signature {
                            params: field_kinds,
                            result: TypeKind::Struct(struct_idx),
                        };
                        self.diagnostics.push(TypeDiagnostic {
                            kind: TypeDiagnosticKind::CallSignatureMismatch {
                                name: callee.clone(),
                                candidates: vec![synthetic],
                                actual: arg_types,
                            },
                            span: *span,
                        });
                        return Walk::Continue;
                    }

                    // 2. Built-in registry.
                    match self.registry.lookup(callee, &arg_types) {
                        LookupOutcome::Match(sig)
                            if self.lookup(callee).is_none()
                                && args
                                    .iter()
                                    .all(|arg| !self.arrays.contains_key(&arg.span())) =>
                        {
                            self.types.insert(*span, sig.result);
                            return Walk::Continue;
                        },
                        LookupOutcome::Match(_) => {},
                        LookupOutcome::Mismatch(candidates)
                            if !self.user_functions.contains_key(callee) =>
                        {
                            self.diagnostics.push(TypeDiagnostic {
                                kind: TypeDiagnosticKind::CallSignatureMismatch {
                                    name: callee.clone(),
                                    candidates: candidates.to_vec(),
                                    actual: arg_types,
                                },
                                span: *span,
                            });
                            return Walk::Continue;
                        },
                        LookupOutcome::Mismatch(_) | LookupOutcome::Unknown => {},
                    }

                    self.resolve_user_call(callee, args, &arg_types, *span);
                },
                Expr::Index { base, index, span } => {
                    let array = self.arrays.get(&base.span()).copied();
                    let result = if array.is_some() {
                        self.types.get(&base.span()).copied()
                    } else {
                        self.types.get(&base.span()).and_then(|&kind| {
                            match ConstructorShape::of(kind)? {
                                ConstructorShape::Vector { element, .. } => Some(element),
                                _ => kind.matrix_column(),
                            }
                        })
                    };
                    if let (Some(result), Some(index_kind)) =
                        (result, self.types.get(&index.span()).copied())
                    {
                        if matches!(index_kind, TypeKind::Int | TypeKind::Uint) {
                            self.types.insert(*span, result);
                            if let Some(size) = array.and_then(ArrayExtent::fixed)
                                && let Some(index) = index
                                    .integer_literal()
                                    .and_then(|index| u32::try_from(index).ok())
                                && index < size
                            {
                                self.uses.limit_array_reference(base.span(), index + 1);
                            }
                        } else {
                            self.diagnostics.push(TypeDiagnostic {
                                kind: TypeDiagnosticKind::IndexTypeMismatch { index: index_kind },
                                span: index.span(),
                            });
                        }
                    }
                },
            }
        }
        Walk::Continue
    }
}

fn structure_reference_root(mut base: &Expr) -> Option<Span> {
    while let Expr::Member { base: parent, .. } = base {
        base = parent;
    }
    match base {
        Expr::Ident { span, .. } => Some(*span),
        _ => None,
    }
}
