/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Evaluate writable locations once and use the same stores for both
//! statement and expression forms of assignment.

use rspirv::spirv::Word;

use crate::ast::{AssignOp, BinOp, Expr, TypeKind, UnaryOp};
use crate::constructors::ConstructorShape;

use super::{
    Ctx, LhsTarget, LoweringError, MainCtx, OutputBinding, classify_arg_kind, emit_typed_binary,
    index, int_constant, lookup_writable_variable, lower_expr, parse_swizzle_indices,
    resolve_lhs_target, spv_type_for_kind, stage_io, store_to_output,
};

pub(super) fn assign(
    ctx: &mut Ctx,
    op: AssignOp,
    lhs: &Expr,
    rhs: &Expr,
    main: Option<&MainCtx>,
) -> Result<Word, LoweringError> {
    // Resolve all LHS address expressions (including side-effecting indices)
    // once before evaluating the RHS. The saved location, rather than a copy
    // of the old whole vector, is reused when applying the final write mask.
    let place = Place::resolve(ctx, lhs, main)?;
    let rhs_value = lower_expr(ctx, rhs)?;
    let operation = match op {
        AssignOp::Assign => None,
        AssignOp::AddAssign => Some(BinOp::Add),
        AssignOp::SubAssign => Some(BinOp::Sub),
        AssignOp::MulAssign => Some(BinOp::Mul),
        AssignOp::DivAssign => Some(BinOp::Div),
    };
    let value = if let Some(operation) = operation {
        let rhs_kind = classify_arg_kind(ctx, rhs)
            .ok_or_else(|| unsupported("compound assignment has no RHS type"))?;
        let kind = place.kind();
        let previous = place.load(ctx, lhs)?;
        emit_typed_binary(
            ctx,
            operation,
            (kind, previous),
            (rhs_kind, rhs_value),
            kind,
        )?
    } else {
        rhs_value
    };
    place.store(ctx, value)?;
    Ok(value)
}

pub(super) fn increment(ctx: &mut Ctx, op: UnaryOp, expr: &Expr) -> Result<Word, LoweringError> {
    let place = Place::resolve(ctx, expr, None)?;
    let kind = place.kind();
    let element = ConstructorShape::of(kind)
        .map(ConstructorShape::element)
        .ok_or_else(|| unsupported("increment target has no numeric element type"))?;
    let one_bits = match element {
        TypeKind::Float => 1.0_f32.to_bits(),
        TypeKind::Int | TypeKind::Uint => 1,
        _ => return Err(unsupported("increment requires numeric storage")),
    };
    let one_type = spv_type_for_kind(ctx, element).expect("numeric scalar type");
    let one = ctx.b.constant_bit32(one_type, one_bits);
    let previous = place.load(ctx, expr)?;
    let operation = match op {
        UnaryOp::PreInc | UnaryOp::PostInc => BinOp::Add,
        UnaryOp::PreDec | UnaryOp::PostDec => BinOp::Sub,
        _ => unreachable!("only increment and decrement use writable locations"),
    };
    let after = emit_typed_binary(ctx, operation, (kind, previous), (element, one), kind)?;
    place.store(ctx, after)?;
    Ok(match op {
        UnaryOp::PreInc | UnaryOp::PreDec => after,
        _ => previous,
    })
}

pub(super) enum Place<'a> {
    Pointer {
        target: LhsTarget,
        pointee: Word,
        array_length: Option<u32>,
    },
    Mask {
        target: LhsTarget,
        lanes: Vec<u32>,
        kind: TypeKind,
        width: u32,
    },
    SplitOutput {
        name: &'a str,
        binding: OutputBinding,
    },
}

impl<'a> Place<'a> {
    pub(super) fn resolve(
        ctx: &mut Ctx,
        expr: &'a Expr,
        main: Option<&MainCtx>,
    ) -> Result<Self, LoweringError> {
        match expr {
            Expr::Ident { name, .. } => {
                if let Some(variable) = lookup_writable_variable(ctx, name) {
                    let target = LhsTarget {
                        var: variable.var,
                        kind: variable.kind,
                        storage: variable.storage,
                    };
                    return Ok(Self::Pointer {
                        target,
                        pointee: variable.pointee_type,
                        array_length: variable.array_length,
                    });
                }
                if !ctx.fn_params.contains_key(name) {
                    if let Some(target) = resolve_lhs_target(ctx, name, main) {
                        return Self::pointer(ctx, target);
                    }
                    if let Some(binding) = ctx.outputs.get(name).cloned() {
                        return Ok(Self::SplitOutput { name, binding });
                    }
                }
                Err(unsupported(format!(
                    "assignment target `{name}` is not writable"
                )))
            },
            Expr::Index {
                base,
                index: subscript,
                ..
            } => {
                if let Some(target) = stage_io::output_array_element(ctx, base, subscript)? {
                    return Self::pointer(ctx, target);
                }
                match Self::resolve(ctx, base, main)? {
                    Self::Pointer {
                        target,
                        array_length,
                        ..
                    } => {
                        let (target, pointee) =
                            index::writable_element(ctx, target, array_length, subscript)?;
                        Ok(Self::Pointer {
                            target,
                            pointee,
                            array_length: None,
                        })
                    },
                    Self::Mask {
                        target,
                        lanes,
                        kind,
                        ..
                    } => {
                        let element = ConstructorShape::of(kind)
                            .expect("checked swizzle type")
                            .element();
                        let lane = if let Some(index) = subscript.integer_literal() {
                            let lane = usize::try_from(index)
                                .ok()
                                .and_then(|i| lanes.get(i))
                                .ok_or_else(|| {
                                    unsupported("swizzled subscript is out of bounds")
                                })?;
                            int_constant(ctx, *lane as i32)
                        } else {
                            // The lookup holds component numbers, not values of
                            // the vector. Selecting a destination need not load it.
                            let map_type =
                                [ctx.type_ivec2, ctx.type_ivec3, ctx.type_ivec4][lanes.len() - 2];
                            let entries: Vec<_> = lanes
                                .into_iter()
                                .map(|lane| int_constant(ctx, lane as i32))
                                .collect();
                            let map = ctx.b.constant_composite(map_type, entries);
                            let index = lower_expr(ctx, subscript)?;
                            ctx.b
                                .vector_extract_dynamic(ctx.type_int, None, map, index)
                                .map_err(build_error)?
                        };
                        Self::component(ctx, target, element, lane)
                    },
                    Self::SplitOutput { binding, .. } => {
                        if let Some(kind) = binding.kind.matrix_column()
                            && let Some(column) = subscript
                                .integer_literal()
                                .and_then(|i| usize::try_from(i).ok())
                            && let Some(&var) = binding.vars.get(column)
                        {
                            return Self::pointer(
                                ctx,
                                LhsTarget {
                                    var,
                                    kind,
                                    storage: binding.storage,
                                },
                            );
                        }
                        Err(unsupported(
                            "index does not select a writable split output column",
                        ))
                    },
                }
            },
            Expr::Member { base, field, .. } => {
                if let Some(TypeKind::Struct(index)) = classify_arg_kind(ctx, base) {
                    return Self::struct_field(ctx, base, index, field, main);
                }
                Self::swizzle(ctx, expr, base, field, main)
            },
            _ => Err(unsupported("expression is not a writable location")),
        }
    }

    fn pointer(ctx: &Ctx, target: LhsTarget) -> Result<Self, LoweringError> {
        let pointee = spv_type_for_kind(ctx, target.kind)
            .ok_or_else(|| unsupported("assignment destination type is not lowered"))?;
        Ok(Self::Pointer {
            target,
            pointee,
            array_length: None,
        })
    }

    fn struct_field(
        ctx: &mut Ctx,
        base: &'a Expr,
        structure: u32,
        field: &str,
        main: Option<&MainCtx>,
    ) -> Result<Self, LoweringError> {
        let Self::Pointer {
            target,
            array_length: None,
            ..
        } = Self::resolve(ctx, base, main)?
        else {
            return Err(unsupported("struct field does not have writable storage"));
        };
        let info = ctx
            .struct_types
            .get(structure as usize)
            .ok_or_else(|| unsupported("writable structure type is not lowered"))?;
        let (index, kind) = info
            .fields
            .get(field)
            .copied()
            .ok_or_else(|| unsupported(format!("struct field {field} not found")))?;
        let pointee = info.field_value_types[index as usize];
        let array_length = info.field_array_lengths[index as usize];
        let member = int_constant(ctx, index as i32);
        let pointer = ctx.b.type_pointer(None, target.storage, pointee);
        let var = ctx
            .b
            .access_chain(pointer, None, target.var, [member])
            .map_err(build_error)?;
        Ok(Self::Pointer {
            target: LhsTarget {
                var,
                kind,
                storage: target.storage,
            },
            pointee,
            array_length,
        })
    }

    fn component(
        ctx: &mut Ctx,
        target: LhsTarget,
        kind: TypeKind,
        index: Word,
    ) -> Result<Self, LoweringError> {
        let ty = spv_type_for_kind(ctx, kind).expect("checked swizzle component type");
        let pointer = ctx.b.type_pointer(None, target.storage, ty);
        let var = ctx
            .b
            .access_chain(pointer, None, target.var, [index])
            .map_err(build_error)?;
        Ok(Self::Pointer {
            target: LhsTarget {
                var,
                kind,
                storage: target.storage,
            },
            pointee: ty,
            array_length: None,
        })
    }

    fn swizzle(
        ctx: &mut Ctx,
        expr: &'a Expr,
        base: &'a Expr,
        field: &str,
        main: Option<&MainCtx>,
    ) -> Result<Self, LoweringError> {
        let place = Self::resolve(ctx, base, main)?;
        let Some(ConstructorShape::Vector {
            width: base_width, ..
        }) = ConstructorShape::of(place.kind())
        else {
            return Err(unsupported("swizzle destination is not a vector"));
        };
        let mut lanes = parse_swizzle_indices(field, base_width)
            .ok_or_else(|| unsupported(format!("invalid destination swizzle `.{field}`")))?;
        let (target, width) = match place {
            Self::Pointer {
                target,
                array_length: None,
                ..
            } => (target, base_width),
            Self::Pointer { .. } => return Err(unsupported("swizzle on an array")),
            Self::Mask {
                target,
                lanes: base_lanes,
                width,
                ..
            } => {
                for lane in &mut lanes {
                    *lane = base_lanes[*lane as usize];
                }
                (target, width)
            },
            Self::SplitOutput { .. } => return Err(unsupported("swizzle on a split output")),
        };
        let mut seen = [false; 4];
        for &lane in &lanes {
            if seen[lane as usize] {
                return Err(unsupported(format!(
                    "LHS swizzle `.{field}` repeats a component"
                )));
            }
            seen[lane as usize] = true;
        }
        let kind = classify_arg_kind(ctx, expr)
            .ok_or_else(|| unsupported("swizzle has no checked result type"))?;
        if let [lane] = lanes.as_slice() {
            let index = int_constant(ctx, *lane as i32);
            return Self::component(ctx, target, kind, index);
        }
        Ok(Self::Mask {
            target,
            lanes,
            kind,
            width,
        })
    }

    fn kind(&self) -> TypeKind {
        match self {
            Self::Pointer { target, .. } => target.kind,
            Self::Mask { kind, .. } => *kind,
            Self::SplitOutput { binding, .. } => binding.kind,
        }
    }

    pub(super) fn load(&self, ctx: &mut Ctx, expr: &Expr) -> Result<Word, LoweringError> {
        match self {
            Self::Pointer {
                target, pointee, ..
            } => ctx
                .b
                .load(*pointee, None, target.var, None, [])
                .map_err(build_error),
            Self::Mask {
                target,
                lanes,
                kind,
                ..
            } => {
                let base_ty = spv_type_for_kind(ctx, target.kind).expect("checked vector type");
                let ty = spv_type_for_kind(ctx, *kind).expect("checked swizzle type");
                let base = ctx
                    .b
                    .load(base_ty, None, target.var, None, [])
                    .map_err(build_error)?;
                ctx.b
                    .vector_shuffle(ty, None, base, base, lanes.iter().copied())
                    .map_err(build_error)
            },
            Self::SplitOutput { .. } => lower_expr(ctx, expr),
        }
    }

    pub(super) fn store(self, ctx: &mut Ctx, value: Word) -> Result<(), LoweringError> {
        match self {
            Self::Pointer { target, .. } => ctx
                .b
                .store(target.var, value, None, [])
                .map_err(build_error),
            Self::Mask {
                target,
                lanes,
                width,
                ..
            } => {
                let ty = spv_type_for_kind(ctx, target.kind).expect("checked vector type");
                let current = ctx
                    .b
                    .load(ty, None, target.var, None, [])
                    .map_err(build_error)?;
                let mut mask: Vec<u32> = (0..width).collect();
                for (component, lane) in lanes.into_iter().enumerate() {
                    mask[lane as usize] = width + component as u32;
                }
                let merged = ctx
                    .b
                    .vector_shuffle(ty, None, current, value, mask)
                    .map_err(build_error)?;
                ctx.b
                    .store(target.var, merged, None, [])
                    .map_err(build_error)
            },
            Self::SplitOutput { name, binding } => store_to_output(ctx, &binding, name, value),
        }
    }
}

fn unsupported(what: impl Into<String>) -> LoweringError {
    LoweringError::UnsupportedShape { what: what.into() }
}

fn build_error(error: rspirv::dr::Error) -> LoweringError {
    LoweringError::SpirvBuild(format!("{error:?}"))
}
