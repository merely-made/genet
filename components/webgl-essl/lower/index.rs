/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use rspirv::spirv::{StorageClass, Word};

use crate::ast::{Expr, TypeKind};
use crate::constructors::ConstructorShape;

use super::{
    Ctx, LhsTarget, LoweringError, UniformArray, classify_arg_kind, int_constant,
    known_array_constants, lookup_writable_variable, lower_expr, spv_type_for_kind,
};

pub(super) fn writable_element(
    ctx: &mut Ctx,
    target: LhsTarget,
    array_length: Option<u32>,
    index: &Expr,
) -> Result<(LhsTarget, Word), LoweringError> {
    let (width, element) = if let Some(length) = array_length {
        (length, target.kind)
    } else {
        match ConstructorShape::of(target.kind) {
            Some(ConstructorShape::Vector { width, element }) => (width, element),
            Some(ConstructorShape::Matrix { columns, .. }) => (
                columns,
                target.kind.matrix_column().expect("matrix column type"),
            ),
            _ => {
                return Err(LoweringError::UnsupportedShape {
                    what: format!("cannot subscript writable {:?}", target.kind),
                });
            },
        }
    };
    if !matches!(
        classify_arg_kind(ctx, index),
        Some(TypeKind::Int | TypeKind::Uint)
    ) {
        return Err(LoweringError::UnsupportedShape {
            what: "subscript must be an integer".into(),
        });
    }
    let literal = index.integer_literal().or_else(|| {
        array_length?;
        known_array_constants(ctx)
            .indices
            .get(&index.span())
            .copied()
    });
    if literal.is_some_and(|i| i < 0 || i >= i64::from(width)) {
        return Err(LoweringError::UnsupportedShape {
            what: format!("subscript is out of bounds for {:?}", target.kind),
        });
    }
    let index = lower_expr(ctx, index)?;
    let element_ty = spv_type_for_kind(ctx, element).expect("allocated subscript type");
    let pointer_ty = ctx.b.type_pointer(None, target.storage, element_ty);
    let chain = ctx
        .b
        .access_chain(pointer_ty, None, target.var, [index])
        .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))?;
    Ok((
        LhsTarget {
            var: chain,
            kind: element,
            storage: target.storage,
        },
        element_ty,
    ))
}

pub(super) fn lower_index_rhs(
    ctx: &mut Ctx,
    base: &Expr,
    index: &Expr,
) -> Result<Word, LoweringError> {
    if let Expr::Ident { name, .. } = base
        && let Some(variable) = lookup_writable_variable(ctx, name)
        && variable.array_length.is_some()
    {
        let target = LhsTarget {
            var: variable.var,
            kind: variable.kind,
            storage: variable.storage,
        };
        let (target, ty) = writable_element(ctx, target, variable.array_length, index)?;
        return ctx
            .b
            .load(ty, None, target.var, None, [])
            .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")));
    }
    if let Some(target) = super::stage_io::output_array_element(ctx, base, index)? {
        let ty = spv_type_for_kind(ctx, target.kind).expect("fragment output element type");
        return ctx
            .b
            .load(ty, None, target.var, None, [])
            .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")));
    }
    if let Expr::Ident { name, .. } = base
        && !ctx.fn_params.contains_key(name)
        && lookup_writable_variable(ctx, name).is_none()
        && let Some(binding) = ctx.uniforms.get(name)
        && let Some(array) = binding.array
    {
        return load_uniform_element(
            ctx,
            binding.member_index,
            binding.pointee_type,
            binding.kind,
            array,
            index,
        );
    }
    let kind = classify_arg_kind(ctx, base).ok_or_else(|| LoweringError::UnsupportedShape {
        what: "subscript base type unknown".into(),
    })?;
    if let Expr::Member {
        base: owner, field, ..
    } = base
        && let Some(TypeKind::Struct(struct_index)) = classify_arg_kind(ctx, owner)
        && let Some(structure) = ctx.struct_types.get(struct_index as usize)
        && let Some(&(field_index, _)) = structure.fields.get(field)
        && let Some(length) = structure.field_array_lengths[field_index as usize]
    {
        let array_ty = structure.field_value_types[field_index as usize];
        return lower_struct_array_element(ctx, base, index, array_ty, kind, length);
    }
    let (width, element) = match ConstructorShape::of(kind) {
        Some(ConstructorShape::Vector { width, element }) => (width, element),
        Some(ConstructorShape::Matrix { columns, .. }) => {
            (columns, kind.matrix_column().expect("matrix column type"))
        },
        _ => {
            return Err(LoweringError::UnsupportedShape {
                what: format!("indexing on {kind:?} is not lowered"),
            });
        },
    };
    if !matches!(
        classify_arg_kind(ctx, index),
        Some(TypeKind::Int | TypeKind::Uint)
    ) {
        return Err(LoweringError::UnsupportedShape {
            what: "subscript must be an integer".into(),
        });
    }
    let element_ty = spv_type_for_kind(ctx, element).expect("numeric component type");
    let Some(raw_index) = index.integer_literal() else {
        if let Some((columns, rows)) = kind.matrix_dimensions() {
            return lower_dynamic_matrix_column(ctx, base, index, element_ty, columns, rows);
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
            && lookup_writable_variable(ctx, name).is_none()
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

fn lower_struct_array_element(
    ctx: &mut Ctx,
    base: &Expr,
    index: &Expr,
    array_ty: Word,
    kind: TypeKind,
    length: u32,
) -> Result<Word, LoweringError> {
    let ty = spv_type_for_kind(ctx, kind).expect("logical array element type");
    let value = lower_expr(ctx, base)?;
    let build_error = |e| LoweringError::SpirvBuild(format!("{e:?}"));
    if let Some(index) = index.integer_literal() {
        let index = u32::try_from(index)
            .ok()
            .filter(|index| *index < length)
            .ok_or_else(|| LoweringError::UnsupportedShape {
                what: "structure array subscript is out of bounds".into(),
            })?;
        return ctx
            .b
            .composite_extract(ty, None, value, [index])
            .map_err(build_error);
    }

    // Dynamic extraction of a value array needs an address. A scratch
    // Function variable must be declared in the entry block, even when
    // the access itself is in a branch or loop.
    let array_pointer = ctx.b.type_pointer(None, StorageClass::Function, array_ty);
    let scratch = super::function_args::scratch_variable(ctx, array_pointer)?;
    ctx.b.store(scratch, value, None, []).map_err(build_error)?;
    let index = lower_expr(ctx, index)?;
    let pointer = ctx.b.type_pointer(None, StorageClass::Function, ty);
    let element = ctx
        .b
        .access_chain(pointer, None, scratch, [index])
        .map_err(build_error)?;
    ctx.b.load(ty, None, element, None, []).map_err(build_error)
}

fn lower_dynamic_matrix_column(
    ctx: &mut Ctx,
    base: &Expr,
    index: &Expr,
    column_ty: Word,
    columns: u32,
    rows: u32,
) -> Result<Word, LoweringError> {
    let index_ty = if classify_arg_kind(ctx, index) == Some(TypeKind::Uint) {
        ctx.uint_types[0]
    } else {
        ctx.type_int
    };
    let value = lower_expr(ctx, base)?;
    let index = lower_expr(ctx, index)?;
    let boolean = ctx.type_bool;
    let mask = [ctx.type_bvec2, ctx.type_bvec3, ctx.type_bvec4][rows as usize - 2];
    let error = |e| LoweringError::SpirvBuild(format!("{e:?}"));
    // SPIR-V has no dynamic matrix extract on a value. Select among its
    // statically extracted columns, keeping the base/index evaluation once.
    // ESSL leaves a nonconstant out-of-range read undefined.
    let mut selected = ctx
        .b
        .composite_extract(column_ty, None, value, [0])
        .map_err(error)?;
    for column in 1..columns {
        let column_index = ctx.b.constant_bit32(index_ty, column);
        let matches = ctx
            .b
            .i_equal(boolean, None, index, column_index)
            .map_err(error)?;
        let mask = ctx
            .b
            .composite_construct(mask, None, std::iter::repeat_n(matches, rows as usize))
            .map_err(error)?;
        let candidate = ctx
            .b
            .composite_extract(column_ty, None, value, [column])
            .map_err(error)?;
        selected = ctx
            .b
            .select(column_ty, None, mask, candidate, selected)
            .map_err(error)?;
    }
    Ok(selected)
}

/// Default uniforms use a physical padded/encoded array layout. An input
/// argument receives ordinary ESSL values in the callee's logical array.
pub(super) fn input_array_value(
    ctx: &mut Ctx,
    arg: &Expr,
    logical: Word,
    length: u32,
) -> Result<Word, LoweringError> {
    if let Expr::Ident { name, .. } = arg
        && lookup_writable_variable(ctx, name).is_none()
        && let Some(binding) = ctx.uniforms.get(name)
        && let Some(array) = binding.array
    {
        let (member, element, kind) = (binding.member_index, binding.pointee_type, binding.kind);
        if length != array.length || length as usize > crate::ast::MAX_EXPR_NODES {
            return Err(LoweringError::UnsupportedShape {
                what: format!(
                    "uniform array {name} does not match the input parameter's supported size"
                ),
            });
        }
        let mut elements = Vec::with_capacity(length as usize);
        for index in 0..length {
            let value_index = int_constant(ctx, index as i32);
            elements.push(load_uniform_value_at(
                ctx,
                member,
                element,
                kind,
                array,
                value_index,
            )?);
        }
        return ctx
            .b
            .composite_construct(logical, None, elements)
            .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")));
    }
    lower_expr(ctx, arg)
}

fn load_uniform_element(
    ctx: &mut Ctx,
    member: u32,
    element_ty: Word,
    kind: TypeKind,
    array: UniformArray,
    index: &Expr,
) -> Result<Word, LoweringError> {
    if !matches!(
        classify_arg_kind(ctx, index),
        Some(TypeKind::Int | TypeKind::Uint)
    ) {
        return Err(LoweringError::UnsupportedShape {
            what: "uniform array subscript must be an integer".into(),
        });
    }
    if let Some(index) = index.integer_literal()
        && !(0..i64::from(array.length)).contains(&index)
    {
        return Err(LoweringError::UnsupportedShape {
            what: format!("uniform array subscript {index} is out of bounds"),
        });
    }
    let value_index = lower_expr(ctx, index)?;
    load_uniform_value_at(ctx, member, element_ty, kind, array, value_index)
}

fn load_uniform_value_at(
    ctx: &mut Ctx,
    member: u32,
    element_ty: Word,
    kind: TypeKind,
    array: UniformArray,
    value_index: Word,
) -> Result<Word, LoweringError> {
    let member_index = int_constant(ctx, member as i32);
    let mut indices = vec![member_index, value_index];
    if array.padded {
        // The real value is the first member of the array's padded element.
        indices.push(int_constant(ctx, 0));
    }
    let base = ctx
        .uniform_block_var
        .expect("uniform arrays are stored in the uniform block");
    let ptr_ty = ctx.b.type_pointer(None, StorageClass::Uniform, element_ty);
    let ptr = ctx
        .b
        .access_chain(ptr_ty, None, base, indices)
        .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))?;
    super::uniforms::load_value(ctx, kind, element_ty, ptr, &[])
}
