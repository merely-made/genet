// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use rspirv::dr::{InsertPoint, Instruction, Operand};
use rspirv::spirv::{Op, StorageClass, Word};

use crate::ast::{Expr, ParamDirection, TypeKind};

use super::{Ctx, LoweringError, UserFnBinding, assignment::Place, lower_expr, spv_type_for_kind};

pub(super) fn call(
    ctx: &mut Ctx,
    name: &str,
    overload: &UserFnBinding,
    args: &[Expr],
) -> Result<Word, LoweringError> {
    let mut values = Vec::with_capacity(args.len());
    let mut writebacks = Vec::new();
    for (arg, formal) in args.iter().zip(&overload.arguments) {
        let value_ty = formal.value_type;
        if formal.direction == ParamDirection::In {
            let value = match formal.array_length {
                Some(length) => super::index::input_array_value(ctx, arg, value_ty, length)?,
                None => lower_expr(ctx, arg)?,
            };
            values.push(value);
            continue;
        }

        // Save the lvalue once, including dynamic indices, in the same order
        // as ordinary value arguments. Even overlapping actual arguments get
        // independent temporary storage inside the call.
        let place = Place::resolve(ctx, arg, None)?;
        let value = match formal.direction {
            ParamDirection::InOut => place.load(ctx, arg)?,
            // Reinitialize the scratch on each call, including in loops.
            // An out argument never reads through the caller's location.
            _ => ctx.b.constant_null(value_ty),
        };
        let scratch = scratch_variable(ctx, formal.pointer_type)?;
        ctx.b.store(scratch, value, None, []).map_err(build_error)?;
        values.push(scratch);
        writebacks.push((place, value_ty, scratch));
    }

    let result_ty = match overload.result {
        TypeKind::Void => ctx.type_void,
        kind => spv_type_for_kind(ctx, kind).ok_or_else(|| LoweringError::UnsupportedShape {
            what: format!("call {name} returns {kind:?} which is not lowered"),
        })?,
    };
    let result = ctx
        .b
        .function_call(result_ty, None, overload.func_id, values)
        .map_err(build_error)?;
    // The language allows any copy-back order for overlapping outputs.
    // Declaration order is deterministic. Each store preserves the current
    // value of every lane outside its own saved write mask.
    for (place, ty, scratch) in writebacks {
        let value = ctx
            .b
            .load(ty, None, scratch, None, [])
            .map_err(build_error)?;
        place.store(ctx, value)?;
    }
    Ok(result)
}

pub(super) fn scratch_variable(ctx: &mut Ctx, pointer: Word) -> Result<Word, LoweringError> {
    // The current use may be in a branch or loop, but all SPIR-V function
    // variables are declared together in the entry block.
    let var = ctx.b.id();
    let current = ctx.b.selected_block();
    ctx.b.select_block(Some(0)).map_err(build_error)?;
    ctx.b
        .insert_into_block(
            InsertPoint::Begin,
            Instruction::new(
                Op::Variable,
                Some(pointer),
                Some(var),
                vec![Operand::StorageClass(StorageClass::Function)],
            ),
        )
        .map_err(build_error)?;
    ctx.b.select_block(current).map_err(build_error)?;
    Ok(var)
}

fn build_error(error: rspirv::dr::Error) -> LoweringError {
    LoweringError::SpirvBuild(format!("{error:?}"))
}
