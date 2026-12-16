/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, you can obtain one at https://mozilla.org/MPL/2.0/. */

use naga::{BinaryOperator, Expression, Function, Module};

use super::LoweringError;

pub(super) fn emit(module: &mut Module) -> Result<String, LoweringError> {
    for (_, function) in module.functions.iter_mut() {
        name_arithmetic_steps(function);
    }
    for entry in &mut module.entry_points {
        name_arithmetic_steps(&mut entry.function);
    }
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(module)
    .map_err(|err| LoweringError::NagaValidate(format!("{err:?}")))?;
    naga::back::wgsl::write_string(module, &info, naga::back::wgsl::WriterFlags::empty())
        .map_err(|err| LoweringError::WgslEmit(format!("{err:?}")))
}

/// SPIR-V import keeps the SSA arithmetic flat, but WGSL writing would
/// inline every single-use result and rebuild the long expression. Name
/// periodic results at their existing emission points without changing order.
fn name_arithmetic_steps(function: &mut Function) {
    const MAX_INLINE_ARITHMETIC: u8 = 24;
    let mut inline_depth = vec![0u8; function.expressions.len()];
    for (handle, expression) in function.expressions.iter() {
        if let Expression::Binary { op, left, right } = *expression
            && matches!(
                op,
                BinaryOperator::Add
                    | BinaryOperator::Subtract
                    | BinaryOperator::Multiply
                    | BinaryOperator::Divide
                    | BinaryOperator::Modulo
            )
        {
            let depth = inline_depth[left.index()].max(inline_depth[right.index()]) + 1;
            if depth == MAX_INLINE_ARITHMETIC {
                function
                    .named_expressions
                    .entry(handle)
                    .or_insert_with(|| "essl_step".into());
            } else {
                inline_depth[handle.index()] = depth;
            }
        }
    }
}
