/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use rspirv::spirv::Word;

use crate::ast::{BinOp, TypeKind};
use crate::constructors::ConstructorShape;

use super::{Ctx, LoweringError};

pub(super) fn width(kind: TypeKind) -> Option<u32> {
    let shape = ConstructorShape::of(kind)?;
    matches!(shape.element(), TypeKind::Int | TypeKind::Uint).then_some(shape.components())
}

pub(super) fn emit(
    ctx: &mut Ctx,
    op: BinOp,
    (left_kind, mut left): (TypeKind, Word),
    (right_kind, mut right): (TypeKind, Word),
    result_ty: Word,
) -> Result<Word, LoweringError> {
    let left_width = width(left_kind).expect("integer left operand");
    let right_width = width(right_kind).expect("integer right operand");
    let lanes = left_width.max(right_width);
    let unsigned = left_kind.is_unsigned();
    let shifting = matches!(op, BinOp::Shl | BinOp::Shr);
    let error = |e| LoweringError::SpirvBuild(format!("{e:?}"));
    if shifting && !right_kind.is_unsigned() {
        // WGSL requires an unsigned shift count. A negative ESSL
        // shift count is already an undefined case.
        right = ctx
            .b
            .bitcast(ctx.uint_types[right_width as usize - 1], None, right)
            .map_err(error)?;
    }
    if left_width < lanes {
        left = splat(ctx, left, lanes, unsigned)?;
    }
    if right_width < lanes {
        right = splat(ctx, right, lanes, shifting || unsigned)?;
    }

    let boolean_ty = ctx.type_bool;
    let result = match op {
        BinOp::Add => ctx.b.i_add(result_ty, None, left, right),
        BinOp::Sub => ctx.b.i_sub(result_ty, None, left, right),
        BinOp::Mul => ctx.b.i_mul(result_ty, None, left, right),
        BinOp::Div if unsigned => ctx.b.u_div(result_ty, None, left, right),
        BinOp::Div => ctx.b.s_div(result_ty, None, left, right),
        BinOp::Rem if unsigned => ctx.b.u_mod(result_ty, None, left, right),
        BinOp::Rem => ctx.b.s_rem(result_ty, None, left, right),
        BinOp::BitAnd => ctx.b.bitwise_and(result_ty, None, left, right),
        BinOp::BitOr => ctx.b.bitwise_or(result_ty, None, left, right),
        BinOp::BitXor => ctx.b.bitwise_xor(result_ty, None, left, right),
        BinOp::Shl => ctx.b.shift_left_logical(result_ty, None, left, right),
        BinOp::Shr if unsigned => ctx.b.shift_right_logical(result_ty, None, left, right),
        BinOp::Shr => ctx.b.shift_right_arithmetic(result_ty, None, left, right),
        BinOp::Lt if unsigned => ctx.b.u_less_than(boolean_ty, None, left, right),
        BinOp::Le if unsigned => ctx.b.u_less_than_equal(boolean_ty, None, left, right),
        BinOp::Gt if unsigned => ctx.b.u_greater_than(boolean_ty, None, left, right),
        BinOp::Ge if unsigned => ctx.b.u_greater_than_equal(boolean_ty, None, left, right),
        BinOp::Lt => ctx.b.s_less_than(boolean_ty, None, left, right),
        BinOp::Le => ctx.b.s_less_than_equal(boolean_ty, None, left, right),
        BinOp::Gt => ctx.b.s_greater_than(boolean_ty, None, left, right),
        BinOp::Ge => ctx.b.s_greater_than_equal(boolean_ty, None, left, right),
        BinOp::Eq | BinOp::Ne => return equality(ctx, op, left, right, lanes),
        _ => {
            return Err(LoweringError::UnsupportedShape {
                what: format!("integer binary `{op:?}` is not lowered"),
            });
        },
    };
    result.map_err(error)
}

pub(super) fn splat(
    ctx: &mut Ctx,
    value: Word,
    lanes: u32,
    unsigned: bool,
) -> Result<Word, LoweringError> {
    let result_ty = if unsigned {
        ctx.uint_types[lanes as usize - 1]
    } else {
        [ctx.type_int, ctx.type_ivec2, ctx.type_ivec3, ctx.type_ivec4][lanes as usize - 1]
    };
    ctx.b
        .composite_construct(result_ty, None, std::iter::repeat_n(value, lanes as usize))
        .map_err(|e| LoweringError::SpirvBuild(format!("{e:?}")))
}

fn equality(
    ctx: &mut Ctx,
    op: BinOp,
    left: Word,
    right: Word,
    lanes: u32,
) -> Result<Word, LoweringError> {
    let boolean_ty = ctx.type_bool;
    let ty = [boolean_ty, ctx.type_bvec2, ctx.type_bvec3, ctx.type_bvec4][lanes as usize - 1];
    let error = |e| LoweringError::SpirvBuild(format!("{e:?}"));
    let equal = ctx.b.i_equal(ty, None, left, right).map_err(error)?;
    let equal = if lanes > 1 {
        ctx.b.all(boolean_ty, None, equal).map_err(error)?
    } else {
        equal
    };
    if op == BinOp::Ne {
        ctx.b.logical_not(boolean_ty, None, equal).map_err(error)
    } else {
        Ok(equal)
    }
}
