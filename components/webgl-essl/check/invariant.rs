// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::collections::HashMap;

use super::{ShaderStage, SymbolKind, TypeChecker, TypeDiagnostic, TypeDiagnosticKind};
use crate::ast::{ExternalDecl, LEGACY_FRAG_DATA_ZERO, StorageQualifier, TranslationUnit};
use crate::span::Span;

impl TypeChecker {
    pub(super) fn check_invariants(&mut self, tu: &TranslationUnit) {
        if tu.invariants.is_empty() {
            return;
        }
        let globals: HashMap<_, _> = tu
            .decls
            .iter()
            .filter_map(|decl| match decl {
                ExternalDecl::Global(g) => Some((g.name.as_str(), g)),
                _ => None,
            })
            .collect();
        let legacy = self.version == 100;
        let vertex = self.stage != Some(ShaderStage::Fragment);
        let fragment = self.stage != Some(ShaderStage::Vertex);
        let storage = if legacy {
            StorageQualifier::Varying
        } else {
            StorageQualifier::Out
        };
        for (name, &span) in &tu.invariants {
            let allowed = match name.as_str() {
                "gl_Position" | "gl_PointSize" => vertex,
                "gl_FragColor" | "gl_FragData" | "gl_FragCoord" | "gl_PointCoord" => {
                    fragment && legacy
                },
                id if Some(id) == self.fragment_depth_name => fragment,
                id => globals
                    .get(id)
                    .is_some_and(|g| g.storage == storage && g.name_span.start <= span.start),
            };
            if allowed {
                self.invariants.insert(name.clone(), span);
            } else {
                self.invalid_invariant(
                    name,
                    span,
                    "not a declared interface variable eligible for invariance",
                );
            }
        }
    }

    /// Only references to the actual interface count, not local shadowing.
    pub(super) fn check_invariant_use(&mut self, name: &str, kind: SymbolKind, reference: Span) {
        if self.invariants.is_empty() || !matches!(kind, SymbolKind::Global | SymbolKind::Builtin) {
            return;
        }
        let name = if name == LEGACY_FRAG_DATA_ZERO {
            "gl_FragData"
        } else {
            name
        };
        if let Some(&span) = self.invariants.get(name)
            && reference.start < span.start
        {
            self.invalid_invariant(name, span, "qualifier follows a use of the variable");
        }
    }

    fn invalid_invariant(&mut self, name: &str, span: Span, reason: &'static str) {
        self.diagnostics.push(TypeDiagnostic {
            kind: TypeDiagnosticKind::InvalidInvariant {
                name: name.into(),
                reason,
            },
            span,
        });
    }
}

impl TranslationUnit {
    /// ESSL 1.00 §4.6.4 requires agreement for shared varying declarations.
    /// ESSL 3.00 only qualifies outputs, so there is no matching input flag.
    pub(crate) fn check_invariant_link(&self, fragment: &Self) -> Result<(), String> {
        if self.effective_version() != 100
            || (!self.invariant_all && self.invariants.is_empty() && fragment.invariants.is_empty())
        {
            return Ok(());
        }
        let vertex_flag = |name: &str| self.invariant_all || self.invariants.contains_key(name);
        for (input, output) in [
            ("gl_FragCoord", "gl_Position"),
            ("gl_PointCoord", "gl_PointSize"),
        ] {
            if fragment.invariants.contains_key(input) && !vertex_flag(output) {
                return Err(format!("invariant {input} requires invariant {output}"));
            }
        }
        let varyings = self
            .varying_names()
            .collect::<std::collections::HashSet<_>>();
        for name in fragment.varying_names() {
            if varyings.contains(name)
                && vertex_flag(name) != fragment.invariants.contains_key(name)
            {
                return Err(format!("invariance mismatch for varying {name}"));
            }
        }
        Ok(())
    }

    fn varying_names(&self) -> impl Iterator<Item = &str> {
        self.decls.iter().filter_map(|decl| match decl {
            ExternalDecl::Global(g) if g.storage == StorageQualifier::Varying => {
                Some(g.name.as_str())
            },
            _ => None,
        })
    }
}
