/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Resolve checked array sizes before allocating any global/interface storage.

use std::collections::HashMap;

use crate::ast::{ExternalDecl, StorageQualifier, TranslationUnit, TypeKind};
use crate::shader_constants::ShaderConstants;
use crate::span::Span;
use crate::validate::{ConstantBindings, ShaderStage};

use super::{Folder, LoweringError};

pub(crate) fn has_unresolved_global_bounds(tu: &TranslationUnit) -> bool {
    tu.decls.iter().any(|declaration| {
        matches!(declaration, ExternalDecl::Global(global)
            if global.array_length_expr.is_some() && global.array_length.is_none())
    })
}

pub(crate) fn resolve_global_bounds(
    tu: &mut TranslationUnit,
    stage: ShaderStage,
    constants: ShaderConstants,
) -> Result<(), LoweringError> {
    if !has_unresolved_global_bounds(tu) {
        return Ok(());
    }
    let checked = crate::check::check_with_constants(tu, Some(stage), constants);
    let mut folder = Folder::new(tu, &checked.types, constants);
    let mut bindings = ConstantBindings::new(tu);
    let mut lengths = HashMap::new();
    for declaration in &tu.decls {
        let ExternalDecl::Global(global) = declaration else {
            continue;
        };
        if let Some(expr) = &global.array_length_expr {
            let length = bindings
                .is_initializer(expr, &checked.types)
                .then(|| folder.array_length(expr))
                .flatten()
                .ok_or_else(|| LoweringError::UnsupportedShape {
                    what: format!(
                        "array bound for `{}` must be a positive integral constant expression",
                        global.name
                    ),
                })?;
            lengths.insert(global.name_span, length);
        }
        let is_const = global.storage == StorageQualifier::Const;
        if is_const
            && let Some(init) = &global.init
            && let Ok(value) = folder.fold(init)
        {
            folder.bindings.insert(&global.name, value);
        }
        bindings.bind(&global.name, is_const);
    }
    for declaration in &mut tu.decls {
        if let ExternalDecl::Global(global) = declaration
            && let Some(&length) = lengths.get(&global.name_span)
        {
            global.array_length = Some(length);
        }
    }
    Ok(())
}

/// Resolve GLSL constant expressions before assigning byte offsets or
/// allocating bindings for named blocks. Dimensions are not host values.
pub(crate) fn fold_interface_dimensions(
    tu: &TranslationUnit,
    types: &HashMap<Span, TypeKind>,
    builtin_constants: ShaderConstants,
) -> Result<HashMap<Span, u32>, LoweringError> {
    let has_dimensions = tu.decls.iter().any(|declaration| match declaration {
        ExternalDecl::Struct(declaration) => declaration
            .fields
            .iter()
            .any(|field| field.array_length.is_some()),
        ExternalDecl::UniformBlock(block) => {
            block
                .instance
                .as_ref()
                .is_some_and(|instance| instance.array_length.is_some())
                || block
                    .members
                    .iter()
                    .any(|member| member.field.array_length.is_some())
        },
        _ => false,
    });
    if !has_dimensions {
        return Ok(HashMap::new());
    }
    let mut folder = Folder::new(tu, types, builtin_constants);
    let mut dimensions = HashMap::new();
    for declaration in &tu.decls {
        match declaration {
            ExternalDecl::Global(global) if global.storage == StorageQualifier::Const => {
                if let Some(expression) = &global.init
                    && let Ok(value) = folder.fold(expression)
                {
                    folder.bindings.insert(&global.name, value);
                }
            },
            ExternalDecl::Struct(decl) => {
                for field in &decl.fields {
                    folder.record_dimension(&field.array_length, &mut dimensions)?;
                }
            },
            ExternalDecl::UniformBlock(block) => {
                for member in &block.members {
                    folder.record_dimension(&member.field.array_length, &mut dimensions)?;
                }
                if let Some(instance) = &block.instance {
                    folder.record_dimension(&instance.array_length, &mut dimensions)?;
                }
            },
            _ => {},
        }
    }
    Ok(dimensions)
}
