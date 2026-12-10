/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{BuiltIn, Decoration, StorageClass, Word};

use crate::ast::{GlobalDecl, StorageQualifier, TypeKind};

use super::{InputBinding, OutputBinding};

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

pub(super) fn builtin_input(b: &mut Builder, builtin: BuiltIn, ty: Word) -> InputBinding {
    let ptr = b.type_pointer(None, StorageClass::Input, ty);
    let var = b.variable(ptr, None, StorageClass::Input, None);
    b.decorate(var, Decoration::BuiltIn, [Operand::BuiltIn(builtin)]);
    InputBinding {
        vars: vec![var],
        pointee_type: ty,
        kind: TypeKind::Int,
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
        kind: TypeKind::Float,
        storage,
    }
}

pub(super) fn interpolation(b: &mut Builder, var: Word, decl: &GlobalDecl) {
    match decl.interpolation {
        Some(StorageQualifier::Flat) => b.decorate(var, Decoration::Flat, []),
        Some(StorageQualifier::Centroid) => b.decorate(var, Decoration::Centroid, []),
        _ => {},
    }
}
