/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use rspirv::spirv::{SelectionControl, Word};

use crate::ast::Expr;

use super::{Ctx, LoweringError, classify_arg_kind, lower_expr, spv_type_for_kind};

pub(super) fn lower_short_circuit(
    ctx: &mut Ctx,
    rhs_when_true: bool,
    lhs: &Expr,
    rhs: &Expr,
) -> Result<Word, LoweringError> {
    let lhs = lower_expr(ctx, lhs)?;
    let result = ctx.type_bool;
    if rhs_when_true {
        lower_selection(ctx, lhs, result, |ctx| lower_expr(ctx, rhs), |_| Ok(lhs))
    } else {
        lower_selection(ctx, lhs, result, |_| Ok(lhs), |ctx| lower_expr(ctx, rhs))
    }
}

pub(super) fn lower_ternary(
    ctx: &mut Ctx,
    cond: &Expr,
    then: &Expr,
    else_: &Expr,
) -> Result<Word, LoweringError> {
    let result = classify_arg_kind(ctx, then)
        .and_then(|kind| spv_type_for_kind(ctx, kind))
        .ok_or_else(|| LoweringError::UnsupportedShape {
            what: "conditional expression result type is not lowered".into(),
        })?;
    let condition = lower_expr(ctx, cond)?;
    lower_selection(
        ctx,
        condition,
        result,
        |ctx| lower_expr(ctx, then),
        |ctx| lower_expr(ctx, else_),
    )
}

pub(super) fn lower_selection(
    ctx: &mut Ctx,
    condition: Word,
    result: Word,
    lower_accept: impl FnOnce(&mut Ctx) -> Result<Word, LoweringError>,
    lower_reject: impl FnOnce(&mut Ctx) -> Result<Word, LoweringError>,
) -> Result<Word, LoweringError> {
    let accept = ctx.b.id();
    let reject = ctx.b.id();
    let merge = ctx.b.id();
    let error = |error| LoweringError::SpirvBuild(format!("{error:?}"));
    ctx.b
        .selection_merge(merge, SelectionControl::NONE)
        .map_err(error)?;
    ctx.b
        .branch_conditional(condition, accept, reject, [])
        .map_err(error)?;

    ctx.b.begin_block(Some(accept)).map_err(error)?;
    let when_true = lower_accept(ctx)?;
    // A nested expression may have emitted additional blocks. Phi must
    // name the actual predecessor, not the branch's original entry label.
    let accept_end = active_label(ctx)?;
    ctx.b.branch(merge).map_err(error)?;

    ctx.b.begin_block(Some(reject)).map_err(error)?;
    let when_false = lower_reject(ctx)?;
    let reject_end = active_label(ctx)?;
    ctx.b.branch(merge).map_err(error)?;

    ctx.b.begin_block(Some(merge)).map_err(error)?;
    ctx.b
        .phi(
            result,
            None,
            [(when_true, accept_end), (when_false, reject_end)],
        )
        .map_err(error)
}

fn active_label(ctx: &Ctx) -> Result<Word, LoweringError> {
    let function = ctx.b.selected_function();
    let block = ctx.b.selected_block();
    function
        .zip(block)
        .and_then(|(function, block)| {
            ctx.b.module_ref().functions[function].blocks[block].label_id()
        })
        .ok_or_else(|| LoweringError::SpirvBuild("no active expression block".into()))
}
