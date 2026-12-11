/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Pure type rules consumed by the typecheck visitor: binary-op
//! result types, unary-op result types, constructor signatures, and
//! swizzle field rules. Each function is `Option<TypeKind>` returning
//! so the visitor can route a `None` result into a diagnostic.

use crate::ast::{BinOp, TypeKind, UnaryOp};
use crate::constructors::{ConstructorShape, matrix_product, numeric_constructor};

/// Result type for a binary operator on already-typed operands.
/// Returns None when the operand pair does not match any ESSL rule.
pub(super) fn binary_result(op: BinOp, lhs: TypeKind, rhs: TypeKind) -> Option<TypeKind> {
    use BinOp::*;
    use TypeKind::*;
    match op {
        Add | Sub | Mul | Div => arithmetic_result(op, lhs, rhs),
        Rem => common_integer_kind(lhs, rhs),
        Lt | Le | Gt | Ge => {
            if matches!(lhs, Int | Uint | Float) && lhs == rhs {
                Some(Bool)
            } else {
                None
            }
        },
        Eq | Ne => {
            // Any same-type comparison; result is bool. Void is the
            // only type that can never participate.
            if lhs == rhs && !matches!(lhs, Void) {
                Some(Bool)
            } else {
                None
            }
        },
        LogAnd | LogXor | LogOr => {
            if lhs == Bool && rhs == Bool {
                Some(Bool)
            } else {
                None
            }
        },
        // Shifts preserve the left type and do not require equal signedness.
        Shl | Shr => {
            let (_, left_width) = integer_shape(lhs)?;
            let (_, right_width) = integer_shape(rhs)?;
            (right_width == 1 || right_width == left_width).then_some(lhs)
        },
        BitAnd | BitOr | BitXor => common_integer_kind(lhs, rhs),
    }
}

fn arithmetic_result(op: BinOp, lhs: TypeKind, rhs: TypeKind) -> Option<TypeKind> {
    use BinOp::*;
    use TypeKind::*;
    if integer_shape(lhs).is_some() || integer_shape(rhs).is_some() {
        return common_integer_kind(lhs, rhs);
    }
    let left = ConstructorShape::of(lhs)?;
    let right = ConstructorShape::of(rhs)?;
    if left.element() != Float || right.element() != Float {
        return None;
    }
    match (left, right) {
        (ConstructorShape::Scalar(_), _) => Some(rhs),
        (_, ConstructorShape::Scalar(_)) => Some(lhs),
        (ConstructorShape::Matrix { .. }, _) | (_, ConstructorShape::Matrix { .. })
            if op == Mul =>
        {
            matrix_product(lhs, rhs)
        },
        _ if lhs == rhs => Some(lhs),
        _ => None,
    }
}

fn integer_shape(kind: TypeKind) -> Option<(TypeKind, u32)> {
    use crate::constructors::ConstructorShape;
    let shape = ConstructorShape::of(kind)?;
    let element = shape.element();
    matches!(element, TypeKind::Int | TypeKind::Uint).then_some((element, shape.components()))
}

fn common_integer_kind(lhs: TypeKind, rhs: TypeKind) -> Option<TypeKind> {
    let (left, left_width) = integer_shape(lhs)?;
    let (right, right_width) = integer_shape(rhs)?;
    if left != right {
        return None;
    }
    match (left_width, right_width) {
        (1, _) => Some(rhs),
        (_, 1) => Some(lhs),
        (left, right) if left == right => Some(lhs),
        _ => None,
    }
}

/// Result type for a prefix or postfix unary operator. Returns None
/// when the operator does not accept the operand type.
pub(super) fn unary_result(op: UnaryOp, operand: TypeKind) -> Option<TypeKind> {
    use TypeKind::*;
    use UnaryOp::*;
    match op {
        Neg | Pos | PreInc | PreDec | PostInc | PostDec => {
            (ConstructorShape::of(operand)?.element() != Bool).then_some(operand)
        },
        Not => {
            if operand == Bool {
                Some(Bool)
            } else {
                None
            }
        },
        // ESSL 3.00 only. Operand must be integer family.
        BitNot => integer_shape(operand).map(|_| operand),
    }
}

/// Result type for `vec_n(args)` / `mat_n(args)` / `float(arg)` etc.
/// Check scalar conversion and vector/matrix arguments under ESSL §5.4.
pub(super) fn constructor_result(name: &str, args: &[TypeKind], version: u32) -> Option<TypeKind> {
    let (kind, shape) = numeric_constructor(name, version)?;
    shape.accepts(args).then_some(kind)
}

fn vec_size(ty: TypeKind) -> Option<u32> {
    match ty {
        TypeKind::Vec2 | TypeKind::Bvec2 | TypeKind::Ivec2 | TypeKind::Uvec2 => Some(2),
        TypeKind::Vec3 | TypeKind::Bvec3 | TypeKind::Ivec3 | TypeKind::Uvec3 => Some(3),
        TypeKind::Vec4 | TypeKind::Bvec4 | TypeKind::Ivec4 | TypeKind::Uvec4 => Some(4),
        _ => None,
    }
}

/// Swizzle result: `<vec>.field` where field is 1-4 chars from one of
/// the three swizzle sets (xyzw / rgba / stpq), each indexing within
/// the base vector's size.
pub(super) fn swizzle_result(base: TypeKind, field: &str) -> Option<TypeKind> {
    let base_size = vec_size(base)?;
    let chars: Vec<char> = field.chars().collect();
    if chars.is_empty() || chars.len() > 4 {
        return None;
    }
    const SWIZZLE_SETS: [&[char]; 3] = [
        &['x', 'y', 'z', 'w'],
        &['r', 'g', 'b', 'a'],
        &['s', 't', 'p', 'q'],
    ];
    let set = SWIZZLE_SETS
        .iter()
        .find(|s| chars.iter().all(|c| s.contains(c)))?;
    for c in &chars {
        let idx = set.iter().position(|sc| sc == c)? as u32;
        if idx >= base_size {
            return None;
        }
    }
    enum ElementKind {
        Float,
        Bool,
        Int,
        Uint,
    }
    let element = match base {
        TypeKind::Bvec2 | TypeKind::Bvec3 | TypeKind::Bvec4 => ElementKind::Bool,
        TypeKind::Ivec2 | TypeKind::Ivec3 | TypeKind::Ivec4 => ElementKind::Int,
        TypeKind::Uvec2 | TypeKind::Uvec3 | TypeKind::Uvec4 => ElementKind::Uint,
        _ => ElementKind::Float,
    };
    match (chars.len(), element) {
        (1, ElementKind::Float) => Some(TypeKind::Float),
        (1, ElementKind::Bool) => Some(TypeKind::Bool),
        (1, ElementKind::Int) => Some(TypeKind::Int),
        (1, ElementKind::Uint) => Some(TypeKind::Uint),
        (2, ElementKind::Float) => Some(TypeKind::Vec2),
        (2, ElementKind::Bool) => Some(TypeKind::Bvec2),
        (2, ElementKind::Int) => Some(TypeKind::Ivec2),
        (2, ElementKind::Uint) => Some(TypeKind::Uvec2),
        (3, ElementKind::Float) => Some(TypeKind::Vec3),
        (3, ElementKind::Bool) => Some(TypeKind::Bvec3),
        (3, ElementKind::Int) => Some(TypeKind::Ivec3),
        (3, ElementKind::Uint) => Some(TypeKind::Uvec3),
        (4, ElementKind::Float) => Some(TypeKind::Vec4),
        (4, ElementKind::Bool) => Some(TypeKind::Bvec4),
        (4, ElementKind::Int) => Some(TypeKind::Ivec4),
        (4, ElementKind::Uint) => Some(TypeKind::Uvec4),
        _ => None,
    }
}
