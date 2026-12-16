/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::collections::HashMap;

use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{BuiltIn, Decoration, StorageClass, Word};

use crate::ast::{GlobalDecl, MAX_EXPR_NODES, StorageQualifier, TypeKind};

use super::{
    Ctx, InputBinding, LoweringError, OutputBinding, VariableBinding, int_constant,
    spv_type_for_kind,
};

#[derive(Clone, Copy)]
pub(super) struct StageTypes {
    pub(super) float_types: [Word; 4],
    pub(super) int_types: [Word; 4],
    pub(super) uint_types: [Word; 4],
    /// Indexed by column count then row count, both starting at two.
    pub(super) matrix_types: [[Word; 3]; 3],
}

impl StageTypes {
    pub(super) fn location_type(self, kind: TypeKind) -> Option<(Word, u32)> {
        let [float, vec2, vec3, vec4] = self.float_types;
        let [int, ivec2, ivec3, ivec4] = self.int_types;
        let [uint, uvec2, uvec3, uvec4] = self.uint_types;
        use TypeKind::*;
        Some(match kind {
            Float => (float, 1),
            Vec2 => (vec2, 1),
            Vec3 => (vec3, 1),
            Vec4 => (vec4, 1),
            Int => (int, 1),
            Uint => (uint, 1),
            Ivec2 => (ivec2, 1),
            Ivec3 => (ivec3, 1),
            Ivec4 => (ivec4, 1),
            Uvec2 => (uvec2, 1),
            Uvec3 => (uvec3, 1),
            Uvec4 => (uvec4, 1),
            _ => {
                let (columns, rows) = kind.matrix_dimensions()?;
                (self.float_types[rows as usize - 1], columns)
            },
        })
    }
}

/// Synthetic output locations used only by the capture re-lowering.
#[derive(Clone, Copy)]
pub(super) struct CaptureLocations {
    pub(super) position: u32,
    pub(super) point_size: u32,
}

pub(super) fn builtin_input(
    b: &mut Builder,
    builtin: BuiltIn,
    ty: Word,
    kind: TypeKind,
) -> InputBinding {
    let ptr = b.type_pointer(None, StorageClass::Input, ty);
    let var = b.variable(ptr, None, StorageClass::Input, None);
    b.decorate(var, Decoration::BuiltIn, [Operand::BuiltIn(builtin)]);
    // Keep ESSL built-in names visible in the translated stage.
    let name = match builtin {
        BuiltIn::FragCoord => Some(crate::ast::FRAG_COORD),
        BuiltIn::FrontFacing => Some(crate::ast::FRONT_FACING),
        BuiltIn::VertexIndex => Some("gl_VertexID"),
        BuiltIn::InstanceIndex => Some("gl_InstanceID"),
        _ => None,
    };
    if let Some(name) = name { b.name(var, name); }
    InputBinding {
        vars: vec![var],
        array: None,
        pointee_type: ty,
        kind,
        storage: StorageClass::Input,
    }
}

pub(super) fn point_size(
    b: &mut Builder,
    capture: Option<CaptureLocations>,
    ty: Word,
) -> OutputBinding {
    // WebGPU does not expose programmable point size. Keep it as an
    // ordinary ESSL value until the raster epilogue or capture reads it.
    let storage = if capture.is_some() {
        StorageClass::Output
    } else {
        StorageClass::Private
    };
    let ptr = b.type_pointer(None, storage, ty);
    let var = b.variable(ptr, None, storage, None);
    if let Some(locations) = capture {
        b.decorate(
            var,
            Decoration::Location,
            [Operand::LiteralBit32(locations.point_size)],
        );
    }
    OutputBinding {
        vars: vec![var],
        array: None,
        kind: TypeKind::Float,
        storage,
    }
}

pub(super) fn location_count(length: Option<u32>, columns: u32) -> Result<u32, LoweringError> {
    length
        .unwrap_or(1)
        .checked_mul(columns)
        .filter(|&count| count != 0 && count as usize <= MAX_EXPR_NODES)
        .ok_or_else(|| LoweringError::UnsupportedShape {
            what: "stage array exceeds the supported location count".into(),
        })
}

pub(super) fn array_type(
    b: &mut Builder,
    uint: Word,
    arrays: &mut HashMap<(Word, u32), Word>,
    element: Word,
    length: u32,
) -> Word {
    *arrays.entry((element, length)).or_insert_with(|| {
        let length = b.constant_bit32(uint, length);
        b.type_array(element, length)
    })
}

pub(super) fn private_array(
    b: &mut Builder,
    types: StageTypes,
    arrays: &mut HashMap<(Word, u32), Word>,
    kind: TypeKind,
    column_type: Word,
    length: u32,
) -> VariableBinding {
    let element = kind
        .matrix_dimensions()
        .map_or(column_type, |(columns, rows)| {
            types.matrix_types[columns as usize - 2][rows as usize - 2]
        });
    let pointee_type = array_type(b, types.uint_types[0], arrays, element, length);
    let storage = StorageClass::Private;
    let pointer = b.type_pointer(None, storage, pointee_type);
    let var = b.variable(pointer, None, storage, None);
    VariableBinding {
        var,
        pointee_type,
        kind,
        array_length: Some(length),
        storage,
    }
}

/// Assemble each interpolated location into the shader's private input array
/// before user functions run. Shader reads then use ordinary array indexing.
pub(super) fn read_input_arrays(ctx: &mut Ctx) -> Result<(), LoweringError> {
    let mut arrays: Vec<_> = ctx
        .inputs
        .values()
        .filter_map(|input| Some((input.array?, input.pointee_type, input.vars.clone())))
        .collect();
    arrays.sort_unstable_by_key(|(array, _, _)| array.var);
    for (array, column_ty, vars) in arrays {
        let (element_ty, columns) = element_layout(ctx, array.kind)?;
        let mut elements = Vec::with_capacity(vars.len() / columns);
        for item in vars.chunks_exact(columns) {
            let values = item
                .iter()
                .map(|&variable| {
                    ctx.b
                        .load(column_ty, None, variable, None, [])
                        .map_err(build_error)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let value = if columns == 1 {
                values[0]
            } else {
                ctx.b
                    .composite_construct(element_ty, None, values)
                    .map_err(build_error)?
            };
            elements.push(value);
        }
        let value = ctx
            .b
            .composite_construct(array.pointee_type, None, elements)
            .map_err(build_error)?;
        ctx.b
            .store(array.var, value, None, [])
            .map_err(build_error)?;
    }
    Ok(())
}

/// Export existing private output arrays once when the entry point returns.
/// Locations are array-major and, within a matrix, column-major.
pub(super) fn write_output_arrays(ctx: &mut Ctx) -> Result<(), LoweringError> {
    if ctx.translation.broadcast_color {
        // ESSL 100 cannot mix gl_FragColor writes with gl_FragData.
        let vars = &ctx.outputs["gl_FragData"].vars;
        let color = ctx
            .b
            .load(ctx.type_vec4, None, vars[0], None, [])
            .map_err(build_error)?;
        for &var in &vars[1..] {
            ctx.b.store(var, color, None, []).map_err(build_error)?;
        }
        return Ok(());
    }
    let mut arrays: Vec<_> = ctx
        .outputs
        .values()
        .filter_map(|output| Some((output.array?, output.vars.clone())))
        .collect();
    arrays.sort_unstable_by_key(|(array, _)| array.var);
    for (array, vars) in arrays {
        let (element_ty, columns) = element_layout(ctx, array.kind)?;
        let pointer = ctx.b.type_pointer(None, StorageClass::Private, element_ty);
        let column_type = array
            .kind
            .matrix_column()
            .and_then(|kind| spv_type_for_kind(ctx, kind));
        for (index, item) in vars.chunks_exact(columns).enumerate() {
            let index = int_constant(ctx, index as i32);
            let element = ctx
                .b
                .access_chain(pointer, None, array.var, [index])
                .map_err(build_error)?;
            let value = ctx
                .b
                .load(element_ty, None, element, None, [])
                .map_err(build_error)?;
            for (column, &variable) in item.iter().enumerate() {
                let part = if let Some(ty) = column_type {
                    ctx.b
                        .composite_extract(ty, None, value, [column as u32])
                        .map_err(build_error)?
                } else {
                    value
                };
                ctx.b.store(variable, part, None, []).map_err(build_error)?;
            }
        }
    }
    Ok(())
}

fn element_layout(ctx: &Ctx, kind: TypeKind) -> Result<(Word, usize), LoweringError> {
    let ty = spv_type_for_kind(ctx, kind).ok_or_else(|| LoweringError::UnsupportedShape {
        what: format!("stage array element type {kind:?} is not lowered"),
    })?;
    let columns = kind
        .matrix_dimensions()
        .map_or(1, |(columns, _)| columns as usize);
    Ok((ty, columns))
}

fn build_error(error: rspirv::dr::Error) -> LoweringError {
    LoweringError::SpirvBuild(format!("{error:?}"))
}

pub(super) fn interpolation(b: &mut Builder, var: Word, decl: &GlobalDecl) {
    match decl.interpolation {
        Some(StorageQualifier::Flat) => b.decorate(var, Decoration::Flat, []),
        Some(StorageQualifier::Centroid) => b.decorate(var, Decoration::Centroid, []),
        _ => {},
    }
}
