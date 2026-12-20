use std::collections::{HashMap, HashSet};
use std::fmt;

mod constants;
mod stage_locations;
mod uniform_packing;

pub(crate) use constants::{ConstantBindings, lvalue_name, modified_name};

use crate::ast::{
    BinOp, Expr, ExternalDecl, ForInit, FunctionDef, GlobalDecl, LocalDecl, MAX_EXPR_NODES,
    PrecisionDecl, Stmt, TranslationUnit, TypeKind, UnaryOp,
};

fn slot_count_for(ty: TypeKind) -> u32 {
    match ty {
        TypeKind::Bool | TypeKind::Int | TypeKind::Uint | TypeKind::Float => 1,
        TypeKind::Vec2 | TypeKind::Vec3 | TypeKind::Vec4 => 1,
        TypeKind::Bvec2 | TypeKind::Bvec3 | TypeKind::Bvec4 => 1,
        TypeKind::Ivec2
        | TypeKind::Ivec3
        | TypeKind::Ivec4
        | TypeKind::Uvec2
        | TypeKind::Uvec3
        | TypeKind::Uvec4 => 1,
        TypeKind::Void => 0,
        TypeKind::Struct(_) => 1,
        _ => ty.matrix_dimensions().map_or(0, |(columns, _)| columns),
    }
}

use crate::span::{Span, line_column};
use crate::visit::{Visit, Visitor, Walk, walk_translation_unit};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ShaderStage {
    Vertex,
    Fragment,
}

#[derive(Debug, Clone, Copy)]
pub struct StageLocationLimits {
    pub vertex_attributes: u32,
    pub fragment_outputs: u32,
}

impl Default for StageLocationLimits {
    fn default() -> Self {
        Self {
            vertex_attributes: 16,
            fragment_outputs: 8,
        }
    }
}

impl StageLocationLimits {
    pub(crate) fn max_draw_buffers(self, version: u32) -> i32 {
        if version == 100 {
            1
        } else {
            i32::try_from(self.fragment_outputs).unwrap_or(i32::MAX)
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct UniformVectorLimits {
    pub vertex: u32,
    pub fragment: u32,
}

impl UniformVectorLimits {
    pub fn portable(version: u32) -> Self {
        if version == 100 {
            Self {
                vertex: 128,
                fragment: 16,
            }
        } else {
            Self {
                vertex: 256,
                fragment: 224,
            }
        }
    }

    fn for_stage(self, stage: ShaderStage) -> u32 {
        match stage {
            ShaderStage::Vertex => self.vertex,
            ShaderStage::Fragment => self.fragment,
        }
    }
}

pub fn validate(tu: &TranslationUnit, source: &str, stage: ShaderStage) -> ValidationResult {
    let check_result = crate::check::check_in_stage(tu, stage);
    validate_with_types(tu, source, stage, &check_result)
}

pub(crate) fn validate_with_types(
    tu: &TranslationUnit,
    source: &str,
    stage: ShaderStage,
    checked: &crate::check::CheckResult,
) -> ValidationResult {
    validate_with_limits(
        tu,
        source,
        stage,
        checked,
        crate::shader_constants::ShaderConstants::new(
            tu.effective_version(),
            StageLocationLimits::default(),
            UniformVectorLimits::portable(tu.effective_version()),
        )
        .limits,
    )
}

pub(crate) fn validate_with_limits(
    tu: &TranslationUnit,
    source: &str,
    stage: ShaderStage,
    checked: &crate::check::CheckResult,
    limits: crate::ContextShaderLimits,
) -> ValidationResult {
    let mut v = ValidatorVisitor::new(stage, checked, tu);
    walk_translation_unit(&mut v, tu);
    v.finalize(tu, source, limits)
}

#[derive(Debug, Default)]
pub struct ValidationResult {
    pub errors: Vec<WebGlDiagnostic>,
    pub warnings: Vec<WebGlDiagnostic>,
    pub info_log: String,
}

impl ValidationResult {
    pub fn num_errors(&self) -> usize {
        self.errors.len()
    }
    pub fn num_warnings(&self) -> usize {
        self.warnings.len()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WebGlDiagnostic {
    pub severity: Severity,
    pub kind: WebGlDiagnosticKind,
    pub span: Option<Span>,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WebGlDiagnosticKind {
    Recursion {
        cycle: Vec<String>,
    },
    DiscardOutsideFragment {
        function: String,
    },
    MainNotDefined,
    MainBadSignature {
        return_ty: TypeKind,
        param_count: usize,
    },
    ForLoopAppendixA {
        what: &'static str,
    },
    UnsupportedEssl100Loop {
        syntax: &'static str,
    },
    MixedLegacyFragmentOutputs,
    ReservedIdentifier {
        name: String,
        reason: &'static str,
    },
    ExpressionTooComplex {
        count: usize,
        limit: usize,
    },
    CallStackTooDeep {
        depth: usize,
        limit: usize,
    },
    PrecisionMissingForFloat {
        name: String,
        ty: TypeKind,
    },
    SwitchDiscriminantNotInt {
        actual: TypeKind,
    },
    CaseValueNotIntegerConstant,
    DuplicateCaseValue {
        value: i64,
    },
    IndirectArrayIndex,
    Essl300IntegerOperator,
    NonConstantTexelOffset,
    ConstWithoutInit {
        name: String,
    },
    ConstInitNotConstant {
        name: String,
    },
    ConstAssignment {
        name: String,
    },
    MissingReturnInNonVoidFunction {
        name: String,
    },
    ReturnTypeMismatch {
        expected: TypeKind,
        actual: TypeKind,
    },
    FunctionRedefinition {
        name: String,
    },
    AttributeInFragmentShader {
        name: String,
    },
    StageLocation {
        message: String,
    },
    PackingLimitExceeded {
        class: &'static str,
        used: u32,
        limit: u32,
    },
}

impl WebGlDiagnosticKind {
    fn message(&self) -> String {
        match self {
            WebGlDiagnosticKind::Recursion { cycle } => {
                format!("recursion not allowed: {}", cycle.join(" -> "))
            },
            WebGlDiagnosticKind::DiscardOutsideFragment { function } => {
                format!("`discard` is only allowed in fragment shaders (in `{function}`)")
            },
            WebGlDiagnosticKind::MainNotDefined => "no `main` function defined".to_string(),
            WebGlDiagnosticKind::MainBadSignature {
                return_ty,
                param_count,
            } => {
                format!(
                    "`main` must be `void main()`; got return type {return_ty:?} and {param_count} parameter(s)"
                )
            },
            WebGlDiagnosticKind::ForLoopAppendixA { what } => {
                format!("`for` loop does not match Appendix A restricted form: {what}")
            },
            WebGlDiagnosticKind::UnsupportedEssl100Loop { syntax } => {
                format!("`{syntax}` loops are disallowed for WebGL ESSL 1.00 (Appendix A)")
            },
            WebGlDiagnosticKind::MixedLegacyFragmentOutputs => {
                "a fragment shader may not write to both gl_FragColor and gl_FragData".into()
            },
            WebGlDiagnosticKind::ReservedIdentifier { name, reason } => {
                format!("identifier `{name}` is reserved ({reason})")
            },
            WebGlDiagnosticKind::ExpressionTooComplex { count, limit } => {
                format!("expression too complex: {count} nodes (limit {limit})")
            },
            WebGlDiagnosticKind::CallStackTooDeep { depth, limit } => {
                format!("call stack too deep: {depth} (limit {limit})")
            },
            WebGlDiagnosticKind::PrecisionMissingForFloat { name, ty } => {
                format!(
                    "no precision specified for `{name}` ({ty:?}); fragment shaders require a precision qualifier or a default set via `precision <q> float;`"
                )
            },
            WebGlDiagnosticKind::SwitchDiscriminantNotInt { actual } => {
                format!("`switch` discriminant must be `int`, got {actual:?}")
            },
            WebGlDiagnosticKind::CaseValueNotIntegerConstant => {
                "`case <value>:` value must be a literal integer constant".to_string()
            },
            WebGlDiagnosticKind::DuplicateCaseValue { value } => {
                format!("duplicate `case {value}:` label within the same switch")
            },
            WebGlDiagnosticKind::IndirectArrayIndex => {
                "array index must be a constant or a loop induction variable (ESSL 1.00 Appendix A)"
                    .to_string()
            },
            WebGlDiagnosticKind::Essl300IntegerOperator => {
                "integer remainder and bitwise operators require ESSL 300".into()
            },
            WebGlDiagnosticKind::NonConstantTexelOffset => {
                "a texel fetch offset must be a constant expression".into()
            },
            WebGlDiagnosticKind::ConstWithoutInit { name } => {
                format!("`const {name}` declared without an initializer")
            },
            WebGlDiagnosticKind::ConstInitNotConstant { name } => {
                format!("initializer for `const {name}` is not a constant expression")
            },
            WebGlDiagnosticKind::ConstAssignment { name } => {
                format!("cannot assign to `const` variable `{name}`")
            },
            WebGlDiagnosticKind::MissingReturnInNonVoidFunction { name } => {
                format!(
                    "function `{name}` has a non-void return type but its body does not end with a `return`"
                )
            },
            WebGlDiagnosticKind::ReturnTypeMismatch { expected, actual } => {
                format!("`return` expression has type {actual:?}, expected {expected:?}")
            },
            WebGlDiagnosticKind::FunctionRedefinition { name } => {
                format!("function `{name}` is redefined with the same parameter types")
            },
            WebGlDiagnosticKind::AttributeInFragmentShader { name } => {
                format!(
                    "`attribute {name}` declared in a fragment shader (attribute is vertex-only per ESSL §4.3.3)"
                )
            },
            WebGlDiagnosticKind::StageLocation { message } => message.clone(),
            WebGlDiagnosticKind::PackingLimitExceeded { class, used, limit } => {
                format!("too many {class} slots: need at least {used}, limit is {limit}")
            },
        }
    }
}

const MAX_CALL_STACK_DEPTH: usize = 16;

impl WebGlDiagnostic {
    pub fn render_log_line(&self, src: &str) -> String {
        let line = self.span.map(|s| line_column(src, s.start).0).unwrap_or(0);
        self.render_log_at(0, line)
    }

    fn render_log_at(&self, file: u32, line: u32) -> String {
        let severity = match self.severity {
            Severity::Error => "ERROR",
            Severity::Warning => "WARNING",
        };
        format!(
            "{severity}: {file}:{line}: {message}",
            message = self.kind.message()
        )
    }
}

impl fmt::Display for WebGlDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let severity = match self.severity {
            Severity::Error => "ERROR",
            Severity::Warning => "WARNING",
        };
        write!(f, "{severity}: {message}", message = self.kind.message())
    }
}

struct ValidatorVisitor<'tree> {
    stage: ShaderStage,
    current_function: Option<(&'tree str, Span)>,
    call_graph: HashMap<Span, HashSet<Span>>,
    resolved_calls: HashMap<Span, Span>,
    parameter_lengths: HashMap<Span, u32>,
    discard_sites: Vec<DiscardSite<'tree>>,
    main_info: Option<MainInfo>,
    for_loop_violations: Vec<(Span, &'static str)>,
    unsupported_loop_sites: Vec<(Span, &'static str)>,
    legacy_color_write: Option<Span>,
    legacy_data_write: Option<Span>,
    reserved_identifiers: Vec<(Span, String, &'static str)>,
    expr_depth: usize,
    expr_too_complex: Vec<(Span, usize)>,
    float_default_set: bool,
    precision_missing: Vec<(Span, String, TypeKind)>,
    types: HashMap<Span, TypeKind>,
    call_outputs: HashSet<Span>,
    switch_discriminant_bad: Vec<(Span, TypeKind)>,
    case_value_not_constant: Vec<Span>,
    case_duplicates: Vec<(Span, i64)>,
    switch_case_stack: Vec<HashSet<i64>>,
    version: Option<u32>,
    loop_var_stack: Vec<String>,
    indirect_index_sites: Vec<Span>,
    integer_operator_sites: Vec<Span>,
    nonconstant_texel_offsets: Vec<Span>,
    fragment_output_arrays: HashSet<&'tree str>,
    nonconstant_output_indices: Vec<Span>,
    const_without_init_named: Vec<(Span, String)>,
    const_init_not_constant_named: Vec<(Span, String)>,
    constant_bindings: ConstantBindings<'tree>,
    const_assignment_sites: Vec<(Span, String)>,
    missing_return_sites: Vec<(Span, String)>,
    current_return_ty: Option<TypeKind>,
    return_type_mismatch_sites: Vec<(Span, TypeKind, TypeKind)>,
    function_signatures: HashSet<(&'tree str, Vec<(TypeKind, Option<u32>)>)>,
    function_redefinition_sites: Vec<(Span, String)>,
    attribute_in_fragment_sites: Vec<(Span, String)>,
}

struct DiscardSite<'tree> {
    span: Span,
    function: &'tree str,
}

struct MainInfo {
    return_ty: TypeKind,
    param_count: usize,
}

impl<'tree> ValidatorVisitor<'tree> {
    fn is_essl_100(&self) -> bool {
        matches!(self.version, None | Some(100))
    }

    fn is_constant_index_expr(&self, e: &Expr) -> bool {
        match e {
            Expr::IntLit { .. } => true,
            Expr::Ident { name, .. } => {
                self.constant_bindings.contains(name)
                    || self.loop_var_stack.iter().any(|v| v == name)
            },
            Expr::Unary { expr, .. } => self.is_constant_index_expr(expr),
            Expr::Binary { lhs, rhs, .. } => {
                self.is_constant_index_expr(lhs) && self.is_constant_index_expr(rhs)
            },
            Expr::ArithmeticChain { first, steps, .. } => {
                self.is_constant_index_expr(first)
                    && steps
                        .iter()
                        .all(|step| self.is_constant_index_expr(&step.rhs))
            },
            Expr::Sequence { .. } => self.constant_bindings.is_initializer(e, &self.types),
            _ => false,
        }
    }

    fn new(
        stage: ShaderStage,
        checked: &crate::check::CheckResult,
        tu: &'tree TranslationUnit,
    ) -> Self {
        Self {
            stage,
            current_function: None,
            call_graph: HashMap::new(),
            resolved_calls: checked.functions.calls.clone(),
            parameter_lengths: checked.functions.param_lengths.clone(),
            discard_sites: Vec::new(),
            main_info: None,
            for_loop_violations: Vec::new(),
            unsupported_loop_sites: Vec::new(),
            legacy_color_write: None,
            legacy_data_write: None,
            reserved_identifiers: Vec::new(),
            expr_depth: 0,
            expr_too_complex: Vec::new(),
            float_default_set: false,
            precision_missing: Vec::new(),
            types: checked.types.clone(),
            call_outputs: checked.call_outputs.clone(),
            switch_discriminant_bad: Vec::new(),
            case_value_not_constant: Vec::new(),
            case_duplicates: Vec::new(),
            switch_case_stack: Vec::new(),
            version: tu.version,
            loop_var_stack: Vec::new(),
            indirect_index_sites: Vec::new(),
            integer_operator_sites: Vec::new(),
            nonconstant_texel_offsets: Vec::new(),
            fragment_output_arrays: tu
                .decls
                .iter()
                .filter_map(|decl| match decl {
                    ExternalDecl::Global(global)
                        if stage == ShaderStage::Fragment
                            && global.storage == crate::ast::StorageQualifier::Out
                            && global.array_length.is_some() =>
                    {
                        Some(global.name.as_str())
                    },
                    _ => None,
                })
                .collect(),
            nonconstant_output_indices: Vec::new(),
            const_without_init_named: Vec::new(),
            const_init_not_constant_named: Vec::new(),
            constant_bindings: ConstantBindings::new(tu),
            const_assignment_sites: Vec::new(),
            missing_return_sites: Vec::new(),
            current_return_ty: None,
            return_type_mismatch_sites: Vec::new(),
            function_signatures: HashSet::new(),
            function_redefinition_sites: Vec::new(),
            attribute_in_fragment_sites: Vec::new(),
        }
    }

    fn note_reserved_if_any(&mut self, name: &str, span: Span) {
        if let Some(reason) = reserved_reason(name) {
            self.reserved_identifiers
                .push((span, name.to_string(), reason));
        }
    }

    fn note_precision_missing_if_any(
        &mut self,
        name: &str,
        span: Span,
        ty: TypeKind,
        has_inline_precision: bool,
    ) {
        if self.stage != ShaderStage::Fragment {
            return;
        }
        if !is_float_family(ty) {
            return;
        }
        if has_inline_precision || self.float_default_set {
            return;
        }
        self.precision_missing.push((span, name.to_string(), ty));
    }

    fn note_const_initializer(&mut self, name: &str, span: Span, init: Option<&Expr>) {
        match init {
            None => self.const_without_init_named.push((span, name.into())),
            Some(init) if !self.constant_bindings.is_initializer(init, &self.types) => {
                self.const_init_not_constant_named.push((span, name.into()));
            },
            Some(_) => {},
        }
    }

    fn finalize(
        self,
        src: &TranslationUnit,
        source_text: &str,
        limits: crate::ContextShaderLimits,
    ) -> ValidationResult {
        let mut result = ValidationResult::default();
        stage_locations::check(src, self.stage, limits.locations, &mut result.errors);
        for span in self.nonconstant_output_indices {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::StageLocation {
                    message: "fragment output arrays require constant integral subscripts".into(),
                },
                span: Some(span),
            });
        }

        let user_fns: HashMap<Span, &str> = src
            .decls
            .iter()
            .filter_map(|d| match d {
                ExternalDecl::Function(f) => Some((f.name_span, f.name.as_str())),
                _ => None,
            })
            .collect();
        let cycles = find_cycles(&self.call_graph);
        for cycle in cycles {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::Recursion {
                    cycle: cycle
                        .iter()
                        .filter_map(|span| user_fns.get(span))
                        .map(|name| (*name).to_owned())
                        .collect(),
                },
                span: None,
            });
        }

        if self.stage == ShaderStage::Vertex {
            for site in self.discard_sites {
                result.errors.push(WebGlDiagnostic {
                    severity: Severity::Error,
                    kind: WebGlDiagnosticKind::DiscardOutsideFragment {
                        function: site.function.to_string(),
                    },
                    span: Some(site.span),
                });
            }
        }

        match self.main_info {
            None => result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::MainNotDefined,
                span: None,
            }),
            Some(info) => {
                if info.return_ty != TypeKind::Void || info.param_count != 0 {
                    result.errors.push(WebGlDiagnostic {
                        severity: Severity::Error,
                        kind: WebGlDiagnosticKind::MainBadSignature {
                            return_ty: info.return_ty,
                            param_count: info.param_count,
                        },
                        span: None,
                    });
                }
            },
        }

        for (span, what) in self.for_loop_violations {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::ForLoopAppendixA { what },
                span: Some(span),
            });
        }
        for (span, syntax) in self.unsupported_loop_sites {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::UnsupportedEssl100Loop { syntax },
                span: Some(span),
            });
        }
        if let (Some(color), Some(data)) = (self.legacy_color_write, self.legacy_data_write) {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::MixedLegacyFragmentOutputs,
                span: Some(if color.start > data.start {
                    color
                } else {
                    data
                }),
            });
        }

        for (span, name, reason) in self.reserved_identifiers {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::ReservedIdentifier { name, reason },
                span: Some(span),
            });
        }

        for (span, count) in self.expr_too_complex {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::ExpressionTooComplex {
                    count,
                    limit: MAX_EXPR_NODES,
                },
                span: Some(span),
            });
        }

        if cycles_were_empty(&result) {
            let depth = longest_user_call_depth(&self.call_graph);
            if depth > MAX_CALL_STACK_DEPTH {
                result.errors.push(WebGlDiagnostic {
                    severity: Severity::Error,
                    kind: WebGlDiagnosticKind::CallStackTooDeep {
                        depth,
                        limit: MAX_CALL_STACK_DEPTH,
                    },
                    span: None,
                });
            }
        }

        for (span, name, ty) in self.precision_missing {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::PrecisionMissingForFloat { name, ty },
                span: Some(span),
            });
        }

        for (span, actual) in self.switch_discriminant_bad {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::SwitchDiscriminantNotInt { actual },
                span: Some(span),
            });
        }

        for span in self.case_value_not_constant {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::CaseValueNotIntegerConstant,
                span: Some(span),
            });
        }

        for (span, value) in self.case_duplicates {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::DuplicateCaseValue { value },
                span: Some(span),
            });
        }

        for span in self.indirect_index_sites {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::IndirectArrayIndex,
                span: Some(span),
            });
        }
        for span in self.integer_operator_sites {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::Essl300IntegerOperator,
                span: Some(span),
            });
        }
        for span in self.nonconstant_texel_offsets {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::NonConstantTexelOffset,
                span: Some(span),
            });
        }

        for (span, name) in &self.const_without_init_named {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::ConstWithoutInit { name: name.clone() },
                span: Some(*span),
            });
        }
        for (span, name) in &self.const_init_not_constant_named {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::ConstInitNotConstant { name: name.clone() },
                span: Some(*span),
            });
        }

        for (span, name) in self.const_assignment_sites {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::ConstAssignment { name },
                span: Some(span),
            });
        }

        for (span, name) in self.missing_return_sites {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::MissingReturnInNonVoidFunction { name },
                span: Some(span),
            });
        }

        for (span, expected, actual) in self.return_type_mismatch_sites {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::ReturnTypeMismatch { expected, actual },
                span: Some(span),
            });
        }

        for (span, name) in self.function_redefinition_sites {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::FunctionRedefinition { name },
                span: Some(span),
            });
        }

        for (span, name) in self.attribute_in_fragment_sites {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::AttributeInFragmentShader { name },
                span: Some(span),
            });
        }

        let mut attr_slots: u32 = 0;
        let mut varying_slots: u32 = 0;
        let mut first_attr: Option<Span> = None;
        let mut first_varying: Option<Span> = None;
        for d in &src.decls {
            let ExternalDecl::Global(g) = d else { continue };
            let slots = slot_count_for(g.ty.kind).saturating_mul(g.array_length.unwrap_or(1));
            if slots == 0 {
                continue;
            }
            match g.storage {
                crate::ast::StorageQualifier::Attribute => {
                    attr_slots = attr_slots.saturating_add(slots);
                    first_attr.get_or_insert(g.span);
                },
                crate::ast::StorageQualifier::Varying => {
                    varying_slots = varying_slots.saturating_add(slots);
                    first_varying.get_or_insert(g.span);
                },
                crate::ast::StorageQualifier::In if self.stage == ShaderStage::Vertex => {
                    attr_slots = attr_slots.saturating_add(slots);
                    first_attr.get_or_insert(g.span);
                },
                crate::ast::StorageQualifier::In => {
                    varying_slots = varying_slots.saturating_add(slots);
                    first_varying.get_or_insert(g.span);
                },
                crate::ast::StorageQualifier::Out if self.stage == ShaderStage::Vertex => {
                    varying_slots = varying_slots.saturating_add(slots);
                    first_varying.get_or_insert(g.span);
                },
                _ => {},
            }
        }
        if src.effective_version() == 100
            && attr_slots > limits.locations.vertex_attributes
            && self.stage == ShaderStage::Vertex
        {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::PackingLimitExceeded {
                    class: "attribute",
                    used: attr_slots,
                    limit: limits.locations.vertex_attributes,
                },
                span: first_attr,
            });
        }
        if varying_slots > limits.varying_vectors {
            result.errors.push(WebGlDiagnostic {
                severity: Severity::Error,
                kind: WebGlDiagnosticKind::PackingLimitExceeded {
                    class: "varying",
                    used: varying_slots,
                    limit: limits.varying_vectors,
                },
                span: first_varying,
            });
        }
        result.errors.extend(uniform_packing::check(
            src,
            self.stage,
            limits.uniforms.for_stage(self.stage),
        ));

        let mut lines: Vec<String> = result
            .errors
            .iter_mut()
            .chain(result.warnings.iter_mut())
            .map(|diagnostic| {
                let location = diagnostic
                    .span
                    .and_then(|span| src.source_map.location(span.start));
                diagnostic.span = diagnostic.span.map(|span| src.source_map.original(span));
                match location {
                    Some(at) => diagnostic.render_log_at(at.file, at.line),
                    None => diagnostic.render_log_line(source_text),
                }
            })
            .collect();
        if !lines.is_empty() {
            lines.push(String::new());
        }
        result.info_log = lines.join("\n");
        result
    }
}

impl<'tree> Visitor<'tree> for ValidatorVisitor<'tree> {
    fn visit_struct_decl(&mut self, s: &'tree crate::ast::StructDecl, visit: Visit) -> Walk {
        if visit == Visit::Pre && s.span != crate::ast::DEPTH_RANGE_DECL {
            if let (Some(name), Some(span)) = (&s.name, s.name_span) {
                let authored = name
                    .strip_prefix("$struct_")
                    .and_then(|scoped| scoped.split_once('_'))
                    .map_or(name.as_str(), |(_, name)| name);
                self.note_reserved_if_any(authored, span);
            }
            for field in &s.fields {
                self.note_reserved_if_any(&field.name, field.name_span);
            }
        }
        Walk::Continue
    }

    fn visit_function_prototype(
        &mut self,
        f: &'tree crate::ast::FunctionPrototype,
        visit: Visit,
    ) -> Walk {
        if visit == Visit::Pre {
            self.note_reserved_if_any(&f.name, f.name_span);
            for param in f.params.iter().filter(|param| !param.name.is_empty()) {
                self.note_reserved_if_any(&param.name, param.span);
            }
        }
        Walk::Continue
    }

    fn visit_function_def(&mut self, fd: &'tree FunctionDef, visit: Visit) -> Walk {
        match visit {
            Visit::Pre => {
                self.current_function = Some((fd.name.as_str(), fd.name_span));
                if fd.name == "main" {
                    self.main_info = Some(MainInfo {
                        return_ty: fd.return_ty.kind,
                        param_count: fd.params.len(),
                    });
                }
                self.call_graph.entry(fd.name_span).or_default();
                self.note_reserved_if_any(&fd.name, fd.name_span);
                for p in &fd.params {
                    if !p.name.is_empty() {
                        self.note_reserved_if_any(&p.name, p.span);
                        self.constant_bindings.bind_parameter(&p.name, p.is_const);
                    }
                }
                if fd.return_ty.kind != TypeKind::Void && !body_definitely_returns(&fd.body.stmts) {
                    self.missing_return_sites.push((fd.span, fd.name.clone()));
                }
                self.current_return_ty = Some(fd.return_ty.kind);
                if fd.name != "main" {
                    let params = fd
                        .params
                        .iter()
                        .map(|p| (p.ty.kind, self.parameter_lengths.get(&p.span).copied()))
                        .collect();
                    if !self.function_signatures.insert((&fd.name, params)) {
                        self.function_redefinition_sites
                            .push((fd.span, fd.name.clone()));
                    }
                }
            },
            Visit::Post => {
                self.current_function = None;
                self.current_return_ty = None;
            },
            Visit::In => {},
        }
        Walk::Continue
    }

    fn visit_scope(&mut self, visit: Visit) {
        match visit {
            Visit::Pre => self.constant_bindings.push(),
            Visit::Post => self.constant_bindings.pop(),
            Visit::In => {},
        }
    }

    fn visit_uniform_block(
        &mut self,
        block: &'tree crate::ast::UniformBlockDecl,
        visit: Visit,
    ) -> Walk {
        if visit == Visit::Pre {
            self.note_reserved_if_any(&block.name, block.name_span);
            if let Some(instance) = &block.instance {
                self.note_reserved_if_any(&instance.name, instance.name_span);
            }
            for member in &block.members {
                let field = &member.field;
                self.note_reserved_if_any(&field.name, field.name_span);
                self.note_precision_missing_if_any(
                    &field.name,
                    field.name_span,
                    field.ty.kind,
                    field.precision.is_some(),
                );
            }
        }
        Walk::Continue
    }

    fn visit_global_decl(&mut self, g: &'tree GlobalDecl, visit: Visit) -> Walk {
        let is_const = g.storage == crate::ast::StorageQualifier::Const;
        if visit == Visit::Pre {
            if is_const {
                self.note_const_initializer(&g.name, g.name_span, g.init.as_ref());
            }
            self.note_reserved_if_any(&g.name, g.name_span);
            self.note_precision_missing_if_any(
                &g.name,
                g.name_span,
                g.ty.kind,
                g.precision.is_some(),
            );
            if self.stage == ShaderStage::Fragment
                && g.storage == crate::ast::StorageQualifier::Attribute
            {
                self.attribute_in_fragment_sites
                    .push((g.span, g.name.clone()));
            }
        } else if visit == Visit::Post {
            self.constant_bindings.bind(&g.name, is_const);
        }
        Walk::Continue
    }

    fn visit_local_decl(&mut self, d: &'tree LocalDecl, visit: Visit) -> Walk {
        if visit == Visit::Pre {
            self.note_reserved_if_any(&d.name, d.name_span);
            self.note_precision_missing_if_any(
                &d.name,
                d.name_span,
                d.ty.kind,
                d.precision.is_some(),
            );
            if d.is_const {
                self.note_const_initializer(&d.name, d.name_span, d.init.as_ref());
            }
        } else if visit == Visit::Post {
            self.constant_bindings.bind(&d.name, d.is_const);
        }
        Walk::Continue
    }

    fn visit_precision_decl(&mut self, p: &'tree PrecisionDecl, visit: Visit) -> Walk {
        if visit == Visit::Pre && p.ty.kind == TypeKind::Float {
            self.float_default_set = true;
        }
        Walk::Continue
    }

    fn visit_expr(&mut self, e: &'tree Expr, visit: Visit) -> Walk {
        match visit {
            Visit::Pre => {
                if self.expr_depth == 0 {
                    let count = count_expr_nodes(e);
                    if count > MAX_EXPR_NODES {
                        self.expr_too_complex.push((e.span(), count));
                    }
                }
                self.expr_depth += 1;
                if let Expr::Call { callee, args, .. } = e {
                    if self.version == Some(300)
                        && callee == "texelFetchOffset"
                        && let [_, _, _, offset] = args.as_slice()
                        && !self.constant_bindings.is_initializer(offset, &self.types)
                    {
                        self.nonconstant_texel_offsets.push(offset.span());
                    }
                    if let Some((_, caller)) = self.current_function
                        && let Some(&definition) = self.resolved_calls.get(&e.span())
                    {
                        self.call_graph
                            .entry(caller)
                            .or_default()
                            .insert(definition);
                    }
                }
                if self.is_essl_100() {
                    if matches!(
                        e,
                        Expr::Binary {
                            op: BinOp::Rem
                                | BinOp::Shl
                                | BinOp::Shr
                                | BinOp::BitAnd
                                | BinOp::BitOr
                                | BinOp::BitXor,
                            ..
                        } | Expr::Unary {
                            op: UnaryOp::BitNot,
                            ..
                        }
                    ) {
                        self.integer_operator_sites.push(e.span());
                    }
                    if let Expr::ArithmeticChain { steps, .. } = e {
                        self.integer_operator_sites.extend(
                            steps
                                .iter()
                                .filter(|step| step.op == BinOp::Rem)
                                .map(|step| step.span),
                        );
                    }
                    if let Expr::Index { index, .. } = e {
                        if !self.is_constant_index_expr(index) {
                            self.indirect_index_sites.push(index.span());
                        }
                    }
                }
                if let Some(name) = modified_name(e, &self.call_outputs) {
                    if self.constant_bindings.is_read_only(name) {
                        self.const_assignment_sites.push((e.span(), name.into()));
                    }
                    match name {
                        "gl_FragColor" => {
                            self.legacy_color_write.get_or_insert(e.span());
                        },
                        crate::ast::LEGACY_FRAG_DATA_ZERO | "gl_FragData" => {
                            self.legacy_data_write.get_or_insert(e.span());
                        },
                        _ => {},
                    }
                }
                if let Expr::Index { base, index, .. } = e
                    && let Expr::Ident { name, .. } = base.as_ref()
                    && self.fragment_output_arrays.contains(name.as_str())
                    && !self.constant_bindings.shadows_global(name)
                    && !self.constant_bindings.is_initializer(index, &self.types)
                {
                    self.nonconstant_output_indices.push(index.span());
                }
            },
            Visit::Post => {
                self.expr_depth -= 1;
            },
            Visit::In => {},
        }
        Walk::Continue
    }

    fn visit_stmt(&mut self, s: &'tree Stmt, visit: Visit) -> Walk {
        match visit {
            Visit::Pre => match s {
                Stmt::Discard { span } => {
                    if let Some((fname, _)) = self.current_function {
                        self.discard_sites.push(DiscardSite {
                            span: *span,
                            function: fname,
                        });
                    }
                },
                Stmt::Return {
                    value: Some(e),
                    span,
                } => {
                    if let (Some(expected), Some(actual)) =
                        (self.current_return_ty, self.types.get(&e.span()).copied())
                    {
                        if expected != TypeKind::Void && expected != actual {
                            self.return_type_mismatch_sites
                                .push((*span, expected, actual));
                        }
                    }
                },
                Stmt::For { span, init, .. } => {
                    if self.is_essl_100()
                        && let Some(what) = check_for_appendix_a(s)
                    {
                        self.for_loop_violations.push((*span, what));
                    }
                    if let ForInit::Decl(d) = init {
                        self.loop_var_stack.push(d.name.clone());
                    } else {
                        self.loop_var_stack.push(String::new());
                    }
                },
                Stmt::While { span, .. } if self.is_essl_100() => {
                    self.unsupported_loop_sites.push((*span, "while"));
                },
                Stmt::Do { span, .. } if self.is_essl_100() => {
                    self.unsupported_loop_sites.push((*span, "do-while"));
                },
                Stmt::Switch {
                    discriminant, span, ..
                } => {
                    if let Some(ty) = self.types.get(&discriminant.span()).copied() {
                        if ty != TypeKind::Int {
                            self.switch_discriminant_bad.push((*span, ty));
                        }
                    }
                    self.switch_case_stack.push(HashSet::new());
                },
                Stmt::Case { value, span } => {
                    let int_value = match value {
                        Expr::IntLit { value, .. } => Some(*value),
                        _ => None,
                    };
                    match int_value {
                        Some(v) => {
                            if let Some(set) = self.switch_case_stack.last_mut() {
                                if !set.insert(v) {
                                    self.case_duplicates.push((*span, v));
                                }
                            }
                        },
                        None => {
                            self.case_value_not_constant.push(*span);
                        },
                    }
                },
                _ => {},
            },
            Visit::Post => {
                if matches!(s, Stmt::Switch { .. }) {
                    self.switch_case_stack.pop();
                }
                if matches!(s, Stmt::For { .. }) {
                    self.loop_var_stack.pop();
                }
            },
            Visit::In => {},
        }
        Walk::Continue
    }
}

fn check_for_appendix_a(stmt: &Stmt) -> Option<&'static str> {
    let Stmt::For {
        init, cond, step, ..
    } = stmt
    else {
        return None;
    };

    let loop_var: &str = match init {
        ForInit::Decl(d) => {
            if d.array_length.is_some() || !matches!(d.ty.kind, TypeKind::Int | TypeKind::Float) {
                return Some("loop variable must be `int` or `float`");
            }
            if d.init.is_none() {
                return Some("loop variable must have an initializer");
            }
            d.name.as_str()
        },
        ForInit::DeclList(_) => return Some("for-init must declare exactly one loop variable"),
        ForInit::Empty => return Some("missing loop variable declaration"),
        ForInit::Expr(_) => {
            return Some("loop variable must be declared inside the for-init");
        },
    };

    match cond {
        None => return Some("missing loop condition"),
        Some(Expr::Binary { op, lhs, rhs, .. }) => {
            let is_comparison = matches!(
                op,
                BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne
            );
            if !is_comparison {
                return Some("loop condition operator must be `<`, `<=`, `>`, `>=`, `==`, or `!=`");
            }
            let lhs_is_var = matches!(
                lhs.as_ref(),
                Expr::Ident { name, .. } if name == loop_var
            );
            let rhs_is_var = matches!(
                rhs.as_ref(),
                Expr::Ident { name, .. } if name == loop_var
            );
            if !lhs_is_var && !rhs_is_var {
                return Some("loop condition must reference the loop variable");
            }
        },
        Some(_) => return Some("loop condition must be a comparison expression"),
    }

    match step {
        None => return Some("missing loop step expression"),
        Some(e) => {
            let updates_loop_var = match e {
                Expr::Unary { op, expr, .. } => {
                    matches!(
                        op,
                        UnaryOp::PreInc | UnaryOp::PreDec | UnaryOp::PostInc | UnaryOp::PostDec
                    ) && matches!(
                        expr.as_ref(),
                        Expr::Ident { name, .. } if name == loop_var
                    )
                },
                Expr::Assign { lhs, .. } => matches!(
                    lhs.as_ref(),
                    Expr::Ident { name, .. } if name == loop_var
                ),
                _ => false,
            };
            if !updates_loop_var {
                return Some("loop step must update the loop variable");
            }
        },
    }

    None
}

fn count_expr_nodes(e: &Expr) -> usize {
    1 + match e {
        Expr::IntLit { .. }
        | Expr::UintLit { .. }
        | Expr::FloatLit { .. }
        | Expr::BoolLit { .. }
        | Expr::Ident { .. } => 0,
        Expr::Binary { lhs, rhs, .. } | Expr::Assign { lhs, rhs, .. } => {
            count_expr_nodes(lhs) + count_expr_nodes(rhs)
        },
        Expr::ArithmeticChain { first, steps, .. } => {
            count_expr_nodes(first)
                + steps
                    .iter()
                    .map(|step| count_expr_nodes(&step.rhs))
                    .sum::<usize>()
                + steps.len()
                - 1
        },
        Expr::Sequence { operands, .. } => {
            operands.iter().map(count_expr_nodes).sum::<usize>() + operands.len().saturating_sub(2)
        },
        Expr::Unary { expr, .. } => count_expr_nodes(expr),
        Expr::Member { base, .. } => count_expr_nodes(base),
        Expr::Index { base, index, .. } => count_expr_nodes(base) + count_expr_nodes(index),
        Expr::Ternary {
            cond, then, else_, ..
        } => count_expr_nodes(cond) + count_expr_nodes(then) + count_expr_nodes(else_),
        Expr::Call { args, .. } => args.iter().map(count_expr_nodes).sum::<usize>(),
    }
}

fn cycles_were_empty(r: &ValidationResult) -> bool {
    !r.errors
        .iter()
        .any(|d| matches!(d.kind, WebGlDiagnosticKind::Recursion { .. }))
}

fn longest_user_call_depth(graph: &HashMap<Span, HashSet<Span>>) -> usize {
    let mut memo = HashMap::new();
    graph
        .keys()
        .copied()
        .map(|node| depth_of(node, graph, &mut memo))
        .max()
        .unwrap_or(0)
}

fn depth_of(
    node: Span,
    graph: &HashMap<Span, HashSet<Span>>,
    memo: &mut HashMap<Span, usize>,
) -> usize {
    if let Some(&depth) = memo.get(&node) {
        return depth;
    }
    let best_child = graph
        .get(&node)
        .into_iter()
        .flatten()
        .copied()
        .map(|child| depth_of(child, graph, memo))
        .max()
        .unwrap_or(0);
    let depth = 1 + best_child;
    memo.insert(node, depth);
    depth
}

fn body_definitely_returns(stmts: &[Stmt]) -> bool {
    match stmts.last() {
        Some(s) => stmt_path_returns(s),
        None => false,
    }
}

fn stmt_path_returns(s: &Stmt) -> bool {
    match s {
        Stmt::Return { value: Some(_), .. } => true,
        Stmt::Discard { .. } => true,
        Stmt::Block(b) => body_definitely_returns(&b.stmts),
        Stmt::If {
            then,
            else_: Some(else_),
            ..
        } => stmt_path_returns(then) && stmt_path_returns(else_),
        _ => false,
    }
}

fn is_float_family(ty: TypeKind) -> bool {
    matches!(
        ty,
        TypeKind::Float | TypeKind::Vec2 | TypeKind::Vec3 | TypeKind::Vec4
    ) || ty.matrix_dimensions().is_some()
}

fn reserved_reason(name: &str) -> Option<&'static str> {
    if name.starts_with("gl_") {
        return Some("starts with `gl_`");
    }
    if name.starts_with("webgl_") {
        return Some("starts with `webgl_`");
    }
    if name.starts_with("_webgl_") {
        return Some("starts with `_webgl_`");
    }
    if name.contains("__") {
        return Some("contains `__`");
    }
    if FUTURE_RESERVED.binary_search(&name).is_ok() {
        return Some("reserved for future use by ESSL §3.6");
    }
    None
}

const FUTURE_RESERVED: &[&str] = &[
    "active",
    "asm",
    "cast",
    "class",
    "common",
    "double",
    "dvec2",
    "dvec3",
    "dvec4",
    "enum",
    "extern",
    "external",
    "fixed",
    "fvec2",
    "fvec3",
    "fvec4",
    "goto",
    "half",
    "hvec2",
    "hvec3",
    "hvec4",
    "inline",
    "input",
    "interface",
    "long",
    "namespace",
    "noinline",
    "output",
    "packed",
    "partition",
    "public",
    "sampler1D",
    "sampler1DShadow",
    "sampler2DRect",
    "sampler2DRectShadow",
    "sampler2DShadow",
    "sampler3D",
    "sampler3DRect",
    "short",
    "sizeof",
    "static",
    "superp",
    "template",
    "this",
    "typedef",
    "union",
    "unsigned",
    "using",
    "volatile",
];

#[derive(Clone, Copy, PartialEq)]
enum Color {
    White,
    Gray,
    Black,
}

fn find_cycles(graph: &HashMap<Span, HashSet<Span>>) -> Vec<Vec<Span>> {
    let mut color = HashMap::new();
    let mut cycles = Vec::new();
    let mut path = Vec::new();
    for start in graph.keys().copied() {
        if color.get(&start).copied().unwrap_or(Color::White) == Color::White {
            dfs(start, graph, &mut color, &mut path, &mut cycles);
        }
    }
    cycles
}

fn dfs(
    node: Span,
    graph: &HashMap<Span, HashSet<Span>>,
    color: &mut HashMap<Span, Color>,
    path: &mut Vec<Span>,
    cycles: &mut Vec<Vec<Span>>,
) {
    color.insert(node, Color::Gray);
    path.push(node);
    if let Some(callees) = graph.get(&node) {
        for callee in callees.iter().copied() {
            match color.get(&callee).copied().unwrap_or(Color::White) {
                Color::Gray => {
                    if let Some(from) = path.iter().position(|n| *n == callee) {
                        let mut cycle = path[from..].to_vec();
                        cycle.push(callee);
                        cycles.push(cycle);
                    }
                },
                Color::White => dfs(callee, graph, color, path, cycles),
                Color::Black => {},
            }
        }
    }
    path.pop();
    color.insert(node, Color::Black);
}
