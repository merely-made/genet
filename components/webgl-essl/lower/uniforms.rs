/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::collections::HashMap;

use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{Decoration, StorageClass, Word};

use crate::ast::{ExternalDecl, StorageQualifier, TranslationUnit, TypeKind};
use crate::reflect::LinkedProgramPlan;

use super::{LoweringError, StageTypes, UniformArray, UniformBinding};

struct Element {
    ty: Word,
    size: u32,
    align: u32,
    matrix_stride: Option<u32>,
}

struct Member {
    name: String,
    ty: Word,
    offset: u32,
    size: u32,
    element: Element,
    kind: TypeKind,
    array: Option<UniformArray>,
}

pub(super) fn register(
    b: &mut Builder,
    tu: &TranslationUnit,
    numeric: StageTypes,
    matrices: [Word; 3],
    plan: Option<&LinkedProgramPlan>,
) -> Result<(HashMap<String, UniformBinding>, Option<Word>), LoweringError> {
    let declarations: Vec<_> = if let Some(plan) = plan {
        plan.uniforms
            .iter()
            .map(|uniform| (uniform.name.as_str(), uniform.kind, uniform.array_length))
            .collect()
    } else {
        tu.decls
            .iter()
            .filter_map(|decl| match decl {
                ExternalDecl::Global(global) if global.storage == StorageQualifier::Uniform => {
                    Some((global.name.as_str(), global.ty.kind, global.array_length))
                },
                _ => None,
            })
            .collect()
    };
    let index_ty = numeric.int_types[0];
    let mut array_types = HashMap::new();
    let mut padded_types = HashMap::new();
    let mut members = Vec::new();
    let mut offset = 0u32;
    for (name, kind, length) in declarations {
        let Some(element) = element_type(kind, numeric, matrices) else {
            if length.is_some() {
                return Err(LoweringError::UnsupportedShape {
                    what: format!("uniform arrays of {kind:?} are not lowered: `{name}`"),
                });
            }
            continue;
        };
        let too_large = || LoweringError::UnsupportedShape {
            what: format!("uniform storage size overflow for `{name}`"),
        };
        let (ty, size, align, array) = if let Some(length) = length {
            let stride = element.size.div_ceil(16) * 16;
            let size = length.checked_mul(stride).ok_or_else(too_large)?;
            let padded = element.size < 16 && element.align < 16;
            let array_element = if padded {
                *padded_types
                    .entry(element.ty)
                    .or_insert_with(|| padded_element_type(b, element.ty, element.size, index_ty))
            } else {
                element.ty
            };
            let ty = *array_types
                .entry((array_element, length))
                .or_insert_with(|| {
                    let length = b.constant_bit32(index_ty, length);
                    let ty = b.type_array(array_element, length);
                    b.decorate(ty, Decoration::ArrayStride, [Operand::LiteralBit32(stride)]);
                    ty
                });
            (ty, size, 16, Some(UniformArray { length, padded }))
        } else {
            (element.ty, element.size, element.align, None)
        };
        let aligned = offset.checked_add(align - 1).ok_or_else(too_large)? / align * align;
        offset = aligned.checked_add(size).ok_or_else(too_large)?;
        members.push(Member {
            name: name.into(),
            ty,
            offset: aligned,
            size,
            element,
            kind,
            array,
        });
    }

    if members.is_empty() {
        return Ok((HashMap::new(), None));
    }
    // Materialize gaps as part of the actual type. Otherwise Naga's WGSL
    // writer lays an array after a scalar at offset 4 and loses the 16-byte
    // block alignment supplied by SPIR-V.
    let mut slots = Vec::new();
    let mut value_slots = Vec::new();
    let mut end_of_previous = 0;
    for member in &members {
        for offset in (end_of_previous..member.offset).step_by(4) {
            slots.push((index_ty, offset));
        }
        value_slots.push(slots.len() as u32);
        slots.push((member.ty, member.offset));
        end_of_previous = member.offset + member.size;
    }
    let struct_ty = b.type_struct(slots.iter().map(|&(ty, _)| ty));
    b.decorate(struct_ty, Decoration::Block, []);
    for (index, (_, offset)) in slots.into_iter().enumerate() {
        b.member_decorate(
            struct_ty,
            index as u32,
            Decoration::Offset,
            [Operand::LiteralBit32(offset)],
        );
    }
    for (logical, (&index, member)) in value_slots.iter().zip(&members).enumerate() {
        b.member_name(struct_ty, index, format!("{MEMBER_NAME_PREFIX}{logical}"));
        if let Some(stride) = member.element.matrix_stride {
            b.member_decorate(struct_ty, index, Decoration::ColMajor, []);
            b.member_decorate(
                struct_ty,
                index,
                Decoration::MatrixStride,
                [Operand::LiteralBit32(stride)],
            );
        }
    }
    let ptr_uniform = b.type_pointer(None, StorageClass::Uniform, struct_ty);
    let var = b.variable(ptr_uniform, None, StorageClass::Uniform, None);
    b.decorate(var, Decoration::DescriptorSet, [Operand::LiteralBit32(0)]);
    b.decorate(var, Decoration::Binding, [Operand::LiteralBit32(0)]);
    let bindings = members
        .into_iter()
        .zip(value_slots)
        .map(|(member, index)| {
            (
                member.name,
                UniformBinding {
                    member_index: index,
                    pointee_type: member.element.ty,
                    kind: member.kind,
                    array: member.array,
                },
            )
        })
        .collect();
    Ok((bindings, Some(var)))
}

pub(super) const MEMBER_NAME_PREFIX: &str = "essl_uniform_slot_";

fn padded_element_type(b: &mut Builder, value: Word, size: u32, padding_word: Word) -> Word {
    // Explicit SPIR-V offsets alone disappear when Naga writes WGSL.
    // Actual padding members guarantee a natural 16-byte stride in that WGSL.
    let padding = (16 - size) / 4;
    let ty = b.type_struct(
        std::iter::once(value).chain(std::iter::repeat_n(padding_word, padding as usize)),
    );
    b.member_decorate(ty, 0, Decoration::Offset, [Operand::LiteralBit32(0)]);
    for word in 0..padding {
        b.member_decorate(
            ty,
            word + 1,
            Decoration::Offset,
            [Operand::LiteralBit32(size + 4 * word)],
        );
    }
    ty
}

fn element_type(kind: TypeKind, numeric: StageTypes, matrices: [Word; 3]) -> Option<Element> {
    use TypeKind::*;
    let (ty, size, align, matrix_stride) = match kind {
        Mat2 => (matrices[0], 16, 8, Some(8)),
        Mat3 => (matrices[1], 48, 16, Some(16)),
        Mat4 => (matrices[2], 64, 16, Some(16)),
        Float | Int => (numeric.location_type(kind)?.0, 4, 4, None),
        Vec2 | Ivec2 => (numeric.location_type(kind)?.0, 8, 8, None),
        Vec3 | Ivec3 => (numeric.location_type(kind)?.0, 12, 16, None),
        Vec4 | Ivec4 => (numeric.location_type(kind)?.0, 16, 16, None),
        _ => return None,
    };
    Some(Element {
        ty,
        size,
        align,
        matrix_stride,
    })
}
