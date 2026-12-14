// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::{Expr, Span, TypeChecker, TypeDiagnostic, TypeDiagnosticKind, TypeKind};

impl TypeChecker {
    pub(super) fn struct_has_array(&self, kind: TypeKind) -> bool {
        matches!(kind, TypeKind::Struct(id) if self.array_structs.contains(&id))
    }

    // Array extents are stored separately from element types. Test the
    // operand itself, so indexing an array or selecting a field remains legal.
    fn invalid_operand(&self, span: Span) -> bool {
        self.arrays.contains_key(&span)
            || self.types.get(&span).is_some_and(|&kind| {
                self.struct_has_array(kind) || (self.version == 300 && kind == TypeKind::Void)
            })
    }

    fn reject_operand(&mut self, operator: &'static str, span: Span) {
        self.diagnostics.push(TypeDiagnostic {
            kind: TypeDiagnosticKind::InvalidOperatorOperand { operator },
            span,
        });
    }

    pub(super) fn sequence(&mut self, operands: &[Expr], span: Span) {
        // WebGL 2 disallows these values on either side of a comma. The
        // parser flattens a chain, including discarded intermediate values.
        if self.version == 300
            && let Some(operand) = operands
                .iter()
                .find(|expr| self.invalid_operand(expr.span()))
        {
            self.reject_operand(",", operand.span());
            return;
        }
        if let Some(last) = operands.last() {
            let last = last.span();
            if let Some(&kind) = self.types.get(&last) {
                self.types.insert(span, kind);
            }
            if let Some(&extent) = self.arrays.get(&last) {
                self.arrays.insert(span, extent);
            }
        }
    }

    pub(super) fn ternary(&mut self, cond: &Expr, then: &Expr, else_: &Expr, span: Span) {
        if let Some(&kind) = self.types.get(&cond.span())
            && (kind != TypeKind::Bool || self.arrays.contains_key(&cond.span()))
        {
            self.diagnostics.push(TypeDiagnostic {
                kind: TypeDiagnosticKind::TernaryCondNotBool { cond: kind },
                span,
            });
        }
        if let Some(operand) = [then, else_]
            .into_iter()
            .find(|e| self.invalid_operand(e.span()))
        {
            self.reject_operand("?:", operand.span());
            return;
        }
        if let (Some(&then), Some(&else_)) =
            (self.types.get(&then.span()), self.types.get(&else_.span()))
        {
            if then == else_ {
                self.types.insert(span, then);
            } else {
                self.diagnostics.push(TypeDiagnostic {
                    kind: TypeDiagnosticKind::TernaryBranchMismatch { then, else_ },
                    span,
                });
            }
        }
    }
}
