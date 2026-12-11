// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! GLSL ES also permits these geometric operations on scalars, where WGSL
//! needs their one-component formulas instead of its vector-only built-ins.

use rspirv::dr::Operand;
use rspirv::spirv::Word;

use crate::ast::Expr;

use super::{Ctx, LoweringError, builtin_glsl450_opcode, glsl_std_450_id, logic, lower_expr};

pub(super) fn needs_scalar_formula(name: &str) -> bool {
    matches!(
        name,
        "dot" | "normalize" | "faceforward" | "reflect" | "refract"
    )
}

pub(super) fn lower_scalar(
    ctx: &mut Ctx,
    name: &str,
    args: &[Expr],
) -> Result<Word, LoweringError> {
    // Lower the operand expressions before expanding the formula, preserving
    // side effects and sharing the resulting values across all occurrences.
    let values = args
        .iter()
        .map(|arg| lower_expr(ctx, arg))
        .collect::<Result<Vec<_>, _>>()?;
    let ty = ctx.type_float;
    match (name, values.as_slice()) {
        ("dot", &[a, b]) => ctx.b.f_mul(ty, None, a, b).map_err(build_error),
        // A nonzero scalar normalized to unit length is its sign.
        ("normalize", &[value]) => scalar_instruction(ctx, "sign", value),
        ("faceforward", &[normal, incident, reference]) => {
            let dot = ctx
                .b
                .f_mul(ty, None, reference, incident)
                .map_err(build_error)?;
            let zero = ctx.b.constant_bit32(ty, 0);
            let below = ctx
                .b
                .f_ord_less_than(ctx.type_bool, None, dot, zero)
                .map_err(build_error)?;
            let opposite = ctx.b.f_negate(ty, None, normal).map_err(build_error)?;
            ctx.b
                .select(ty, None, below, normal, opposite)
                .map_err(build_error)
        },
        ("reflect", &[incident, normal]) => {
            let dot = ctx
                .b
                .f_mul(ty, None, normal, incident)
                .map_err(build_error)?;
            let two = ctx.b.constant_bit32(ty, 2.0f32.to_bits());
            let twice_dot = ctx.b.f_mul(ty, None, two, dot).map_err(build_error)?;
            let correction = ctx
                .b
                .f_mul(ty, None, twice_dot, normal)
                .map_err(build_error)?;
            ctx.b
                .f_sub(ty, None, incident, correction)
                .map_err(build_error)
        },
        ("refract", &[incident, normal, eta]) => refract(ctx, incident, normal, eta),
        _ => Err(LoweringError::UnsupportedShape {
            what: format!("invalid scalar overload of {name}"),
        }),
    }
}

fn refract(ctx: &mut Ctx, incident: Word, normal: Word, eta: Word) -> Result<Word, LoweringError> {
    let ty = ctx.type_float;
    let one = ctx.b.constant_bit32(ty, 1.0f32.to_bits());
    let zero = ctx.b.constant_bit32(ty, 0);
    let dot = ctx
        .b
        .f_mul(ty, None, normal, incident)
        .map_err(build_error)?;
    let dot_squared = ctx.b.f_mul(ty, None, dot, dot).map_err(build_error)?;
    let eta_squared = ctx.b.f_mul(ty, None, eta, eta).map_err(build_error)?;
    let complement = ctx
        .b
        .f_sub(ty, None, one, dot_squared)
        .map_err(build_error)?;
    let product = ctx
        .b
        .f_mul(ty, None, eta_squared, complement)
        .map_err(build_error)?;
    let discriminant = ctx.b.f_sub(ty, None, one, product).map_err(build_error)?;
    let internal = ctx
        .b
        .f_ord_less_than(ctx.type_bool, None, discriminant, zero)
        .map_err(build_error)?;

    // Total internal reflection returns zero without a negative sqrt.
    logic::lower_selection(
        ctx,
        internal,
        ty,
        |_| Ok(zero),
        |ctx| {
            let root = scalar_instruction(ctx, "sqrt", discriminant)?;
            let eta_dot = ctx.b.f_mul(ty, None, eta, dot).map_err(build_error)?;
            let factor = ctx.b.f_add(ty, None, eta_dot, root).map_err(build_error)?;
            let correction = ctx.b.f_mul(ty, None, factor, normal).map_err(build_error)?;
            let scaled_incident = ctx.b.f_mul(ty, None, eta, incident).map_err(build_error)?;
            ctx.b
                .f_sub(ty, None, scaled_incident, correction)
                .map_err(build_error)
        },
    )
}

fn scalar_instruction(ctx: &mut Ctx, name: &str, value: Word) -> Result<Word, LoweringError> {
    let set = glsl_std_450_id(ctx);
    let op = builtin_glsl450_opcode(name).expect("used scalar instruction");
    ctx.b
        .ext_inst(ctx.type_float, None, set, op, [Operand::IdRef(value)])
        .map_err(build_error)
}

fn build_error(error: rspirv::dr::Error) -> LoweringError {
    LoweringError::SpirvBuild(format!("{error:?}"))
}
