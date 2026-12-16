/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Decode application-owned std140 values from GPU uniform bytes. A
//! uniform array of four-word lanes preserves the external layout even
//! where WGSL's native matrix or array representation differs from std140.

use std::collections::HashMap;

use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{Decoration, StorageClass, Word};

use crate::ast::{Expr, MatrixOrder, TypeKind};
use crate::constructors::ConstructorShape;
use crate::reflect::std140::{BlockLayout, Shape, StageBlockBinding, TypeLayout};

use super::{
    Ctx, LoweringError, StageTypes, classify_arg_kind, logical_array_type, lookup_local,
    lower_expr, spv_type_for_kind,
};

pub(super) struct Registry {
    blocks: Vec<BoundBlock>,
    roots: HashMap<String, (usize, Option<usize>)>,
}

struct BoundBlock {
    layout: BlockLayout,
    bindings: Vec<Word>,
}

pub(super) fn register(
    builder: &mut Builder,
    types: StageTypes,
    declarations: &[StageBlockBinding],
) -> Registry {
    let mut blocks = Vec::new();
    let mut roots = HashMap::new();
    let mut pointer_types = HashMap::new();
    for declared in declarations {
        let next_index = blocks.len();
        let layout = &declared.layout;
        if let Some(instance) = &layout.instance {
            roots.insert(instance.clone(), (next_index, None));
        } else {
            for (member_index, member) in layout.members.iter().enumerate() {
                roots.insert(member.name.clone(), (next_index, Some(member_index)));
            }
        }
        let ptr = *pointer_types.entry(layout.byte_size).or_insert_with(|| {
            let length = builder.constant_bit32(types.uint_types[0], layout.byte_size / 16);
            let lanes = builder.type_array(types.uint_types[3], length);
            builder.decorate(lanes, Decoration::ArrayStride, [Operand::LiteralBit32(16)]);
            let block = builder.type_struct([lanes]);
            builder.decorate(block, Decoration::Block, []);
            builder.member_decorate(block, 0, Decoration::Offset, [Operand::LiteralBit32(0)]);
            builder.type_pointer(None, StorageClass::Uniform, block)
        });
        let bindings = (0..layout.array_length.unwrap_or(1))
            .map(|element| {
                let var = builder.variable(ptr, None, StorageClass::Uniform, None);
                builder.decorate(var, Decoration::DescriptorSet, [Operand::LiteralBit32(0)]);
                builder.decorate(
                    var,
                    Decoration::Binding,
                    [Operand::LiteralBit32(declared.first_binding + element)],
                );
                var
            })
            .collect();
        blocks.push(BoundBlock {
            layout: layout.clone(),
            bindings,
        });
    }
    Registry { blocks, roots }
}

enum Selection<'a> {
    Member(&'a str),
    Index(&'a Expr),
}

fn path<'a>(expr: &'a Expr, selections: &mut Vec<Selection<'a>>) -> Option<&'a str> {
    match expr {
        Expr::Ident { name, .. } => Some(name),
        Expr::Member { base, field, .. } => {
            let root = path(base, selections)?;
            selections.push(Selection::Member(field));
            Some(root)
        },
        Expr::Index { base, index, .. } => {
            let root = path(base, selections)?;
            selections.push(Selection::Index(index));
            Some(root)
        },
        _ => None,
    }
}

struct Access<'a> {
    var: Word,
    layout: TypeLayout,
    offset_words: u32,
    indices: Vec<(&'a Expr, u32, u32)>,
}

fn resolve<'a>(ctx: &Ctx, expr: &'a Expr) -> Result<Option<Access<'a>>, LoweringError> {
    if ctx.named_uniforms.roots.is_empty() {
        return Ok(None);
    }
    let mut selections = Vec::new();
    let Some(root) = path(expr, &mut selections) else {
        return Ok(None);
    };
    if lookup_local(ctx, root).is_some() || ctx.fn_params.contains_key(root) {
        return Ok(None);
    }
    let Some(&(block_index, implicit_member)) = ctx.named_uniforms.roots.get(root) else {
        return Ok(None);
    };
    let block = &ctx.named_uniforms.blocks[block_index];
    let mut selections = selections.into_iter();
    let var = if let Some(length) = block.layout.array_length {
        let Some(Selection::Index(index)) = selections.next() else {
            return Ok(None);
        };
        let index = checked_index(ctx, index, length)?
            .ok_or_else(|| unsupported("uniform block array index must be a constant integer"))?;
        block.bindings[index as usize]
    } else {
        block.bindings[0]
    };
    let member = if let Some(index) = implicit_member {
        &block.layout.members[index]
    } else {
        let Some(Selection::Member(name)) = selections.next() else {
            return Ok(None);
        };
        block
            .layout
            .members
            .iter()
            .find(|member| member.name == name)
            .ok_or_else(|| unsupported("unknown uniform block member"))?
    };
    let mut offset_words = member.byte_offset / 4;
    let mut layout = &member.layout;
    let mut indices = Vec::new();
    for selection in selections {
        match (selection, &layout.shape) {
            (Selection::Member(name), Shape::Structure { fields, .. }) => {
                let field = fields
                    .iter()
                    .find(|member| member.name == name)
                    .ok_or_else(|| unsupported("unknown uniform structure field"))?;
                offset_words += field.byte_offset / 4;
                layout = &field.layout;
            },
            (
                Selection::Index(expr),
                Shape::Array {
                    length,
                    stride,
                    element,
                },
            ) => {
                if let Some(index) = checked_index(ctx, expr, *length)? {
                    offset_words += index * (stride / 4);
                } else {
                    indices.push((expr, *length, stride / 4));
                }
                layout = element;
            },
            // A swizzle or matrix column uses the regular typed expression
            // lowerer, which will load the block value for its base.
            _ => return Ok(None),
        }
    }
    Ok(Some(Access {
        var,
        layout: layout.clone(),
        offset_words,
        indices,
    }))
}

fn checked_index(ctx: &Ctx, expr: &Expr, length: u32) -> Result<Option<u32>, LoweringError> {
    expr.integer_literal()
        .or_else(|| ctx.interface_indices.get(&expr.span()).copied())
        .map(|value| {
            u32::try_from(value)
                .ok()
                .filter(|index| *index < length)
                .ok_or_else(|| unsupported("uniform array subscript is out of bounds"))
        })
        .transpose()
}

pub(super) fn lower_access(ctx: &mut Ctx, expr: &Expr) -> Result<Option<Word>, LoweringError> {
    let Some(access) = resolve(ctx, expr)? else {
        return Ok(None);
    };
    let uint = ctx.uint_types[0];
    let mut address = ctx.b.constant_bit32(uint, access.offset_words);
    for (index, length, stride) in access.indices {
        let kind = classify_arg_kind(ctx, index);
        let mut index = lower_expr(ctx, index)?;
        if kind == Some(TypeKind::Int) {
            index = ctx.b.bitcast(uint, None, index).map_err(build_error)?;
        }
        let length = ctx.b.constant_bit32(uint, length);
        let in_bounds = ctx
            .b
            .u_less_than(ctx.type_bool, None, index, length)
            .map_err(build_error)?;
        let zero = ctx.b.constant_bit32(uint, 0);
        let index = ctx
            .b
            .select(uint, None, in_bounds, index, zero)
            .map_err(build_error)?;
        let stride = ctx.b.constant_bit32(uint, stride);
        let delta = ctx
            .b
            .i_mul(uint, None, index, stride)
            .map_err(build_error)?;
        address = ctx
            .b
            .i_add(uint, None, address, delta)
            .map_err(build_error)?;
    }
    load_value(ctx, access.var, address, &access.layout).map(Some)
}

fn load_value(
    ctx: &mut Ctx,
    var: Word,
    address: Word,
    layout: &TypeLayout,
) -> Result<Word, LoweringError> {
    let kind = layout.kind;
    let ty = spv_type_for_kind(ctx, kind)
        .ok_or_else(|| unsupported("uniform block logical type is not lowered"))?;
    match &layout.shape {
        Shape::Structure { fields, .. } => {
            let mut values = Vec::with_capacity(fields.len());
            for field in fields {
                let member = add_words(ctx, address, field.byte_offset / 4)?;
                values.push(load_value(ctx, var, member, &field.layout)?);
            }
            ctx.b
                .composite_construct(ty, None, values)
                .map_err(build_error)
        },
        Shape::Array {
            length,
            stride,
            element,
        } => {
            let array_ty = logical_array_type(ctx, ty, *length);
            let mut values = Vec::with_capacity(*length as usize);
            for index in 0..*length {
                let element_address = add_words(ctx, address, index * (stride / 4))?;
                values.push(load_value(ctx, var, element_address, element)?);
            }
            ctx.b
                .composite_construct(array_ty, None, values)
                .map_err(build_error)
        },
        Shape::Value => {
            if let Some((columns, rows)) = kind.matrix_dimensions() {
                let column = TypeKind::float_vector(rows).expect("matrix column type");
                let column_ty = spv_type_for_kind(ctx, column).expect("matrix column type");
                let mut vectors = Vec::new();
                for c in 0..columns {
                    let mut values = Vec::new();
                    for r in 0..rows {
                        let word = match layout.order {
                            MatrixOrder::ColumnMajor => c * 4 + r,
                            MatrixOrder::RowMajor => r * 4 + c,
                        };
                        let component = add_words(ctx, address, word)?;
                        values.push(load_scalar(ctx, var, component, TypeKind::Float)?);
                    }
                    vectors.push(
                        ctx.b
                            .composite_construct(column_ty, None, values)
                            .map_err(build_error)?,
                    );
                }
                return ctx
                    .b
                    .composite_construct(ty, None, vectors)
                    .map_err(build_error);
            }
            if let Some(ConstructorShape::Vector { width, element }) = ConstructorShape::of(kind) {
                let mut values = Vec::new();
                for index in 0..width {
                    let component = add_words(ctx, address, index)?;
                    values.push(load_scalar(ctx, var, component, element)?);
                }
                return ctx
                    .b
                    .composite_construct(ty, None, values)
                    .map_err(build_error);
            }
            load_scalar(ctx, var, address, kind)
        },
    }
}

fn add_words(ctx: &mut Ctx, address: Word, count: u32) -> Result<Word, LoweringError> {
    if count == 0 {
        return Ok(address);
    }
    let uint = ctx.uint_types[0];
    let count = ctx.b.constant_bit32(uint, count);
    ctx.b.i_add(uint, None, address, count).map_err(build_error)
}

fn load_scalar(
    ctx: &mut Ctx,
    var: Word,
    address: Word,
    kind: TypeKind,
) -> Result<Word, LoweringError> {
    let uint = ctx.uint_types[0];
    let zero = ctx.b.constant_bit32(uint, 0);
    let four = ctx.b.constant_bit32(uint, 4);
    let row = ctx
        .b
        .u_div(uint, None, address, four)
        .map_err(build_error)?;
    let lane = ctx
        .b
        .u_mod(uint, None, address, four)
        .map_err(build_error)?;
    let pointer = ctx.b.type_pointer(None, StorageClass::Uniform, uint);
    let slot = ctx
        .b
        .access_chain(pointer, None, var, [zero, row, lane])
        .map_err(build_error)?;
    let word = ctx
        .b
        .load(uint, None, slot, None, [])
        .map_err(build_error)?;
    match kind {
        TypeKind::Uint => Ok(word),
        TypeKind::Bool => ctx
            .b
            .i_not_equal(ctx.type_bool, None, word, zero)
            .map_err(build_error),
        TypeKind::Int => ctx.b.bitcast(ctx.type_int, None, word).map_err(build_error),
        TypeKind::Float => ctx
            .b
            .bitcast(ctx.type_float, None, word)
            .map_err(build_error),
        _ => Err(unsupported(
            "uniform buffer word does not have a scalar type",
        )),
    }
}

fn unsupported(what: &str) -> LoweringError {
    LoweringError::UnsupportedShape { what: what.into() }
}

fn build_error(error: rspirv::dr::Error) -> LoweringError {
    LoweringError::SpirvBuild(format!("{error:?}"))
}
