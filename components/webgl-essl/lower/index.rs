/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use rspirv::spirv::Word;

use crate::ast::{Expr, TypeKind, UnaryOp};
use crate::constructors::ConstructorShape;

use super::{Ctx, LoweringError, classify_arg_kind, lower_expr, spv_type_for_kind};

pub(super) fn lower_index_rhs(
    ctx: &mut Ctx,
    base: &Expr,
    index: &Expr,
) -> Result<Word, LoweringError> {
    let kind = classify_arg_kind(ctx, base).ok_or_else(|| LoweringError::UnsupportedShape {
        what: "subscript base type unknown".into(),
    })?;
    let (width, element) = match ConstructorShape::of(kind) {
        Some(ConstructorShape::Vector { width, element }) => (width, element),
        Some(ConstructorShape::Matrix(width)) => {
            (width, kind.matrix_column().expect("matrix column type"))
        },
        _ => {
            return Err(LoweringError::UnsupportedShape {
                what: format!("indexing on {kind:?} is not lowered"),
            });
        },
    };
    if classify_arg_kind(ctx, index) != Some(TypeKind::Int) {
        return Err(LoweringError::UnsupportedShape {
            what: "subscript must be an integer".into(),
        });
    }
    let element_ty = spv_type_for_kind(ctx, element).expect("numeric component type");
    let Some(raw_index) = literal_index(index) else {
        if kind.matrix_column().is_some() {
            return Err(LoweringError::UnsupportedShape {
                what: "dynamic matrix subscripts are not lowered".into(),
            });
        }
        let base = lower_expr(ctx, base)?;
        let index = lower_expr(ctx, index)?;
        return ctx
            .b
            .vector_extract_dynamic(element_ty, None, base, index)
            .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")));
    };
    let index = u32::try_from(raw_index)
        .ok()
        .filter(|&index| index < width)
        .ok_or_else(|| LoweringError::UnsupportedShape {
            what: format!("subscript {raw_index} is out of bounds for {kind:?}"),
        })?;

    // A matrix's stage I/O already has a separate variable per column.
    if let Expr::Ident { name, .. } = base {
        let variable = ctx
            .inputs
            .get(name)
            .and_then(|input| input.vars.get(index as usize))
            .or_else(|| {
                ctx.outputs
                    .get(name)
                    .and_then(|out| out.vars.get(index as usize))
            });
        if kind.matrix_column().is_some()
            && !ctx.fn_params.contains_key(name)
            && super::lookup_local(ctx, name).is_none()
            && let Some(&variable) = variable
        {
            return ctx
                .b
                .load(element_ty, None, variable, None, [])
                .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")));
        }
    }
    let base = lower_expr(ctx, base)?;
    ctx.b
        .composite_extract(element_ty, None, base, [index])
        .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))
}

fn literal_index(index: &Expr) -> Option<i64> {
    match index {
        Expr::IntLit { value, .. } => Some(*value),
        Expr::Unary {
            op: UnaryOp::Pos,
            expr,
            ..
        } => literal_index(expr),
        Expr::Unary {
            op: UnaryOp::Neg,
            expr,
            ..
        } => literal_index(expr)?.checked_neg(),
        _ => None,
    }
}
