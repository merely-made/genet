/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{BuiltIn, Decoration, StorageClass, Word};

use crate::ast::{Expr, TranslationUnit, TypeKind};
use crate::validate::{ShaderStage, modified_name};
use crate::visit::{Visit, Visitor, Walk, walk_translation_unit};

use super::VariableBinding;

pub(super) const NAME: &str = "gl_FragDepth";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FragmentDepth {
    Unused,
    Private,
    Export,
}

impl FragmentDepth {
    pub(super) fn for_shader(tu: &TranslationUnit, stage: ShaderStage) -> Self {
        let mut depth = Self::Unused;
        if stage == ShaderStage::Fragment && tu.effective_version() == 300 {
            walk_translation_unit(&mut depth, tu);
        }
        depth
    }

    pub(super) fn allocate(self, b: &mut Builder, float: Word) -> Option<VariableBinding> {
        let storage = match self {
            Self::Unused => return None,
            Self::Private => StorageClass::Private,
            Self::Export => StorageClass::Output,
        };
        let pointer = b.type_pointer(None, storage, float);
        let var = b.variable(pointer, None, storage, None);
        b.name(var, NAME);
        if self == Self::Export {
            b.decorate(
                var,
                Decoration::BuiltIn,
                [Operand::BuiltIn(BuiltIn::FragDepth)],
            );
        }
        Some(VariableBinding {
            var,
            pointee_type: float,
            kind: TypeKind::Float,
            array_length: None,
            storage,
        })
    }
}

impl<'tree> Visitor<'tree> for FragmentDepth {
    fn visit_expr(&mut self, expr: &'tree Expr, visit: Visit) -> Walk {
        if *self == Self::Export {
            return Walk::Skip;
        }
        if visit == Visit::Pre {
            if modified_name(expr) == Some(NAME) {
                *self = Self::Export;
                return Walk::Skip;
            }
            if matches!(expr, Expr::Ident { name, .. } if name == NAME) {
                *self = Self::Private;
            }
        }
        Walk::Continue
    }
}
