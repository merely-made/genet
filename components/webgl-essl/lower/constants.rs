/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Fold ESSL initializers with Naga's GLSL constant evaluator. Only folded
//! literal and composite values cross into the shader's SPIR-V module.

use std::collections::HashMap;

use naga::proc::{ConstantEvaluator, ExpressionKindTracker, Layouter};
use naga::{BinaryOperator, Expression, Handle, Literal, Module, Span as NagaSpan, UnaryOperator};
use rspirv::spirv::{StorageClass, Word};

use crate::ast::{
    BinOp, Expr, ExternalDecl, FunctionDef, GlobalDecl, LocalDecl, StorageQualifier, StructDecl,
    TranslationUnit, TypeKind, UnaryOp,
};
use crate::shader_constants::ShaderConstants;
use crate::span::Span;
use crate::visit::{Visit, Visitor, Walk, walk_translation_unit};

use super::{Ctx, LoweringError, VariableBinding, logical_array_type, spv_type_for_kind};

mod calls;
mod types;

type Folded = Handle<Expression>;
type FoldResult<T = Folded> = Result<T, String>;

struct Folder<'tree> {
    module: Module,
    tracker: ExpressionKindTracker,
    layout: Layouter,
    bindings: HashMap<&'tree str, Folded>,
    structs: Vec<&'tree StructDecl>,
    types: &'tree HashMap<Span, TypeKind>,
    version: u32,
    builtin_constants: ShaderConstants,
}

pub(super) fn lower_globals(ctx: &mut Ctx, tu: &TranslationUnit) -> Result<(), LoweringError> {
    let mut folder = Folder::new(tu, ctx.types, ctx.builtin_constants);
    for decl in &tu.decls {
        let ExternalDecl::Global(decl) = decl else {
            continue;
        };
        if !matches!(
            decl.storage,
            StorageQualifier::None | StorageQualifier::Const
        ) {
            continue;
        }
        let initializer = if let Some(expr) = &decl.init {
            if decl.array_length.is_some() {
                return Err(LoweringError::UnsupportedShape {
                    what: format!(
                        "initializer for global array `{}` is not lowered",
                        decl.name
                    ),
                });
            }
            let folded = folder
                .fold(expr)
                .map_err(|message| LoweringError::UnsupportedShape {
                    what: format!(
                        "could not evaluate initializer for `{}`: {message}",
                        decl.name
                    ),
                })?;
            let value = folder.emit(ctx, folded, decl.ty.kind).map_err(|message| {
                LoweringError::UnsupportedShape {
                    what: format!("could not emit initializer for `{}`: {message}", decl.name),
                }
            })?;
            if decl.storage == StorageQualifier::Const {
                folder.bindings.insert(&decl.name, folded);
            }
            Some(value)
        } else {
            None
        };
        if decl.storage == StorageQualifier::Const {
            let value = initializer.ok_or_else(|| LoweringError::UnsupportedShape {
                what: format!("constant `{}` needs a compile-time initializer", decl.name),
            })?;
            ctx.global_constants.insert(decl.name.clone(), value);
        } else {
            lower_private_variable(ctx, decl, initializer)?;
        }
    }
    Ok(())
}

fn lower_private_variable(
    ctx: &mut Ctx,
    decl: &GlobalDecl,
    initializer: Option<Word>,
) -> Result<(), LoweringError> {
    let kind = decl.ty.kind;
    let unsupported = || LoweringError::UnsupportedShape {
        what: format!("private variable `{}` cannot have type {kind:?}", decl.name),
    };
    if kind == TypeKind::Void || kind.sampler_type().is_some() {
        return Err(unsupported());
    }
    let element_type = spv_type_for_kind(ctx, kind).ok_or_else(unsupported)?;
    let pointee_type = if let Some(count) = decl.array_length {
        logical_array_type(ctx, element_type, count)
    } else {
        element_type
    };
    // Private storage belongs to one vertex, fragment or compute invocation.
    // In capture compute, each invocation runs exactly one vertex body.
    let storage = StorageClass::Private;
    let pointer = ctx.b.type_pointer(None, storage, pointee_type);
    let var = ctx.b.variable(pointer, None, storage, initializer);
    ctx.b.name(var, &decl.name);
    ctx.private_globals.insert(
        decl.name.clone(),
        VariableBinding {
            var,
            pointee_type,
            kind,
            array_length: decl.array_length,
            storage,
        },
    );
    Ok(())
}

/// Resolve GLSL constant expressions before assigning byte offsets or
/// allocating bindings for named blocks. Dimensions are not host values.
pub(crate) fn fold_interface_dimensions(
    tu: &TranslationUnit,
    types: &HashMap<Span, TypeKind>,
    builtin_constants: ShaderConstants,
) -> Result<HashMap<Span, u32>, LoweringError> {
    let has_dimensions = tu.decls.iter().any(|declaration| match declaration {
        ExternalDecl::Struct(declaration) => declaration
            .fields
            .iter()
            .any(|field| field.array_length.is_some()),
        ExternalDecl::UniformBlock(block) => {
            block
                .instance
                .as_ref()
                .is_some_and(|instance| instance.array_length.is_some())
                || block
                    .members
                    .iter()
                    .any(|member| member.field.array_length.is_some())
        },
        _ => false,
    });
    if !has_dimensions {
        return Ok(HashMap::new());
    }
    let mut folder = Folder::new(tu, types, builtin_constants);
    let mut dimensions = HashMap::new();
    for declaration in &tu.decls {
        match declaration {
            ExternalDecl::Global(global) if global.storage == StorageQualifier::Const => {
                if let Some(expression) = &global.init
                    && let Ok(value) = folder.fold(expression)
                {
                    folder.bindings.insert(&global.name, value);
                }
            },
            ExternalDecl::Struct(decl) => {
                for field in &decl.fields {
                    folder.record_dimension(&field.array_length, &mut dimensions)?;
                }
            },
            ExternalDecl::UniformBlock(block) => {
                for member in &block.members {
                    folder.record_dimension(&member.field.array_length, &mut dimensions)?;
                }
                if let Some(instance) = &block.instance {
                    folder.record_dimension(&instance.array_length, &mut dimensions)?;
                }
            },
            _ => {},
        }
    }
    Ok(dimensions)
}

pub(super) fn interface_indices(
    tu: &TranslationUnit,
    types: &HashMap<Span, TypeKind>,
    builtin_constants: ShaderConstants,
) -> HashMap<Span, i64> {
    let mut visitor = ScopedConstants::new(tu, types, builtin_constants, false);
    walk_translation_unit(&mut visitor, tu);
    visitor.indices
}

pub(crate) fn fold_call_array_lengths(
    tu: &TranslationUnit,
    types: &HashMap<Span, TypeKind>,
    builtin_constants: ShaderConstants,
) -> HashMap<Span, u32> {
    let mut visitor = ScopedConstants::new(tu, types, builtin_constants, true);
    walk_translation_unit(&mut visitor, tu);
    visitor.array_lengths
}

pub(super) fn local_arrays(
    tu: &TranslationUnit,
    types: &HashMap<Span, TypeKind>,
    builtin_constants: ShaderConstants,
) -> LocalArrays {
    let mut visitor = ScopedConstants::new(tu, types, builtin_constants, true);
    walk_translation_unit(&mut visitor, tu);
    LocalArrays {
        lengths: visitor.array_lengths,
        indices: visitor.indices,
    }
}

pub(super) struct LocalArrays {
    pub(super) lengths: HashMap<Span, u32>,
    pub(super) indices: HashMap<Span, i64>,
}

struct ScopedConstants<'tree> {
    folder: Folder<'tree>,
    scopes: Vec<HashMap<&'tree str, Folded>>,
    record_lengths: bool,
    indices: HashMap<Span, i64>,
    array_lengths: HashMap<Span, u32>,
}

impl<'tree> ScopedConstants<'tree> {
    fn record_array_length(&mut self, length: Option<&Expr>) {
        if self.record_lengths
            && let Some(length) = length
            && let Some(size) = self.folder.array_length(length)
        {
            self.array_lengths.insert(length.span(), size);
        }
    }

    fn new(
        tu: &'tree TranslationUnit,
        types: &'tree HashMap<Span, TypeKind>,
        builtin_constants: ShaderConstants,
        record_lengths: bool,
    ) -> Self {
        Self {
            folder: Folder::new(tu, types, builtin_constants),
            scopes: Vec::new(),
            record_lengths,
            indices: HashMap::new(),
            array_lengths: HashMap::new(),
        }
    }

    fn bind(&mut self, name: &'tree str, init: Option<&Expr>) {
        let value = init.and_then(|value| self.folder.fold(value).ok());
        if let Some(value) = value {
            self.folder.bindings.insert(name, value);
        } else {
            self.folder.bindings.remove(name);
        }
    }
}

impl<'tree> Visitor<'tree> for ScopedConstants<'tree> {
    fn visit_scope(&mut self, visit: Visit) {
        match visit {
            Visit::Pre => self.scopes.push(self.folder.bindings.clone()),
            Visit::Post => self.folder.bindings = self.scopes.pop().expect("index scope"),
            Visit::In => {},
        }
    }

    fn visit_function_prototype(
        &mut self,
        prototype: &'tree crate::ast::FunctionPrototype,
        visit: Visit,
    ) -> Walk {
        if visit == Visit::Pre {
            for param in &prototype.params {
                self.record_array_length(param.array_length.as_ref());
            }
        }
        Walk::Continue
    }

    fn visit_struct_decl(&mut self, structure: &'tree StructDecl, visit: Visit) -> Walk {
        if visit == Visit::Pre {
            for field in &structure.fields {
                self.record_array_length(field.array_length.as_ref());
            }
        }
        Walk::Continue
    }

    fn visit_function_def(&mut self, function: &'tree FunctionDef, visit: Visit) -> Walk {
        if visit == Visit::Pre {
            for parameter in &function.params {
                self.record_array_length(parameter.array_length.as_ref());
                self.bind(&parameter.name, None);
            }
        }
        Walk::Continue
    }

    fn visit_global_decl(&mut self, declaration: &'tree GlobalDecl, visit: Visit) -> Walk {
        if visit == Visit::Post && declaration.storage == StorageQualifier::Const {
            self.bind(&declaration.name, declaration.init.as_ref());
        }
        Walk::Continue
    }

    fn visit_local_decl(&mut self, declaration: &'tree LocalDecl, visit: Visit) -> Walk {
        if visit == Visit::Post {
            self.record_array_length(declaration.array_length.as_ref());
            self.bind(
                &declaration.name,
                declaration.init.as_ref().filter(|_| declaration.is_const),
            );
        }
        Walk::Continue
    }

    fn visit_expr(&mut self, expression: &'tree Expr, visit: Visit) -> Walk {
        if visit == Visit::Post
            && let Expr::Index { index, .. } = expression
            && let Ok(value) = self.folder.fold(index)
            && let Ok(literal) = self.folder.literal(value)
        {
            let value = match literal {
                Literal::U32(value) => Some(i64::from(value)),
                Literal::I32(value) => Some(i64::from(value)),
                _ => None,
            };
            if let Some(value) = value {
                self.indices.insert(index.span(), value);
            }
        }
        Walk::Continue
    }
}

impl<'tree> Folder<'tree> {
    fn new(
        tu: &'tree TranslationUnit,
        types: &'tree HashMap<Span, TypeKind>,
        builtin_constants: ShaderConstants,
    ) -> Self {
        Self {
            module: Module::default(),
            tracker: ExpressionKindTracker::new(),
            layout: Layouter::default(),
            bindings: HashMap::new(),
            structs: tu
                .decls
                .iter()
                .filter_map(|decl| match decl {
                    ExternalDecl::Struct(decl) => Some(decl),
                    _ => None,
                })
                .collect(),
            types,
            version: tu.effective_version(),
            builtin_constants,
        }
    }

    fn record_dimension(
        &mut self,
        expression: &Option<Expr>,
        dimensions: &mut HashMap<Span, u32>,
    ) -> Result<(), LoweringError> {
        let Some(expression) = expression else {
            return Ok(());
        };
        let length =
            self.array_length(expression)
                .ok_or_else(|| LoweringError::UnsupportedShape {
                    what: "interface array length must be a positive integral constant expression"
                        .into(),
                })?;
        dimensions.insert(expression.span(), length);
        Ok(())
    }

    fn array_length(&mut self, expression: &Expr) -> Option<u32> {
        match self.fold(expression).and_then(|value| self.literal(value)) {
            Ok(Literal::I32(value)) => u32::try_from(value).ok(),
            Ok(Literal::U32(value)) => Some(value),
            _ => None,
        }
        .filter(|length| *length > 0)
    }

    fn append(&mut self, expression: Expression) -> FoldResult {
        ConstantEvaluator::for_glsl_module(&mut self.module, &mut self.tracker, &mut self.layout)
            .try_eval_and_append(expression, NagaSpan::UNDEFINED)
            .map_err(|error| error.to_string())
    }

    fn literal(&self, value: Folded) -> FoldResult<Literal> {
        match self.module.global_expressions[value] {
            Expression::Literal(literal) => Ok(literal),
            _ => Err("expected a folded scalar".into()),
        }
    }

    fn boolean(&self, value: Folded) -> FoldResult<bool> {
        match self.literal(value)? {
            Literal::Bool(value) => Ok(value),
            _ => Err("expected a Boolean condition".into()),
        }
    }

    fn kind(&self, expr: &Expr) -> FoldResult<TypeKind> {
        self.types
            .get(&expr.span())
            .copied()
            .ok_or_else(|| "missing expression type".into())
    }

    fn access(&mut self, base: Folded, index: u32) -> FoldResult {
        self.append(Expression::AccessIndex { base, index })
    }

    fn fold(&mut self, expr: &Expr) -> FoldResult {
        match expr {
            Expr::IntLit { value, .. } => {
                self.append(Expression::Literal(Literal::I32(*value as i32)))
            },
            Expr::UintLit { value, .. } => self.append(Expression::Literal(Literal::U32(*value))),
            Expr::FloatLit { value, .. } => {
                self.append(Expression::Literal(Literal::F32(*value as f32)))
            },
            Expr::BoolLit { value, .. } => self.append(Expression::Literal(Literal::Bool(*value))),
            Expr::Ident { name, .. } => {
                if let Some(value) = self.builtin_constants.get(name) {
                    return self.append(Expression::Literal(Literal::I32(value)));
                }
                self.bindings
                    .get(name.as_str())
                    .copied()
                    .ok_or_else(|| format!("`{name}` is not a previously declared constant"))
            },
            Expr::Unary { op, expr, .. } => {
                let value = self.fold(expr)?;
                let op = match op {
                    UnaryOp::Pos => return Ok(value),
                    UnaryOp::Neg if self.kind(expr)?.is_unsigned() => {
                        let ty = self.naga_type(self.kind(expr)?)?;
                        let zero = self.append(Expression::ZeroValue(ty))?;
                        return self.binary(BinaryOperator::Subtract, zero, value);
                    },
                    UnaryOp::Neg => UnaryOperator::Negate,
                    UnaryOp::Not => UnaryOperator::LogicalNot,
                    UnaryOp::BitNot if self.version == 300 => UnaryOperator::BitwiseNot,
                    _ => return Err("invalid unary operator in a constant expression".into()),
                };
                self.append(Expression::Unary { op, expr: value })
            },
            Expr::Binary { op, lhs, rhs, .. } => self.fold_binary(*op, lhs, rhs),
            Expr::ArithmeticChain { first, steps, .. } => {
                let mut left = self.fold(first)?;
                let mut left_span = first.span();
                for step in steps {
                    let right = self.fold(&step.rhs)?;
                    left = self.fold_binary_values(step.op, left, right, left_span)?;
                    left_span = step.span;
                }
                Ok(left)
            },
            Expr::Ternary {
                cond, then, else_, ..
            } => {
                let cond = self.fold(cond)?;
                self.fold(if self.boolean(cond)? { then } else { else_ })
            },
            Expr::Call { callee, args, .. } => self.fold_call(callee, args, self.kind(expr)?),
            Expr::Member { base, field, .. } => self.fold_member(base, field, self.kind(expr)?),
            Expr::Index { base, index, .. } => {
                let base = self.fold(base)?;
                let index = self.fold(index)?;
                let index = match self.literal(index)? {
                    Literal::I32(index) => {
                        u32::try_from(index).map_err(|_| "negative constant subscript")?
                    },
                    Literal::U32(index) => index,
                    _ => return Err("constant subscript must be an integer".into()),
                };
                self.access(base, index)
            },
            Expr::Assign { .. } => Err("assignment is not a constant expression".into()),
        }
    }

    fn fold_binary(&mut self, op: BinOp, lhs: &Expr, rhs: &Expr) -> FoldResult {
        let left = self.fold(lhs)?;
        if let BinOp::LogAnd | BinOp::LogOr = op {
            let take_rhs = self.boolean(left)? == (op == BinOp::LogAnd);
            return if take_rhs { self.fold(rhs) } else { Ok(left) };
        }

        let right = self.fold(rhs)?;
        if op == BinOp::LogXor {
            let distinct = self.boolean(left)? != self.boolean(right)?;
            return self.append(Expression::Literal(Literal::Bool(distinct)));
        }
        self.fold_binary_values(op, left, right, lhs.span())
    }

    fn fold_binary_values(
        &mut self,
        op: BinOp,
        left: Folded,
        right: Folded,
        lhs: Span,
    ) -> FoldResult {
        let lhs_kind = || {
            self.types
                .get(&lhs)
                .copied()
                .ok_or_else(|| "missing type for constant operand".to_owned())
        };
        if matches!(op, BinOp::Eq | BinOp::Ne) {
            let equal = self.equal(left, right, lhs_kind()?)?;
            return self.append(Expression::Literal(Literal::Bool(
                equal == (op == BinOp::Eq),
            )));
        }
        use BinaryOperator as B;
        let op = match op {
            BinOp::Add => B::Add,
            BinOp::Sub => B::Subtract,
            BinOp::Mul => B::Multiply,
            BinOp::Div => B::Divide,
            BinOp::Lt => B::Less,
            BinOp::Le => B::LessEqual,
            BinOp::Gt => B::Greater,
            BinOp::Ge => B::GreaterEqual,
            BinOp::Rem if self.version == 300 && super::integers::width(lhs_kind()?).is_some() => {
                B::Modulo
            },
            BinOp::BitAnd if self.version == 300 => B::And,
            BinOp::BitOr if self.version == 300 => B::InclusiveOr,
            BinOp::BitXor if self.version == 300 => B::ExclusiveOr,
            BinOp::Shl if self.version == 300 => B::ShiftLeft,
            BinOp::Shr if self.version == 300 => B::ShiftRight,
            _ => return Err("invalid binary operator in a constant expression".into()),
        };
        self.binary(op, left, right)
    }

    fn binary(&mut self, op: BinaryOperator, left: Folded, right: Folded) -> FoldResult {
        self.append(Expression::Binary { op, left, right })
    }

    fn equal(&mut self, left: Folded, right: Folded, kind: TypeKind) -> FoldResult<bool> {
        if let Some(members) = self.members(kind)? {
            for (index, member) in members.into_iter().enumerate() {
                let left = self.access(left, index as u32)?;
                let right = self.access(right, index as u32)?;
                if !self.equal(left, right, member)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        let value = self.binary(BinaryOperator::Equal, left, right)?;
        self.boolean(value)
    }

    fn emit(&mut self, ctx: &mut Ctx, value: Folded, kind: TypeKind) -> FoldResult<Word> {
        let ty = spv_type_for_kind(ctx, kind).ok_or("constant type is not representable")?;
        if let Some(members) = self.members(kind)? {
            let mut constituents = Vec::with_capacity(members.len());
            for (index, member) in members.into_iter().enumerate() {
                let member_value = self.access(value, index as u32)?;
                constituents.push(self.emit(ctx, member_value, member)?);
            }
            return Ok(ctx.b.constant_composite(ty, constituents));
        }
        Ok(match self.literal(value)? {
            Literal::Bool(true) if kind == TypeKind::Bool => ctx.b.constant_true(ty),
            Literal::Bool(false) if kind == TypeKind::Bool => ctx.b.constant_false(ty),
            Literal::F32(value) if kind == TypeKind::Float => {
                ctx.b.constant_bit32(ty, value.to_bits())
            },
            Literal::I32(value) if kind == TypeKind::Int => ctx.b.constant_bit32(ty, value as u32),
            Literal::U32(value) if kind == TypeKind::Uint => ctx.b.constant_bit32(ty, value),
            _ => return Err("folded value type does not match its declaration".into()),
        })
    }
}
