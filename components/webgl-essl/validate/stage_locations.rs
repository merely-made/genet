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
        } else if global.storage == StorageQualifier::Out && global.array_length.is_some() {
            error(
                errors,
                global,
                "vertex output array lowering is not supported".into(),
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

fn error(errors: &mut Vec<WebGlDiagnostic>, declaration: &GlobalDecl, message: String) {
    errors.push(WebGlDiagnostic {
        severity: Severity::Error,
        kind: WebGlDiagnosticKind::StageLocation { message },
        span: Some(declaration.span),
    });
}
