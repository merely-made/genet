/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use rspirv::spirv::Word;

use crate::ast::{Expr, TypeKind};
use crate::constructors::ConstructorShape;

use super::{Ctx, LoweringError, classify_arg_kind, lower_expr, spv_type_for_kind};

pub(super) fn lower_constructor(
    ctx: &mut Ctx,
    kind: TypeKind,
    shape: ConstructorShape,
    args: &[Expr],
) -> Result<Word, LoweringError> {
    let invalid = || LoweringError::UnsupportedShape {
        what: format!("invalid arguments to {kind:?} constructor"),
    };
    let types: Vec<_> = args
        .iter()
        .map(|arg| classify_arg_kind(ctx, arg).ok_or_else(&invalid))
        .collect::<Result<_, _>>()?;
    if !shape.accepts(&types) {
        return Err(invalid());
    }

    if let ([arg], [source_kind]) = (args, types.as_slice()) {
        if *source_kind == kind {
            return lower_expr(ctx, arg);
        }
        let source = ConstructorShape::of(*source_kind).expect("checked constructor argument");
        match (shape, source) {
            (ConstructorShape::Vector { width, element }, ConstructorShape::Scalar(from)) => {
                let value = lower_expr(ctx, arg)?;
                let converted = convert_scalar(ctx, value, from, element)?;
                let result_ty = spv_type_for_kind(ctx, kind).expect("numeric type");
                return compose(ctx, result_ty, vec![converted; width as usize]);
            },
            (ConstructorShape::Matrix(width), ConstructorShape::Scalar(from)) => {
                let value = lower_expr(ctx, arg)?;
                let diagonal = convert_scalar(ctx, value, from, TypeKind::Float)?;
                return reshape_matrix(ctx, kind, width, diagonal, None);
            },
            (ConstructorShape::Matrix(width), ConstructorShape::Matrix(source_width)) => {
                let value = lower_expr(ctx, arg)?;
                let one = ctx.b.constant_bit32(ctx.type_float, 1.0f32.to_bits());
                return reshape_matrix(ctx, kind, width, one, Some((value, source_width)));
            },
            _ => {},
        }
    }

    let needed = shape.components() as usize;
    let mut components = Vec::with_capacity(needed);
    // Evaluate each argument once, from left to right. Extraction and
    // conversion consume the resulting value, never duplicate evaluation.
    for (arg, arg_kind) in args.iter().zip(types) {
        let source = ConstructorShape::of(arg_kind).expect("checked constructor argument");
        let value = lower_expr(ctx, arg)?;
        let take = source.components().min((needed - components.len()) as u32);
        for index in 0..take {
            let component = extract(ctx, source, value, index)?;
            components.push(convert_scalar(
                ctx,
                component,
                source.element(),
                shape.element(),
            )?);
        }
    }

    let result_ty = spv_type_for_kind(ctx, kind).expect("numeric type");
    match shape {
        ConstructorShape::Scalar(_) => Ok(components[0]),
        ConstructorShape::Vector { .. } => compose(ctx, result_ty, components),
        ConstructorShape::Matrix(width) => compose_matrix(ctx, result_ty, width, &components),
    }
}

fn extract(
    ctx: &mut Ctx,
    source: ConstructorShape,
    value: Word,
    index: u32,
) -> Result<Word, LoweringError> {
    let element_ty = spv_type_for_kind(ctx, source.element()).expect("numeric scalar");
    let result = match source {
        ConstructorShape::Scalar(_) => return Ok(value),
        ConstructorShape::Vector { .. } => {
            ctx.b.composite_extract(element_ty, None, value, [index])
        },
        ConstructorShape::Matrix(width) => {
            ctx.b
                .composite_extract(element_ty, None, value, [index / width, index % width])
        },
    };
    result.map_err(|err| LoweringError::SpirvBuild(format!("{err:?}")))
}

fn convert_scalar(
    ctx: &mut Ctx,
    value: Word,
    from: TypeKind,
    to: TypeKind,
) -> Result<Word, LoweringError> {
    use TypeKind::{Bool, Float, Int, Uint};
    let result = match (from, to) {
        (from, to) if from == to => return Ok(value),
        (Float, Int) => ctx.b.convert_f_to_s(ctx.type_int, None, value),
        (Int, Float) => ctx.b.convert_s_to_f(ctx.type_float, None, value),
        (Float, Uint) => ctx.b.convert_f_to_u(ctx.uint_types[0], None, value),
        (Uint, Float) => ctx.b.convert_u_to_f(ctx.type_float, None, value),
        (Uint, Int) => ctx.b.bitcast(ctx.type_int, None, value),
        (Int, Uint) => ctx.b.bitcast(ctx.uint_types[0], None, value),
        (Float, Bool) => {
            let zero = ctx.b.constant_bit32(ctx.type_float, 0);
            ctx.b.f_unord_not_equal(ctx.type_bool, None, value, zero)
        },
        (Int | Uint, Bool) => {
            let ty = spv_type_for_kind(ctx, from).expect("integer scalar");
            let zero = ctx.b.constant_bit32(ty, 0);
            ctx.b.i_not_equal(ctx.type_bool, None, value, zero)
        },
        (Bool, Int | Uint | Float) => {
            let ty = spv_type_for_kind(ctx, to).expect("numeric scalar");
            let one_bits = if to == Float { 1.0f32.to_bits() } else { 1 };
            let one = ctx.b.constant_bit32(ty, one_bits);
            let zero = ctx.b.constant_bit32(ty, 0);
            ctx.b.select(ty, None, value, one, zero)
        },
        _ => unreachable!("scalar constructor conversion"),
    };
    result.map_err(|err| LoweringError::SpirvBuild(format!("{err:?}")))
}

fn reshape_matrix(
    ctx: &mut Ctx,
    kind: TypeKind,
    width: u32,
    diagonal: Word,
    source: Option<(Word, u32)>,
) -> Result<Word, LoweringError> {
    let zero = ctx.b.constant_bit32(ctx.type_float, 0);
    let mut components = Vec::with_capacity((width * width) as usize);
    for column in 0..width {
        for row in 0..width {
            let component = match source {
                Some((value, source_width)) if column < source_width && row < source_width => {
                    let index = column * source_width + row;
                    extract(ctx, ConstructorShape::Matrix(source_width), value, index)?
                },
                _ if column == row => diagonal,
                _ => zero,
            };
            components.push(component);
        }
    }
    let result_ty = spv_type_for_kind(ctx, kind).expect("matrix type");
    compose_matrix(ctx, result_ty, width, &components)
}

fn compose_matrix(
    ctx: &mut Ctx,
    result_ty: Word,
    width: u32,
    components: &[Word],
) -> Result<Word, LoweringError> {
    let column_ty = match width {
        2 => ctx.type_vec2,
        3 => ctx.type_vec3,
        4 => ctx.type_vec4,
        _ => unreachable!("square matrix column width"),
    };
    let columns = components
        .chunks_exact(width as usize)
        .map(|column| compose(ctx, column_ty, column.iter().copied()))
        .collect::<Result<Vec<_>, _>>()?;
    compose(ctx, result_ty, columns)
}

fn compose(
    ctx: &mut Ctx,
    result_ty: Word,
    components: impl IntoIterator<Item = Word>,
) -> Result<Word, LoweringError> {
    ctx.b
        .composite_construct(result_ty, None, components)
        .map_err(|err| LoweringError::SpirvBuild(format!("{err:?}")))
}
