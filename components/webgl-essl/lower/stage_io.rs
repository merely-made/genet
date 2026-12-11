/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{BuiltIn, Decoration, StorageClass, Word};

use crate::ast::{Expr, GlobalDecl, StorageQualifier, TypeKind};

use super::{
    Ctx, InputBinding, LhsTarget, LoweringError, OutputBinding, int_constant, lookup_local,
    lower_expr, spv_type_for_kind,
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
    InputBinding {
        vars: vec![var],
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
    // ordinary ESSL value for rendering, and expose it only to capture.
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

pub(super) fn output_array_element(
    ctx: &mut Ctx,
    base: &Expr,
    index: &Expr,
) -> Result<Option<LhsTarget>, LoweringError> {
    let Expr::Ident { name, .. } = base else {
        return Ok(None);
    };
    if ctx.fn_params.contains_key(name) || lookup_local(ctx, name).is_some() {
        return Ok(None);
    }
    let Some(output) = ctx.outputs.get(name) else {
        return Ok(None);
    };
    let Some(array) = output.array else {
        return Ok(None);
    };
    if let Some(value) = index.integer_literal()
        && !(0..output.vars.len() as i64).contains(&value)
    {
        return Err(LoweringError::UnsupportedShape {
            what: format!("fragment output array subscript {value} is out of bounds"),
        });
    }
    let kind = output.kind;
    let ty = spv_type_for_kind(ctx, kind).expect("fragment output element type");
    let storage = StorageClass::Private;
    let pointer = ctx.b.type_pointer(None, storage, ty);
    let index = lower_expr(ctx, index)?;
    let var = ctx
        .b
        .access_chain(pointer, None, array, [index])
        .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))?;
    Ok(Some(LhsTarget { var, kind, storage }))
}

pub(super) fn write_output_arrays(ctx: &mut Ctx) -> Result<(), LoweringError> {
    let mut arrays: Vec<_> = ctx
        .outputs
        .values()
        .filter(|output| output.array.is_some())
        .cloned()
        .collect();
    arrays.sort_unstable_by_key(|output| output.vars[0]);
    let error = |error| LoweringError::SpirvBuild(format!("{error:?}"));
    for output in arrays {
        let array = output.array.expect("filtered");
        let ty = spv_type_for_kind(ctx, output.kind).expect("fragment output element type");
        let pointer = ctx.b.type_pointer(None, StorageClass::Private, ty);
        for (index, variable) in output.vars.into_iter().enumerate() {
            let index = int_constant(ctx, index as i32);
            let element = ctx
                .b
                .access_chain(pointer, None, array, [index])
                .map_err(error)?;
            let value = ctx.b.load(ty, None, element, None, []).map_err(error)?;
            ctx.b.store(variable, value, None, []).map_err(error)?;
        }
    }
    Ok(())
}

pub(super) fn interpolation(b: &mut Builder, var: Word, decl: &GlobalDecl) {
    match decl.interpolation {
        Some(StorageQualifier::Flat) => b.decorate(var, Decoration::Flat, []),
        Some(StorageQualifier::Centroid) => b.decorate(var, Decoration::Centroid, []),
        _ => {},
    }
}
