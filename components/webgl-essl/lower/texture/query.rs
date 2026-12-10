/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{FunctionControl, ImageOperands, Word};

use crate::ast::{Expr, SamplerDimension};

use super::{
    Ctx, LoweringError, SamplerBinding, build_error, lower_expr, sampler_binding,
    spv_type_for_kind, unsupported,
};
use crate::lower::logic::lower_selection;

const ARRAY_SIZE_HELPER: &str = "webgl_essl_array_texture_size";

pub(super) fn emit_array_size_helper(
    b: &mut Builder,
    image_ty: Word,
    int_types: [Word; 4],
) -> Result<Word, LoweringError> {
    let result_ty = int_types[2];
    let int = int_types[0];
    let fn_ty = b.type_function(result_ty, [image_ty, int]);
    let function = b
        .begin_function(result_ty, None, FunctionControl::NONE, fn_ty)
        .map_err(build_error)?;
    b.name(function, ARRAY_SIZE_HELPER);
    let image = b.function_parameter(image_ty).map_err(build_error)?;
    let level = b.function_parameter(int).map_err(build_error)?;
    b.begin_block(None).map_err(build_error)?;
    let size = b
        .image_query_size_lod(result_ty, None, image, level)
        .map_err(build_error)?;
    b.ret_value(size).map_err(build_error)?;
    b.end_function().map_err(build_error)?;
    Ok(function)
}

// SPIR-V OpImageQuerySizeLod returns all three array dimensions.
// Naga currently imports only width and height, matching WGSL
// textureDimensions. Complete our private wrapper with textureNumLayers;
// keep the emitted SPIR-V and the final WGSL independently well typed.
pub(in crate::lower) fn complete_array_size_helpers(module: &mut naga::Module) {
    use naga::{Expression, ImageQuery, ScalarKind, Span, Statement};
    for (_, function) in module.functions.iter_mut() {
        if function.name.as_deref() != Some(ARRAY_SIZE_HELPER) {
            continue;
        }
        let result_ty = function
            .result
            .as_ref()
            .expect("array texture size helper result")
            .ty;
        function.expressions.clear();
        function.named_expressions.clear();
        let mut append = |expression| function.expressions.append(expression, Span::UNDEFINED);
        let image = append(Expression::FunctionArgument(0));
        let level = append(Expression::FunctionArgument(1));
        let dimensions = append(Expression::ImageQuery {
            image,
            query: ImageQuery::Size { level: Some(level) },
        });
        let layers = append(Expression::ImageQuery {
            image,
            query: ImageQuery::NumLayers,
        });
        let width_height = append(Expression::As {
            expr: dimensions,
            kind: ScalarKind::Sint,
            convert: Some(4),
        });
        let layers = append(Expression::As {
            expr: layers,
            kind: ScalarKind::Sint,
            convert: Some(4),
        });
        let size = append(Expression::Compose {
            ty: result_ty,
            components: vec![width_height, layers],
        });
        function.body = naga::Block::from_vec(vec![
            Statement::Emit(function.expressions.range_from(2)),
            Statement::Return { value: Some(size) },
        ]);
    }
}

pub(super) fn size(ctx: &mut Ctx, args: &[Expr]) -> Result<Word, LoweringError> {
    let [texture, level] = args else {
        return Err(unsupported(
            "textureSize needs a sampler and an integer mip level",
        ));
    };
    let sampler = sampler_binding(ctx, texture)?;
    let image = sampler.image(ctx)?;
    let level = lower_expr(ctx, level)?;
    image_size(ctx, sampler, image, level)
}

pub(super) fn image_size(
    ctx: &mut Ctx,
    sampler: SamplerBinding,
    image: Word,
    level: Word,
) -> Result<Word, LoweringError> {
    let result = spv_type_for_kind(ctx, sampler.ty.size_kind()).expect("texture size result");
    if let Some(function) = sampler.array_size_function {
        let size = ctx
            .b
            .function_call(ctx.type_ivec3, None, function, [image, level])
            .map_err(build_error)?;
        if sampler.ty.dimension == SamplerDimension::Cube {
            ctx.b
                .vector_shuffle(result, None, size, size, [0, 1])
                .map_err(build_error)
        } else {
            Ok(size)
        }
    } else {
        ctx.b
            .image_query_size_lod(result, None, image, level)
            .map_err(build_error)
    }
}

pub(super) fn fetch(ctx: &mut Ctx, args: &[Expr]) -> Result<Word, LoweringError> {
    let [texture, coordinate, level, rest @ ..] = args else {
        return Err(unsupported(
            "texelFetch needs a sampler, integer coordinates, and mip level",
        ));
    };
    let sampler = sampler_binding(ctx, texture)?;
    if !sampler.ty.supports_fetch() {
        return Err(unsupported(
            "texelFetch requires a non-shadow, non-cube sampler",
        ));
    }
    let image = sampler.image(ctx)?;
    let mut coord = lower_expr(ctx, coordinate)?;
    let level = lower_expr(ctx, level)?;
    let coord_ty = spv_type_for_kind(ctx, sampler.ty.size_kind()).expect("texel coordinate type");
    if let [offset] = rest {
        let mut offset = lower_expr(ctx, offset)?;
        if sampler.ty.dimension == SamplerDimension::D2Array {
            let int = ctx.type_int;
            let x = ctx
                .b
                .composite_extract(int, None, offset, [0])
                .map_err(build_error)?;
            let y = ctx
                .b
                .composite_extract(int, None, offset, [1])
                .map_err(build_error)?;
            let zero = ctx.b.constant_bit32(int, 0);
            offset = ctx
                .b
                .composite_construct(coord_ty, None, [x, y, zero])
                .map_err(build_error)?;
        }
        coord = ctx
            .b
            .i_add(coord_ty, None, coord, offset)
            .map_err(build_error)?;
    }

    // WGSL permits an implementation to return an in-bounds texel for
    // an out-of-range load. WebGL requires zero instead.
    let result = spv_type_for_kind(ctx, sampler.ty.result_kind()).expect("texel result");
    let zero = ctx.b.constant_null(result);
    let int = ctx.type_int;
    let bool_ty = ctx.type_bool;
    let zero_level = ctx.b.constant_bit32(int, 0);
    let levels = ctx
        .b
        .image_query_levels(int, None, image)
        .map_err(build_error)?;
    let nonnegative = ctx
        .b
        .s_greater_than_equal(bool_ty, None, level, zero_level)
        .map_err(build_error)?;
    let below_limit = ctx
        .b
        .s_less_than(bool_ty, None, level, levels)
        .map_err(build_error)?;
    let valid_level = ctx
        .b
        .logical_and(bool_ty, None, nonnegative, below_limit)
        .map_err(build_error)?;
    lower_selection(
        ctx,
        valid_level,
        result,
        |ctx| {
            let size = image_size(ctx, sampler, image, level)?;
            let vector_bool = if sampler.ty.dimension == SamplerDimension::D2 {
                ctx.type_bvec2
            } else {
                ctx.type_bvec3
            };
            let zero_coord = ctx.b.constant_null(coord_ty);
            let nonnegative = ctx
                .b
                .s_greater_than_equal(vector_bool, None, coord, zero_coord)
                .map_err(build_error)?;
            let below_size = ctx
                .b
                .s_less_than(vector_bool, None, coord, size)
                .map_err(build_error)?;
            let nonnegative = ctx.b.all(bool_ty, None, nonnegative).map_err(build_error)?;
            let below_size = ctx.b.all(bool_ty, None, below_size).map_err(build_error)?;
            let valid_coord = ctx
                .b
                .logical_and(bool_ty, None, nonnegative, below_size)
                .map_err(build_error)?;
            lower_selection(
                ctx,
                valid_coord,
                result,
                |ctx| {
                    ctx.b
                        .image_fetch(
                            result,
                            None,
                            image,
                            coord,
                            Some(ImageOperands::LOD),
                            [Operand::IdRef(level)],
                        )
                        .map_err(build_error)
                },
                |_| Ok(zero),
            )
        },
        |_| Ok(zero),
    )
}
