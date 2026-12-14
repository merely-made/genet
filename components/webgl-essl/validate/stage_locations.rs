/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use crate::ast::{ExternalDecl, GlobalDecl, StorageQualifier, TranslationUnit, TypeKind};
use crate::reflect::{global_location_span, reflect};

use super::{Severity, ShaderStage, StageLocationLimits, WebGlDiagnostic, WebGlDiagnosticKind};

pub(super) fn check(
    tu: &TranslationUnit,
    stage: ShaderStage,
    limits: StageLocationLimits,
    errors: &mut Vec<WebGlDiagnostic>,
) {
    check_interface_types(tu, stage, errors);
    if tu.effective_version() < 300 {
        return;
    }
    let (storage, limit) = match stage {
        ShaderStage::Vertex => (StorageQualifier::In, limits.vertex_attributes),
        ShaderStage::Fragment => (StorageQualifier::Out, limits.fragment_outputs),
    };
    let mut declarations = Vec::new();
    for decl in &tu.decls {
        let ExternalDecl::Global(global) = decl else {
            continue;
        };
        if global.storage == storage {
            declarations.push(global);
        } else if global.location.is_some() {
            error(
                errors,
                global,
                "location qualifiers apply only to vertex inputs and fragment outputs".into(),
            );
        }
    }
    let layout = reflect(tu, stage);
    let fragment = stage == ShaderStage::Fragment;
    let mut occupied = Vec::new();
    for declaration in &declarations {
        let name = &declaration.name;
        let kind = declaration.ty.kind;
        let count = global_location_span(declaration);
        if count == 0
            || (!fragment && declaration.array_length.is_some())
            || matches!(
                kind,
                TypeKind::Bool | TypeKind::Bvec2 | TypeKind::Bvec3 | TypeKind::Bvec4
            )
            || (fragment && kind.matrix_dimensions().is_some())
        {
            error(
                errors,
                declaration,
                format!("invalid stage interface type for `{name}`"),
            );
            continue;
        }
        if fragment && declarations.len() > 1 && declaration.location.is_none() {
            error(
                errors,
                declaration,
                format!(
                    "fragment output `{name}` needs a location when multiple outputs are declared"
                ),
            );
        }
        let location = if fragment {
            layout
                .outputs
                .iter()
                .find(|binding| &binding.name == name)
                .map(|binding| binding.location)
        } else {
            layout
                .inputs
                .iter()
                .find(|binding| &binding.name == name)
                .map(|binding| binding.location)
        };
        let Some((location, end)) = location
            .and_then(|location| Some((location, location.checked_add(count)?)))
            .filter(|(_, end)| *end <= limit)
        else {
            error(
                errors,
                declaration,
                format!("locations for `{name}` exceed the stage limit of {limit}"),
            );
            continue;
        };
        if occupied
            .iter()
            .any(|&(first, last)| first < end && location < last)
        {
            error(
                errors,
                declaration,
                format!("locations for `{name}` overlap another declaration"),
            );
        }
        occupied.push((location, end));
    }
}

fn check_interface_types(
    tu: &TranslationUnit,
    stage: ShaderStage,
    errors: &mut Vec<WebGlDiagnostic>,
) {
    for declaration in &tu.decls {
        let ExternalDecl::Global(global) = declaration else {
            continue;
        };
        let kind = global.ty.kind;
        let float = matches!(
            kind,
            TypeKind::Float | TypeKind::Vec2 | TypeKind::Vec3 | TypeKind::Vec4
        ) || kind.matrix_dimensions().is_some();
        if tu.effective_version() == 100 {
            // ESSL 1.00 sections 4.3.3 and 4.3.5. Varyings can be arrays
            // of floating-point types; attributes cannot be arrays.
            let invalid = match global.storage {
                StorageQualifier::Attribute => {
                    !float || global.array_length.is_some() || global.array_length_expr.is_some()
                },
                StorageQualifier::Varying => !float,
                _ => false,
            };
            if invalid {
                error(
                    errors,
                    global,
                    format!(
                        "invalid ESSL 1.00 {:?} type for `{}`",
                        global.storage, global.name
                    ),
                );
            }
            continue;
        }
        if global.array_length.is_none()
            || !matches!(
                (stage, global.storage),
                (_, StorageQualifier::Varying)
                    | (ShaderStage::Vertex, StorageQualifier::Out)
                    | (ShaderStage::Fragment, StorageQualifier::In)
            )
        {
            continue;
        }
        let integer = matches!(
            kind,
            TypeKind::Int
                | TypeKind::Ivec2
                | TypeKind::Ivec3
                | TypeKind::Ivec4
                | TypeKind::Uint
                | TypeKind::Uvec2
                | TypeKind::Uvec3
                | TypeKind::Uvec4
        );
        if !(float
            || (tu.effective_version() == 300
                && integer
                && global.interpolation == Some(StorageQualifier::Flat)))
        {
            error(
                errors,
                global,
                format!(
                    "invalid varying array type or interpolation for {}",
                    global.name
                ),
            );
        }
    }
}

fn error(errors: &mut Vec<WebGlDiagnostic>, declaration: &GlobalDecl, message: String) {
    errors.push(WebGlDiagnostic {
        severity: Severity::Error,
        kind: WebGlDiagnosticKind::StageLocation { message },
        span: Some(declaration.span),
    });
}
