/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::collections::HashSet;

use crate::Span;
use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{BuiltIn, Decoration, StorageClass, Word};

use crate::ast::{Expr, TranslationUnit, TypeKind};
use crate::validate::{ShaderStage, modified_name};
use crate::visit::{Visit, Visitor, Walk, walk_translation_unit};

use super::VariableBinding;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FragmentDepth {
    Unused,
    Private,
    Export,
}

impl FragmentDepth {
    pub(super) fn for_shader(
        tu: &TranslationUnit,
        stage: ShaderStage,
        call_outputs: &HashSet<Span>,
    ) -> Self {
        if stage != ShaderStage::Fragment {
            return Self::Unused;
        }
        let Some(name) = tu.fragment_depth_name() else {
            return Self::Unused;
        };
        let mut usage = DepthUsage {
            name,
            mode: Self::Unused,
            call_outputs,
        };
        walk_translation_unit(&mut usage, tu);
        usage.mode
    }

    pub(super) fn allocate(
        self,
        b: &mut Builder,
        float: Word,
        name: &str,
    ) -> Option<VariableBinding> {
        let storage = match self {
            Self::Unused => return None,
            Self::Private => StorageClass::Private,
            Self::Export => StorageClass::Output,
        };
        let pointer = b.type_pointer(None, storage, float);
        let var = b.variable(pointer, None, storage, None);
        b.name(var, name);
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

struct DepthUsage<'a> {
    name: &'static str,
    mode: FragmentDepth,
    call_outputs: &'a HashSet<Span>,
}

impl<'tree> Visitor<'tree> for DepthUsage<'_> {
    fn visit_expr(&mut self, expr: &'tree Expr, visit: Visit) -> Walk {
        if self.mode == FragmentDepth::Export {
            return Walk::Skip;
        }
        if visit == Visit::Pre {
            if modified_name(expr, self.call_outputs) == Some(self.name) {
                self.mode = FragmentDepth::Export;
                return Walk::Skip;
            }
            if matches!(expr, Expr::Ident { name, .. } if name == self.name) {
                self.mode = FragmentDepth::Private;
            }
        }
        Walk::Continue
    }
}
