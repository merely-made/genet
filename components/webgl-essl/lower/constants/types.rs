/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use naga::proc::Alignment;
use naga::{Expression, Handle, Scalar, Span, StructMember, Type, TypeInner, VectorSize};

use crate::ast::{Expr, TypeKind};
use crate::constructors::ConstructorShape;

use super::{FoldResult, Folded, Folder};

impl Folder<'_> {
    pub(super) fn members(&self, kind: TypeKind) -> FoldResult<Option<Vec<TypeKind>>> {
        Ok(match ConstructorShape::of(kind) {
            Some(ConstructorShape::Scalar(_)) => None,
            Some(ConstructorShape::Vector { element, width }) => {
                Some(vec![element; width as usize])
            },
            Some(ConstructorShape::Matrix { columns, .. }) => {
                Some(vec![
                    kind.matrix_column().expect("matrix column type");
                    columns as usize
                ])
            },
            None => match kind {
                TypeKind::Struct(index) => Some(
                    self.structs
                        .get(index as usize)
                        .ok_or("unknown constant structure")?
                        .fields
                        .iter()
                        .map(|field| field.ty.kind)
                        .collect(),
                ),
                _ => return Err(format!("{kind:?} cannot be a constant")),
            },
        })
    }

    pub(super) fn compose(&mut self, kind: TypeKind, components: Vec<Folded>) -> FoldResult {
        let ty = self.naga_type(kind)?;
        self.append(Expression::Compose { ty, components })
    }

    pub(super) fn fold_member(
        &mut self,
        base: &Expr,
        field: &str,
        result_kind: TypeKind,
    ) -> FoldResult {
        let base_kind = self.kind(base)?;
        let value = self.fold(base)?;
        if let TypeKind::Struct(index) = base_kind {
            let field_index = self.structs[index as usize]
                .fields
                .iter()
                .position(|member| member.name == field)
                .ok_or("unknown constant data member")?;
            return self.access(value, field_index as u32);
        }
        let Some(ConstructorShape::Vector { width, .. }) = ConstructorShape::of(base_kind) else {
            return Err("constant swizzle needs a vector".into());
        };
        let indices =
            super::super::parse_swizzle_indices(field, width).ok_or("invalid constant swizzle")?;
        if let [index] = indices.as_slice() {
            return self.access(value, *index);
        }
        let components = indices
            .into_iter()
            .map(|i| self.access(value, i))
            .collect::<FoldResult<_>>()?;
        self.compose(result_kind, components)
    }

    pub(super) fn naga_type(&mut self, kind: TypeKind) -> FoldResult<Handle<Type>> {
        let inner = match ConstructorShape::of(kind) {
            Some(ConstructorShape::Scalar(element)) => TypeInner::Scalar(scalar(element)),
            Some(ConstructorShape::Vector { width, element }) => TypeInner::Vector {
                size: size(width),
                scalar: scalar(element),
            },
            Some(ConstructorShape::Matrix { columns, rows }) => TypeInner::Matrix {
                columns: size(columns),
                rows: size(rows),
                scalar: Scalar::F32,
            },
            None => match kind {
                TypeKind::Struct(index) => self.naga_struct(index)?,
                _ => return Err(format!("unsupported constant type {kind:?}")),
            },
        };
        Ok(self
            .module
            .types
            .insert(Type { name: None, inner }, Span::UNDEFINED))
    }

    fn naga_struct(&mut self, index: u32) -> FoldResult<TypeInner> {
        let decl = self
            .structs
            .get(index as usize)
            .copied()
            .ok_or("unknown constant structure")?;
        let mut members = Vec::new();
        let mut alignment = Alignment::ONE;
        let mut offset = 0;
        for field in &decl.fields {
            let ty = self.naga_type(field.ty.kind)?;
            self.layout
                .update(self.module.to_ctx())
                .map_err(|e| e.to_string())?;
            let layout = self.layout[ty];
            alignment = alignment.max(layout.alignment);
            offset = layout.alignment.round_up(offset);
            members.push(StructMember {
                name: Some(field.name.clone()),
                ty,
                offset,
                binding: None,
            });
            offset = offset
                .checked_add(layout.size)
                .filter(|&size| size <= naga::valid::MAX_TYPE_SIZE)
                .ok_or("constant structure exceeds the type size limit")?;
        }
        Ok(TypeInner::Struct {
            members,
            span: alignment.round_up(offset),
        })
    }
}

fn scalar(kind: TypeKind) -> Scalar {
    match kind {
        TypeKind::Float => Scalar::F32,
        TypeKind::Int => Scalar::I32,
        TypeKind::Uint => Scalar::U32,
        TypeKind::Bool => Scalar::BOOL,
        _ => unreachable!("numeric scalar kind"),
    }
}

fn size(width: u32) -> VectorSize {
    match width {
        2 => VectorSize::Bi,
        3 => VectorSize::Tri,
        4 => VectorSize::Quad,
        _ => unreachable!("ESSL vector width"),
    }
}
