/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::collections::HashMap;
use std::rc::Rc;

use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{Decoration, StorageClass, Word};

use crate::ast::{ExternalDecl, StorageQualifier, TranslationUnit, TypeKind};
use crate::reflect::{LinkedProgramPlan, UniformShape};

use super::{
    Ctx, EmittedUniformMember, LoweringError, StageTypes, UniformArray, UniformBinding,
    UniformField, int_constant, spv_type_for_kind,
};

struct Element {
    ty: Word,
    size: u32,
    align: u32,
    matrix_stride: Option<u32>,
    fields: Rc<[UniformField]>,
}

struct Member {
    ty: Word,
    offset: u32,
    size: u32,
    matrix_stride: Option<u32>,
    element: Element,
}

pub(super) fn register(
    b: &mut Builder,
    tu: &TranslationUnit,
    numeric: StageTypes,
    plan: Option<&LinkedProgramPlan>,
) -> Result<(HashMap<String, UniformBinding>, Option<Word>), LoweringError> {
    let declarations: Vec<_> = if let Some(plan) = plan {
        plan.uniforms
            .iter()
            .map(|uniform| {
                (
                    uniform.name.as_str(),
                    uniform.kind,
                    uniform.array_length,
                    uniform.shape.clone(),
                )
            })
            .collect()
    } else {
        tu.decls
            .iter()
            .filter_map(|decl| match decl {
                ExternalDecl::Global(global) if global.storage == StorageQualifier::Uniform => {
                    Some((
                        global.name.as_str(),
                        global.ty.kind,
                        global.array_length,
                        UniformShape::resolve(global.ty.kind, tu)
                            .expect("checked uniform structure"),
                    ))
                },
                _ => None,
            })
            .collect()
    };
    let index_ty = numeric.int_types[0];
    let mut array_types = HashMap::new();
    let mut padded_types = HashMap::new();
    let mut members = Vec::new();
    let mut declarations_for_members = Vec::new();
    let mut offset = 0u32;
    for (name, kind, length, shape) in declarations {
        if length.is_some() && matches!(kind, TypeKind::Struct(_)) {
            return Err(LoweringError::UnsupportedShape {
                what: format!("uniform structure array `{name}` is not lowered"),
            });
        }
        let Some(element) = uniform_element(b, &shape, numeric)? else {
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
            let padded = element.size != stride && element.align < 16;
            let array_element = if padded {
                *padded_types
                    .entry(element.ty)
                    .or_insert_with(|| padded_element_type(b, &element, stride, index_ty))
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
        declarations_for_members.push((name.to_owned(), kind, array));
        members.push(Member {
            ty,
            offset: aligned,
            size,
            matrix_stride: if array.is_some_and(|array| array.padded) {
                None
            } else {
                element.matrix_stride
            },
            element,
        });
    }

    if members.is_empty() {
        return Ok((HashMap::new(), None));
    }
    let (struct_ty, value_slots) = emit_struct(b, &members, index_ty, offset, None);
    b.decorate(struct_ty, Decoration::Block, []);
    let ptr_uniform = b.type_pointer(None, StorageClass::Uniform, struct_ty);
    let var = b.variable(ptr_uniform, None, StorageClass::Uniform, None);
    b.decorate(var, Decoration::DescriptorSet, [Operand::LiteralBit32(0)]);
    b.decorate(var, Decoration::Binding, [Operand::LiteralBit32(0)]);
    let bindings = members
        .into_iter()
        .zip(value_slots)
        .zip(declarations_for_members)
        .map(|((member, index), (name, kind, array))| {
            (
                name,
                UniformBinding {
                    member_index: index,
                    pointee_type: member.element.ty,
                    kind,
                    array,
                    fields: member.element.fields,
                },
            )
        })
        .collect();
    Ok((bindings, Some(var)))
}

fn emit_struct(
    b: &mut Builder,
    members: &[Member],
    padding_word: Word,
    size: u32,
    nested_vec2: Option<Word>,
) -> (Word, Vec<u32>) {
    // Materialize gaps so the intended offsets survive Naga's WGSL writer.
    let mut slots = Vec::new();
    let mut value_slots = Vec::new();
    let mut end_of_previous = 0;
    for member in members {
        for offset in (end_of_previous..member.offset).step_by(4) {
            slots.push((padding_word, offset));
        }
        value_slots.push(slots.len() as u32);
        // Naga's SPIR-V writer adapts two-row uniform matrices in the block
        // and array elements, but doesn't recurse into struct-valued fields.
        // There it would look up a compatibility type it never registered.
        // Materialize adjacent vec2 slots at the *same* offsets. Wrapping the
        // columns in another struct would move a scalar following a mat3x2.
        if let Some(vec2) = nested_vec2.filter(|_| member.matrix_stride == Some(8)) {
            slots.extend(
                (0..member.size)
                    .step_by(8)
                    .map(|n| (vec2, member.offset + n)),
            );
        } else {
            slots.push((member.ty, member.offset));
        }
        end_of_previous = member.offset + member.size;
    }
    for offset in (end_of_previous..size).step_by(4) {
        slots.push((padding_word, offset));
    }
    let struct_ty = b.type_struct(slots.iter().map(|&(ty, _)| ty));
    for (index, (_, offset)) in slots.into_iter().enumerate() {
        b.member_decorate(
            struct_ty,
            index as u32,
            Decoration::Offset,
            [Operand::LiteralBit32(offset)],
        );
    }
    for (logical, (&index, member)) in value_slots.iter().zip(members).enumerate() {
        if nested_vec2.is_some() && member.matrix_stride == Some(8) {
            b.member_name(
                struct_ty,
                index,
                format!("{MEMBER_NAME_PREFIX}{logical}_cols_{}", member.size / 8),
            );
            continue;
        }
        b.member_name(struct_ty, index, format!("{MEMBER_NAME_PREFIX}{logical}"));
        if let Some(stride) = member.matrix_stride {
            b.member_decorate(struct_ty, index, Decoration::ColMajor, []);
            b.member_decorate(
                struct_ty,
                index,
                Decoration::MatrixStride,
                [Operand::LiteralBit32(stride)],
            );
        }
    }
    (struct_ty, value_slots)
}

fn uniform_element(
    b: &mut Builder,
    shape: &UniformShape,
    numeric: StageTypes,
) -> Result<Option<Element>, LoweringError> {
    let fields = match shape {
        UniformShape::Value(kind) => return Ok(element_type(*kind, numeric)),
        UniformShape::Structure { fields, .. } => fields,
    };
    let mut members = Vec::with_capacity(fields.len());
    let mut end = 0u32;
    let overflow = || LoweringError::UnsupportedShape {
        what: "uniform structure is too large".into(),
    };
    for (name, field) in fields {
        let element =
            uniform_element(b, field, numeric)?.ok_or_else(|| LoweringError::UnsupportedShape {
                what: format!("uniform structure field `{name}` is not lowered"),
            })?;
        let align = element.align;
        let offset = end.checked_add(align - 1).ok_or_else(overflow)? / align * align;
        end = offset.checked_add(element.size).ok_or_else(overflow)?;
        members.push(Member {
            ty: element.ty,
            offset,
            size: element.size,
            matrix_stride: element.matrix_stride,
            element,
        });
    }
    let size = end.checked_add(15).ok_or_else(overflow)? / 16 * 16;
    let (ty, slots) = emit_struct(
        b,
        &members,
        numeric.int_types[0],
        size,
        Some(numeric.float_types[1]),
    );
    let fields = members
        .into_iter()
        .zip(slots)
        .map(|(member, index)| UniformField {
            member_index: index,
            pointee_type: member.element.ty,
            fields: member.element.fields,
        })
        .collect();
    Ok(Some(Element {
        ty,
        size,
        align: 16,
        matrix_stride: None,
        fields,
    }))
}

pub(super) const MEMBER_NAME_PREFIX: &str = "essl_uniform_slot_";

pub(super) fn load_value(
    ctx: &mut Ctx,
    kind: TypeKind,
    pointee: Word,
    pointer: Word,
    fields: &[UniformField],
) -> Result<Word, LoweringError> {
    let build_error = |e| LoweringError::SpirvBuild(format!("{e:?}"));
    let TypeKind::Struct(struct_index) = kind else {
        let value = ctx
            .b
            .load(pointee, None, pointer, None, [])
            .map_err(build_error)?;
        if boolean_storage_kind(kind).is_some() {
            // WGSL cannot put bool or vecN<bool> in a uniform block.
            // Preserve the ESSL type in SSA; any nonzero stored word is true.
            let result = spv_type_for_kind(ctx, kind).expect("Boolean shader type");
            let zero = ctx.b.constant_null(pointee);
            return ctx
                .b
                .i_not_equal(result, None, value, zero)
                .map_err(build_error);
        }
        return Ok(value);
    };
    let structure = ctx.struct_types[struct_index as usize].as_ref().ok_or_else(|| LoweringError::UnsupportedShape { what: "opaque uniform structure".into() })?;
    let logical_type = structure.type_id;
    let kinds = structure.field_types.clone();
    let mut values = Vec::with_capacity(fields.len());
    for (index, field) in fields.iter().enumerate() {
        let field_kind = kinds[index];
        if let Some((columns, 2)) = field_kind.matrix_dimensions() {
            let vec2 = spv_type_for_kind(ctx, TypeKind::Vec2).expect("vec2 type");
            let ptr = ctx.b.type_pointer(None, StorageClass::Uniform, vec2);
            let mut parts = Vec::with_capacity(columns as usize);
            for col in 0..columns {
                let slot = int_constant(ctx, (field.member_index + col) as i32);
                let address = ctx
                    .b
                    .access_chain(ptr, None, pointer, [slot])
                    .map_err(build_error)?;
                parts.push(
                    ctx.b
                        .load(vec2, None, address, None, [])
                        .map_err(build_error)?,
                );
            }
            values.push(
                ctx.b
                    .composite_construct(field.pointee_type, None, parts)
                    .map_err(build_error)?,
            );
            continue;
        }
        let pointer_type = ctx
            .b
            .type_pointer(None, StorageClass::Uniform, field.pointee_type);
        let field_index = int_constant(ctx, field.member_index as i32);
        let access = ctx
            .b
            .access_chain(pointer_type, None, pointer, [field_index])
            .map_err(build_error)?;
        let value = load_value(ctx, field_kind, field.pointee_type, access, &field.fields)?;
        values.push(value);
    }
    ctx.b
        .composite_construct(logical_type, None, values)
        .map_err(build_error)
}

pub(super) fn emitted_members(
    module: &naga::Module,
    layouter: &naga::proc::Layouter,
    members: &[naga::StructMember],
) -> Vec<EmittedUniformMember> {
    let mut layout = Vec::new();
    for (member_index, member) in members.iter().enumerate() {
        let Some(slot) = member
            .name
            .as_deref()
            .and_then(|name| name.strip_prefix(MEMBER_NAME_PREFIX))
            .map(|name| name.trim_end_matches('_'))
        else {
            continue;
        };
        let (index, columns) = slot
            .split_once("_cols_")
            .map_or((slot, None), |(index, count)| {
                (index, count.parse::<u32>().ok())
            });
        let Ok(logical_index) = index.parse::<u32>() else {
            continue;
        };
        let (element_type, array_stride) = match module.types[member.ty].inner {
            naga::TypeInner::Array { base, stride, .. } => {
                // Present array wrappers always contain the value in member 0.
                let value = match &module.types[base].inner {
                    naga::TypeInner::Struct { members, .. } => members[0].ty,
                    _ => base,
                };
                (value, Some(stride))
            },
            _ => (member.ty, None),
        };
        let (matrix_stride, fields) = match &module.types[element_type].inner {
            naga::TypeInner::Matrix { columns, .. } => (
                Some(layouter[element_type].size / u32::from(*columns)),
                Vec::new(),
            ),
            naga::TypeInner::Struct { members, .. } => {
                (None, emitted_members(module, layouter, members))
            },
            _ => (None, Vec::new()),
        };
        layout.push(EmittedUniformMember {
            logical_index,
            member_index: member_index as u32,
            offset: member.offset,
            size: layouter[member.ty].size * columns.unwrap_or(1),
            array_stride,
            matrix_stride: columns.map(|_| layouter[member.ty].size).or(matrix_stride),
            fields,
        });
    }
    layout
}

fn padded_element_type(
    b: &mut Builder,
    element: &Element,
    stride: u32,
    padding_word: Word,
) -> Word {
    // Explicit SPIR-V offsets alone disappear when Naga writes WGSL.
    // Actual padding members give the element a 16-byte-aligned stride.
    let padding = (stride - element.size) / 4;
    let ty = b.type_struct(
        std::iter::once(element.ty).chain(std::iter::repeat_n(padding_word, padding as usize)),
    );
    b.member_decorate(ty, 0, Decoration::Offset, [Operand::LiteralBit32(0)]);
    if let Some(stride) = element.matrix_stride {
        b.member_decorate(ty, 0, Decoration::ColMajor, []);
        b.member_decorate(
            ty,
            0,
            Decoration::MatrixStride,
            [Operand::LiteralBit32(stride)],
        );
    }
    for word in 0..padding {
        b.member_decorate(
            ty,
            word + 1,
            Decoration::Offset,
            [Operand::LiteralBit32(element.size + 4 * word)],
        );
    }
    ty
}

fn boolean_storage_kind(kind: TypeKind) -> Option<TypeKind> {
    match kind {
        TypeKind::Bool => Some(TypeKind::Int),
        TypeKind::Bvec2 => Some(TypeKind::Ivec2),
        TypeKind::Bvec3 => Some(TypeKind::Ivec3),
        TypeKind::Bvec4 => Some(TypeKind::Ivec4),
        _ => None,
    }
}

fn element_type(kind: TypeKind, numeric: StageTypes) -> Option<Element> {
    let kind = boolean_storage_kind(kind).unwrap_or(kind);
    use TypeKind::*;
    let (ty, size, align, matrix_stride) = match kind {
        Float | Int | Uint => (numeric.location_type(kind)?.0, 4, 4, None),
        Vec2 | Ivec2 | Uvec2 => (numeric.location_type(kind)?.0, 8, 8, None),
        Vec3 | Ivec3 | Uvec3 => (numeric.location_type(kind)?.0, 12, 16, None),
        Vec4 | Ivec4 | Uvec4 => (numeric.location_type(kind)?.0, 16, 16, None),
        _ => {
            let (columns, rows) = kind.matrix_dimensions()?;
            let ty = numeric.matrix_types[columns as usize - 2][rows as usize - 2];
            let stride = if rows == 2 { 8 } else { 16 };
            (ty, stride * columns, stride, Some(stride))
        },
    };
    Some(Element {
        ty,
        size,
        align,
        matrix_stride,
        fields: Rc::default(),
    })
}
