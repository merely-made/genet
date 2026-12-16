/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use naga::{
    Arena, BinaryOperator, Binding, Block, BuiltIn, Expression, Handle, Literal, Module,
    ShaderStage, Span, Statement, TypeInner,
};

use super::LoweringError;

/// Convert ESSL `-w <= z <= w` to WebGPU `0 <= z <= w` on the
/// raster entry point only. The caller-visible ESSL value and the
/// transform feedback function must still see the original position.
pub(super) fn map_clip_depth(module: &mut Module) -> Result<(), LoweringError> {
    for entry in module
        .entry_points
        .iter_mut()
        .filter(|entry| entry.stage == ShaderStage::Vertex)
    {
        let function = &mut entry.function;
        let result = function.result.as_ref().ok_or_else(invalid_position)?;
        let Some(&Statement::Return {
            value: Some(returned),
        }) = function.body.last()
        else {
            return Err(invalid_position());
        };
        let last = function.body.len() - 1;
        let mut structure = None;
        let (position, ty) = if is_position(result.binding.as_ref()) {
            (returned, result.ty)
        } else {
            let TypeInner::Struct { members, .. } = &module.types[result.ty].inner else {
                return Err(invalid_position());
            };
            let index = members
                .iter()
                .position(|member| is_position(member.binding.as_ref()))
                .ok_or_else(invalid_position)?;
            let Expression::Compose { components, .. } = &function.expressions[returned] else {
                return Err(invalid_position());
            };
            structure = Some((index, components.clone()));
            (components[index], members[index].ty)
        };

        let expressions = &mut function.expressions;
        let half = push(expressions, Expression::Literal(Literal::F32(0.5)));
        let start = expressions.len();
        let [x, y, z, w] = [0, 1, 2, 3].map(|index| {
            push(
                expressions,
                Expression::AccessIndex {
                    base: position,
                    index,
                },
            )
        });
        // Halve each term before adding so representable, near-limit
        // positive clip coordinates don't overflow on the addition.
        let [half_z, half_w] = [z, w].map(|left| {
            push(
                expressions,
                Expression::Binary {
                    op: BinaryOperator::Multiply,
                    left,
                    right: half,
                },
            )
        });
        let depth = push(
            expressions,
            Expression::Binary {
                op: BinaryOperator::Add,
                left: half_z,
                right: half_w,
            },
        );
        let mapped = push(
            expressions,
            Expression::Compose {
                ty,
                components: vec![x, y, depth, w],
            },
        );
        let returned = if let Some((index, mut components)) = structure {
            components[index] = mapped;
            push(
                expressions,
                Expression::Compose {
                    ty: result.ty,
                    components,
                },
            )
        } else {
            mapped
        };
        function.body.splice(
            last..,
            Block::from_vec(vec![
                Statement::Emit(expressions.range_from(start)),
                Statement::Return {
                    value: Some(returned),
                },
            ]),
        );
    }
    Ok(())
}

fn is_position(binding: Option<&Binding>) -> bool {
    matches!(binding, Some(Binding::BuiltIn(BuiltIn::Position { .. })))
}

fn invalid_position() -> LoweringError {
    LoweringError::NagaParse("raster vertex adapter has no clip position result".into())
}

fn push(arena: &mut Arena<Expression>, value: Expression) -> Handle<Expression> {
    arena.append(value, Span::UNDEFINED)
}
