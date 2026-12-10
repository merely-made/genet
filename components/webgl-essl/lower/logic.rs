/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use rspirv::spirv::{SelectionControl, Word};

use crate::ast::Expr;

use super::{Ctx, LoweringError, lower_expr};

pub(super) fn lower_short_circuit(
    ctx: &mut Ctx,
    rhs_when_true: bool,
    lhs: &Expr,
    rhs: &Expr,
) -> Result<Word, LoweringError> {
    let lhs = lower_expr(ctx, lhs)?;
    let evaluate = ctx.b.id();
    let bypass = ctx.b.id();
    let merge = ctx.b.id();
    let (accept, reject) = if rhs_when_true {
        (evaluate, bypass)
    } else {
        (bypass, evaluate)
    };
    ctx.b
        .selection_merge(merge, SelectionControl::NONE)
        .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))?;
    ctx.b
        .branch_conditional(lhs, accept, reject, [])
        .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))?;

    ctx.b
        .begin_block(Some(bypass))
        .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))?;
    ctx.b
        .branch(merge)
        .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))?;

    ctx.b
        .begin_block(Some(evaluate))
        .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))?;
    let rhs = lower_expr(ctx, rhs)?;
    // A nested expression may have emitted additional blocks. Phi must
    // name the actual predecessor, not the branch's original entry label.
    let rhs_end = active_label(ctx)?;
    ctx.b
        .branch(merge)
        .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))?;

    ctx.b
        .begin_block(Some(merge))
        .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))?;
    ctx.b
        .phi(ctx.type_bool, None, [(lhs, bypass), (rhs, rhs_end)])
        .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))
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
