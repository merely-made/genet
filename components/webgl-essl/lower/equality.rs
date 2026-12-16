// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use rspirv::spirv::Word;

use crate::ast::{BinOp, MAX_EXPR_NODES, TypeKind};
use crate::constructors::ConstructorShape;

use super::{Ctx, LoweringError, emit_typed_binary, spv_type_for_kind};

pub(super) fn compare(
    ctx: &mut Ctx,
    kind: TypeKind,
    lhs: Word,
    rhs: Word,
    equal: bool,
) -> Result<Word, LoweringError> {
    let value = Equality {
        remaining: MAX_EXPR_NODES,
    }
    .value(ctx, kind, lhs, rhs)?;
    if equal {
        Ok(value)
    } else {
        ctx.b
            .logical_not(ctx.type_bool, None, value)
            .map_err(build_error)
    }
}

struct Equality {
    remaining: usize,
}

impl Equality {
    fn value(
        &mut self,
        ctx: &mut Ctx,
        kind: TypeKind,
        lhs: Word,
        rhs: Word,
    ) -> Result<Word, LoweringError> {
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or_else(|| unsupported("aggregate comparison is too large"))?;
        if let TypeKind::Struct(index) = kind {
            let structure = ctx
                .struct_types
                .get(index as usize).and_then(Option::as_ref)
                .ok_or_else(|| unsupported("missing structure type for comparison"))?;
            let fields: Vec<_> = structure
                .field_types
                .iter()
                .copied()
                .zip(structure.field_value_types.iter().copied())
                .zip(structure.field_array_lengths.iter().copied())
                .collect();
            let mut equal = ctx.b.constant_true(ctx.type_bool);
            for (index, ((kind, ty), length)) in fields.into_iter().enumerate() {
                let (a, b) = extract(ctx, ty, lhs, rhs, index as u32)?;
                let member_equal = if let Some(length) = length {
                    if ctx.translation.effective_version() != 300 {
                        return Err(unsupported(
                            "ESSL 100 cannot compare structures containing arrays",
                        ));
                    }
                    self.elements(ctx, kind, length, a, b)?
                } else {
                    self.value(ctx, kind, a, b)?
                };
                equal = ctx
                    .b
                    .logical_and(ctx.type_bool, None, equal, member_equal)
                    .map_err(build_error)?;
            }
            return Ok(equal);
        }
        if let Some((columns, _)) = kind.matrix_dimensions()
            && let Some(column) = kind.matrix_column()
        {
            return self.elements(ctx, column, columns, lhs, rhs);
        }
        if let Some(shape) = ConstructorShape::of(kind)
            && shape.element() == TypeKind::Bool
        {
            let ty = spv_type_for_kind(ctx, kind)
                .ok_or_else(|| unsupported("missing Boolean comparison type"))?;
            let result = ctx
                .b
                .logical_equal(ty, None, lhs, rhs)
                .map_err(build_error)?;
            return if kind == TypeKind::Bool {
                Ok(result)
            } else {
                ctx.b.all(ctx.type_bool, None, result).map_err(build_error)
            };
        }
        emit_typed_binary(ctx, BinOp::Eq, (kind, lhs), (kind, rhs), TypeKind::Bool)
    }

    fn elements(
        &mut self,
        ctx: &mut Ctx,
        kind: TypeKind,
        length: u32,
        lhs: Word,
        rhs: Word,
    ) -> Result<Word, LoweringError> {
        if length as usize > self.remaining {
            return Err(unsupported("aggregate comparison is too large"));
        }
        let ty = spv_type_for_kind(ctx, kind)
            .ok_or_else(|| unsupported("missing element comparison type"))?;
        let mut equal = ctx.b.constant_true(ctx.type_bool);
        for index in 0..length {
            let (a, b) = extract(ctx, ty, lhs, rhs, index)?;
            let item = self.value(ctx, kind, a, b)?;
            equal = ctx
                .b
                .logical_and(ctx.type_bool, None, equal, item)
                .map_err(build_error)?;
        }
        Ok(equal)
    }
}

fn extract(
    ctx: &mut Ctx,
    ty: Word,
    lhs: Word,
    rhs: Word,
    index: u32,
) -> Result<(Word, Word), LoweringError> {
    let lhs = ctx
        .b
        .composite_extract(ty, None, lhs, [index])
        .map_err(build_error)?;
    let rhs = ctx
        .b
        .composite_extract(ty, None, rhs, [index])
        .map_err(build_error)?;
    Ok((lhs, rhs))
}

fn build_error(error: rspirv::dr::Error) -> LoweringError {
    LoweringError::SpirvBuild(format!("{error:?}"))
}

fn unsupported(message: &str) -> LoweringError {
    LoweringError::UnsupportedShape {
        what: message.to_owned(),
    }
}
