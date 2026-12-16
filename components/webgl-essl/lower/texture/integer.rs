// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{Decoration, GlslStd450Op as GLOp, ImageOperands, StorageClass, Word};

use super::{
    Ctx, Expr, Level, LoweringError, SamplerBinding, SamplerDimension, ShaderStage, StageTypes,
    build_error, glsl_std_450_id, lower_expr, query, sample_coordinates, spv_type_for_kind,
    unsupported,
};

// One uniform binding for the entire linked program, independent of the
// number of integer samplers. Each companion occupies two std140 slots.
pub(super) fn state_pointer(b: &mut Builder, types: StageTypes, count: usize) -> Word {
    let fields = (0..count).flat_map(|_| [types.int_types[3], types.float_types[1]]);
    let block = b.type_struct(fields);
    b.decorate(block, Decoration::Block, []);
    for index in 0..(2 * count) as u32 {
        b.member_decorate(
            block,
            index,
            Decoration::Offset,
            [Operand::LiteralBit32(index * 16)],
        );
    }
    b.type_pointer(None, StorageClass::Uniform, block)
}

macro_rules! ir {
    ($ctx:ident, $op:ident, $ty:expr $(, $arg:expr)* $(,)?) => {
        $ctx.b.$op($ty, None $(, $arg)*).map_err(build_error)?
    };
}

fn float(ctx: &mut Ctx, value: f32) -> Word {
    ctx.b.constant_bit32(ctx.type_float, value.to_bits())
}

fn int(ctx: &mut Ctx, value: u32) -> Word {
    ctx.b.constant_bit32(ctx.type_int, value)
}

fn ext(
    ctx: &mut Ctx,
    result_type: Word,
    op: GLOp,
    args: impl IntoIterator<Item = Word>,
) -> Result<Word, LoweringError> {
    let glsl = glsl_std_450_id(ctx);
    ctx.b
        .ext_inst(
            result_type,
            None,
            glsl,
            op as u32,
            args.into_iter().map(Operand::IdRef),
        )
        .map_err(build_error)
}

fn state(
    ctx: &mut Ctx,
    sampler: SamplerBinding,
    ty: Word,
    member: u32,
) -> Result<Word, LoweringError> {
    let pointer_ty = ctx.b.type_pointer(None, StorageClass::Uniform, ty);
    let member = int(ctx, sampler.integer_index * 2 + member);
    let ptr = ir!(ctx, access_chain, pointer_ty, sampler.sampler_var, [member]);
    Ok(ir!(ctx, load, ty, ptr, None, []))
}

pub(super) fn sample(
    ctx: &mut Ctx,
    sampler: SamplerBinding,
    coordinate: &Expr,
    args: &[Expr],
    level: Level,
    projected: bool,
) -> Result<Word, LoweringError> {
    use SamplerDimension::*;
    let dimension = sampler.ty.dimension;
    let wide = matches!(dimension, D3 | Cube | D2Array);
    let coord_ty = if wide { ctx.type_vec3 } else { ctx.type_vec2 };
    let (coordinates, _) = sample_coordinates(ctx, sampler.ty, coordinate, projected)?;
    let values = components(ctx, ctx.type_float, coordinates, wide)?;
    let cube = if dimension == Cube {
        Some(CubeFace::select(ctx, values)?)
    } else {
        None
    };
    let (normalized, layer) = match cube {
        Some(face) => {
            let [s, t, major] = face.project(ctx, values)?;
            let half = float(ctx, 0.5);
            let float_ty = ctx.type_float;
            let s = ir!(ctx, f_div, float_ty, s, major);
            let t = ir!(ctx, f_div, float_ty, t, major);
            let s = ir!(ctx, f_mul, float_ty, s, half);
            let t = ir!(ctx, f_mul, float_ty, t, half);
            (
                [
                    ir!(ctx, f_add, float_ty, s, half),
                    ir!(ctx, f_add, float_ty, t, half),
                    values[2],
                ],
                Some(face.index),
            )
        },
        None => (values, None),
    };
    let image = sampler.image(ctx)?;
    let zero = int(ctx, 0);
    let modes = state(ctx, sampler, ctx.type_ivec4, 0)?;
    let base_size = query::image_size(ctx, sampler, image, zero)?;
    let level = match (level, args) {
        (Level::Implicit, []) if ctx.stage == ShaderStage::Vertex => zero,
        (mode, args) => {
            let lambda = match (mode, args) {
                (Level::Explicit, [lod]) => lower_expr(ctx, lod)?,
                (Level::Gradient, [dx, dy]) => {
                    let dx = lower_expr(ctx, dx)?;
                    let dy = lower_expr(ctx, dy)?;
                    lod(ctx, dimension, cube, values, base_size, dx, dy)?
                },
                (Level::Implicit, [] | [_]) if ctx.stage == ShaderStage::Fragment => {
                    let dx = ir!(ctx, d_pdx, coord_ty, coordinates);
                    let dy = ir!(ctx, d_pdy, coord_ty, coordinates);
                    let lambda = lod(ctx, dimension, cube, values, base_size, dx, dy)?;
                    if let [bias] = args {
                        let bias = lower_expr(ctx, bias)?;
                        ir!(ctx, f_add, ctx.type_float, lambda, bias)
                    } else {
                        lambda
                    }
                },
                _ => {
                    return Err(unsupported(
                        "invalid integer texture level, gradient, or bias",
                    ));
                },
            };
            mip_level(ctx, sampler, image, modes, lambda)?
        },
    };
    let texels = query::image_size(ctx, sampler, image, level)?;
    let axes = if dimension == D3 { 3 } else { 2 };
    let mut address = Vec::with_capacity(if wide { 3 } else { 2 });
    for (index, coordinate) in normalized.into_iter().take(axes).enumerate() {
        let size = ir!(ctx, composite_extract, ctx.type_int, texels, [index as u32]);
        // GL cube maps always clamp for nearest filtering, regardless of wrap state.
        let wrap = if dimension == Cube {
            None
        } else {
            Some(ir!(
                ctx,
                composite_extract,
                ctx.type_int,
                modes,
                [index as u32]
            ))
        };
        address.push(nearest_texel(ctx, coordinate, size, wrap)?);
    }
    if let Some(face) = layer {
        address.push(face);
    } else if dimension == D2Array {
        // sample_coordinates already rounded the layer, but layers do not wrap.
        let size = ir!(ctx, composite_extract, ctx.type_int, texels, [2]);
        let one = int(ctx, 1);
        let last = ir!(ctx, i_sub, ctx.type_int, size, one);
        let last = ir!(ctx, convert_s_to_f, ctx.type_float, last);
        let lower = float(ctx, 0.0);
        let layer = ext(
            ctx,
            ctx.type_float,
            GLOp::FClamp,
            [normalized[2], lower, last],
        )?;
        address.push(ir!(ctx, convert_f_to_s, ctx.type_int, layer));
    }
    let address_ty = if wide { ctx.type_ivec3 } else { ctx.type_ivec2 };
    let coordinate = ir!(ctx, composite_construct, address_ty, address);
    let result = spv_type_for_kind(ctx, sampler.ty.result_kind()).expect("integer texture result");
    Ok(ir!(
        ctx,
        image_fetch,
        result,
        image,
        coordinate,
        Some(ImageOperands::LOD),
        [Operand::IdRef(level)]
    ))
}

fn components(
    ctx: &mut Ctx,
    ty: Word,
    vector: Word,
    wide: bool,
) -> Result<[Word; 3], LoweringError> {
    let x = ir!(ctx, composite_extract, ty, vector, [0]);
    let y = ir!(ctx, composite_extract, ty, vector, [1]);
    let z = if wide {
        ir!(ctx, composite_extract, ty, vector, [2])
    } else {
        ctx.b.constant_null(ty)
    };
    Ok([x, y, z])
}

fn nearest_texel(
    ctx: &mut Ctx,
    coordinate: Word,
    size: Word,
    mode: Option<Word>,
) -> Result<Word, LoweringError> {
    let ty = ctx.type_float;
    let int_ty = ctx.type_int;
    let size_f = ir!(ctx, convert_s_to_f, ty, size);
    let zero = float(ctx, 0.0);
    let one = float(ctx, 1.0);
    let clamped = ext(ctx, ty, GLOp::FClamp, [coordinate, zero, one])?;
    let scaled = ir!(ctx, f_mul, ty, clamped, size_f);
    let texel = ir!(ctx, convert_f_to_s, int_ty, scaled);
    let one_i = int(ctx, 1);
    let last = ir!(ctx, i_sub, int_ty, size, one_i);
    let clamped = ext(ctx, int_ty, GLOp::SMin, [texel, last])?;
    let Some(mode) = mode else { return Ok(clamped) };

    let repeat = ext(ctx, ty, GLOp::Fract, [coordinate])?;
    let repeat = ir!(ctx, f_mul, ty, repeat, size_f);
    let repeat = ir!(ctx, convert_f_to_s, int_ty, repeat);
    let repeat = ext(ctx, int_ty, GLOp::SMin, [repeat, last])?;

    // Reduce the floating coordinate before converting to an integer, but
    // mirror the *texel index*. Reflecting the fraction before flooring picks
    // the wrong side at exact texel boundaries in odd repeat periods.
    let two = float(ctx, 2.0);
    let period = ir!(ctx, f_div, ty, coordinate, two);
    let period = ext(ctx, ty, GLOp::Fract, [period])?;
    let double_size = ir!(ctx, i_add, int_ty, size, size);
    let double_size_f = ir!(ctx, convert_s_to_f, ty, double_size);
    let period = ir!(ctx, f_mul, ty, period, double_size_f);
    let period = ir!(ctx, convert_f_to_s, int_ty, period);
    let end = ir!(ctx, i_sub, int_ty, double_size, one_i);
    let period = ext(ctx, int_ty, GLOp::SMin, [period, end])?;
    let reflected = ir!(ctx, i_sub, int_ty, end, period);
    let mirrored = ext(ctx, int_ty, GLOp::SMin, [period, reflected])?;
    let repeat_mode = int(ctx, 0x2901);
    let mirrored_mode = int(ctx, 0x8370);
    let repeats = ir!(ctx, i_equal, ctx.type_bool, mode, repeat_mode);
    let mirrors = ir!(ctx, i_equal, ctx.type_bool, mode, mirrored_mode);
    let texel = ir!(ctx, select, int_ty, mirrors, mirrored, clamped);
    Ok(ir!(ctx, select, int_ty, repeats, repeat, texel))
}

fn lod(
    ctx: &mut Ctx,
    dimension: SamplerDimension,
    cube: Option<CubeFace>,
    direction: [Word; 3],
    base_size: Word,
    dx: Word,
    dy: Word,
) -> Result<Word, LoweringError> {
    let volume = dimension == SamplerDimension::D3;
    let ty = if volume { ctx.type_vec3 } else { ctx.type_vec2 };
    let int_ty = if volume {
        ctx.type_ivec3
    } else {
        ctx.type_ivec2
    };
    let size = if dimension == SamplerDimension::D2Array {
        ir!(ctx, vector_shuffle, int_ty, base_size, base_size, [0, 1])
    } else {
        base_size
    };
    let size = ir!(ctx, convert_s_to_f, ty, size);
    let mut scaled_derivative = |d| -> Result<Word, LoweringError> {
        let d = if let Some(face) = cube {
            let direction_gradient = components(ctx, ctx.type_float, d, true)?;
            face.derivative(ctx, direction, direction_gradient)?
        } else if dimension == SamplerDimension::D2Array {
            ir!(ctx, vector_shuffle, ty, d, d, [0, 1])
        } else {
            d
        };
        let scaled = ir!(ctx, f_mul, ty, d, size);
        ext(ctx, ctx.type_float, GLOp::Length, [scaled])
    };
    let dx = scaled_derivative(dx)?;
    let dy = scaled_derivative(dy)?;
    let epsilon = float(ctx, f32::MIN_POSITIVE);
    let rho = ext(ctx, ctx.type_float, GLOp::FMax, [dx, dy])?;
    let rho = ext(ctx, ctx.type_float, GLOp::FMax, [rho, epsilon])?;
    ext(ctx, ctx.type_float, GLOp::Log2, [rho])
}

fn mip_level(
    ctx: &mut Ctx,
    sampler: SamplerBinding,
    image: Word,
    modes: Word,
    lambda: Word,
) -> Result<Word, LoweringError> {
    let float_ty = ctx.type_float;
    let int_ty = ctx.type_int;
    let clamps = state(ctx, sampler, ctx.type_vec2, 1)?;
    let min = ir!(ctx, composite_extract, float_ty, clamps, [0]);
    let max = ir!(ctx, composite_extract, float_ty, clamps, [1]);
    let lambda = ext(ctx, float_ty, GLOp::FMax, [lambda, min])?;
    let lambda = ext(ctx, float_ty, GLOp::FMin, [lambda, max])?;
    let half = float(ctx, 0.5);
    let lambda = ir!(ctx, f_sub, float_ty, lambda, half);
    let rounded = ext(ctx, float_ty, GLOp::Ceil, [lambda])?;
    let levels = ir!(ctx, image_query_levels, int_ty, image);
    let one = int(ctx, 1);
    let last = ir!(ctx, i_sub, int_ty, levels, one);
    let last = ir!(ctx, convert_s_to_f, float_ty, last);
    let zero = float(ctx, 0.0);
    let mip = ext(ctx, float_ty, GLOp::FClamp, [rounded, zero, last])?;
    let mip = ir!(ctx, convert_f_to_s, int_ty, mip);
    let filter = ir!(ctx, composite_extract, int_ty, modes, [3]);
    let nearest_mip = int(ctx, 0x2700);
    let mipmapped = ir!(ctx, i_equal, ctx.type_bool, filter, nearest_mip);
    let base = int(ctx, 0);
    Ok(ir!(ctx, select, int_ty, mipmapped, mip, base))
}

#[derive(Clone, Copy)]
struct CubeFace {
    x_axis: Word,
    y_axis: Word,
    orientation: Word,
    index: Word,
}

impl CubeFace {
    fn select(ctx: &mut Ctx, [x, y, z]: [Word; 3]) -> Result<Self, LoweringError> {
        let ty = ctx.type_float;
        let bool_ty = ctx.type_bool;
        let ax = ext(ctx, ty, GLOp::FAbs, [x])?;
        let ay = ext(ctx, ty, GLOp::FAbs, [y])?;
        let az = ext(ctx, ty, GLOp::FAbs, [z])?;
        let x_over_y = ir!(ctx, f_ord_greater_than_equal, bool_ty, ax, ay);
        let x_over_z = ir!(ctx, f_ord_greater_than_equal, bool_ty, ax, az);
        let x_axis = ir!(ctx, logical_and, bool_ty, x_over_y, x_over_z);
        let y_over_z = ir!(ctx, f_ord_greater_than_equal, bool_ty, ay, az);
        let not_x = ir!(ctx, logical_not, bool_ty, x_axis);
        let y_axis = ir!(ctx, logical_and, bool_ty, not_x, y_over_z);
        let major = ir!(ctx, select, ty, y_axis, y, z);
        let major = ir!(ctx, select, ty, x_axis, x, major);
        let zero = float(ctx, 0.0);
        let negative = ir!(ctx, f_ord_less_than, bool_ty, major, zero);
        let plus = float(ctx, 1.0);
        let minus = float(ctx, -1.0);
        let orientation = ir!(ctx, select, ty, negative, minus, plus);
        let int_ty = ctx.type_int;
        let [zero, one, two, four] = [0, 1, 2, 4].map(|value| int(ctx, value));
        let axis = ir!(ctx, select, int_ty, y_axis, two, four);
        let axis = ir!(ctx, select, int_ty, x_axis, zero, axis);
        let negative = ir!(ctx, select, int_ty, negative, one, zero);
        let index = ir!(ctx, i_add, int_ty, axis, negative);
        Ok(Self {
            x_axis,
            y_axis,
            orientation,
            index,
        })
    }

    // Project a direction or its gradient onto the selected GL cube face.
    fn project(self, ctx: &mut Ctx, [x, y, z]: [Word; 3]) -> Result<[Word; 3], LoweringError> {
        let ty = ctx.type_float;
        let axis_s = ir!(ctx, f_mul, ty, x, self.orientation);
        let x_face_s = ir!(ctx, f_mul, ty, z, self.orientation);
        let x_face_s = ir!(ctx, f_negate, ty, x_face_s);
        let s = ir!(ctx, select, ty, self.y_axis, x, axis_s);
        let s = ir!(ctx, select, ty, self.x_axis, x_face_s, s);
        let y_face_t = ir!(ctx, f_mul, ty, z, self.orientation);
        let neg_y = ir!(ctx, f_negate, ty, y);
        let t = ir!(ctx, select, ty, self.y_axis, y_face_t, neg_y);
        let major = ir!(ctx, select, ty, self.y_axis, y, z);
        let major = ir!(ctx, select, ty, self.x_axis, x, major);
        let major = ir!(ctx, f_mul, ty, major, self.orientation);
        Ok([s, t, major])
    }

    fn derivative(
        self,
        ctx: &mut Ctx,
        position: [Word; 3],
        gradient: [Word; 3],
    ) -> Result<Word, LoweringError> {
        let [s, t, major] = self.project(ctx, position)?;
        let [ds, dt, d_major] = self.project(ctx, gradient)?;
        let ty = ctx.type_float;
        let two = float(ctx, 2.0);
        let divisor = ir!(ctx, f_mul, ty, major, major);
        let divisor = ir!(ctx, f_mul, ty, divisor, two);
        let mut quotient = |value, derivative| -> Result<Word, LoweringError> {
            let derivative = ir!(ctx, f_mul, ty, derivative, major);
            let numerator = ir!(ctx, f_mul, ty, value, d_major);
            let numerator = ir!(ctx, f_sub, ty, derivative, numerator);
            Ok(ir!(ctx, f_div, ty, numerator, divisor))
        };
        let dx = quotient(s, ds)?;
        let dy = quotient(t, dt)?;
        Ok(ir!(ctx, composite_construct, ctx.type_vec2, [dx, dy]))
    }
}
