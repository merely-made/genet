/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Component shapes shared by numeric constructor checking and emission.

use crate::ast::TypeKind;
use crate::token::Keyword;

#[derive(Clone, Copy)]
pub(crate) enum ConstructorShape {
    Scalar(TypeKind),
    Vector { element: TypeKind, width: u32 },
    Matrix { columns: u32, rows: u32 },
}

impl ConstructorShape {
    pub(crate) fn of(kind: TypeKind) -> Option<Self> {
        use TypeKind::*;
        let vector = |element, width| Self::Vector { element, width };
        Some(match kind {
            Float | Int | Uint | Bool => Self::Scalar(kind),
            Vec2 => vector(Float, 2),
            Vec3 => vector(Float, 3),
            Vec4 => vector(Float, 4),
            Ivec2 => vector(Int, 2),
            Ivec3 => vector(Int, 3),
            Ivec4 => vector(Int, 4),
            Uvec2 => vector(Uint, 2),
            Uvec3 => vector(Uint, 3),
            Uvec4 => vector(Uint, 4),
            Bvec2 => vector(Bool, 2),
            Bvec3 => vector(Bool, 3),
            Bvec4 => vector(Bool, 4),
            _ => {
                let (columns, rows) = kind.matrix_dimensions()?;
                Self::Matrix { columns, rows }
            },
        })
    }

    pub(crate) fn element(self) -> TypeKind {
        match self {
            Self::Scalar(kind) | Self::Vector { element: kind, .. } => kind,
            Self::Matrix { .. } => TypeKind::Float,
        }
    }

    pub(crate) fn components(self) -> u32 {
        match self {
            Self::Scalar(_) => 1,
            Self::Vector { width, .. } => width,
            Self::Matrix { columns, rows } => columns * rows,
        }
    }

    pub(crate) fn accepts(self, args: &[TypeKind]) -> bool {
        let Some((last, prefix)) = args.split_last() else {
            return false;
        };
        let Some(last) = Self::of(*last) else {
            return false;
        };
        if prefix.is_empty() {
            match (self, last) {
                (Self::Scalar(_), _)
                | (_, Self::Scalar(_))
                | (Self::Matrix { .. }, Self::Matrix { .. }) => return true,
                _ => {},
            }
        }
        // A matrix-to-matrix conversion takes one argument, not a stream of
        // components. A vector constructor can consume a matrix's components.
        let components = |shape| match (self, shape) {
            (Self::Matrix { .. }, Self::Matrix { .. }) => None,
            (_, shape) => Some(shape.components()),
        };
        let needed = self.components();
        let Some(before_last) = prefix.iter().try_fold(0u32, |used, &kind| {
            used.checked_add(components(Self::of(kind)?)?)
        }) else {
            return false;
        };
        // The last argument can have unused trailing components, but every
        // argument must contribute at least one component (ESSL §5.4).
        before_last < needed && components(last).is_some_and(|count| count >= needed - before_last)
    }
}

pub(crate) fn numeric_constructor(
    name: &str,
    version: u32,
) -> Option<(TypeKind, ConstructorShape)> {
    let kind = TypeKind::from_keyword(Keyword::from_word_for_version(name, version)?)?;
    Some((kind, ConstructorShape::of(kind)?))
}

pub(crate) fn matrix_product(lhs: TypeKind, rhs: TypeKind) -> Option<TypeKind> {
    match (lhs.matrix_dimensions(), rhs.matrix_dimensions()) {
        (Some((left_columns, left_rows)), Some((right_columns, right_rows)))
            if left_columns == right_rows =>
        {
            TypeKind::matrix_kind(right_columns, left_rows)
        },
        (Some((columns, rows)), None) if TypeKind::float_vector(columns) == Some(rhs) => {
            TypeKind::float_vector(rows)
        },
        (None, Some((columns, rows))) if TypeKind::float_vector(rows) == Some(lhs) => {
            TypeKind::float_vector(columns)
        },
        _ => None,
    }
}
