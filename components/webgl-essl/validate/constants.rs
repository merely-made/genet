/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::collections::{HashMap, HashSet};

use crate::ast::{Expr, ExternalDecl, TranslationUnit, TypeKind, UnaryOp};
use crate::constructors::numeric_constructor;
use crate::span::Span;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BindingKind {
    Runtime,
    ReadOnly,
    Constant,
}

pub(crate) struct ConstantBindings<'tree> {
    version: u32,
    scopes: Vec<HashMap<&'tree str, BindingKind>>,
    struct_names: HashSet<&'tree str>,
}

impl<'tree> ConstantBindings<'tree> {
    pub(crate) fn new(tu: &'tree TranslationUnit) -> Self {
        let struct_names = tu.decls.iter().filter_map(|decl| match decl {
            ExternalDecl::Struct(decl) => decl.name.as_deref(),
            _ => None,
        });
        Self {
            version: tu.effective_version(),
            scopes: vec![
                crate::shader_constants::names(tu.effective_version())
                    .map(|name| (name, BindingKind::Constant))
                    .chain(
                        [crate::ast::DEPTH_RANGE, crate::ast::FRONT_FACING]
                            .map(|name| (name, BindingKind::ReadOnly)),
                    )
                    .collect(),
            ],
            struct_names: struct_names.collect(),
        }
    }

    pub(super) fn push(&mut self) {
        self.scopes.push(HashMap::new());
    }

    pub(super) fn pop(&mut self) {
        self.scopes.pop();
    }

    pub(crate) fn bind(&mut self, name: &'tree str, is_const: bool) {
        let kind = if is_const {
            BindingKind::Constant
        } else {
            BindingKind::Runtime
        };
        self.bind_kind(name, kind);
    }

    pub(super) fn bind_parameter(&mut self, name: &'tree str, is_const: bool) {
        let kind = if is_const {
            BindingKind::ReadOnly
        } else {
            BindingKind::Runtime
        };
        self.bind_kind(name, kind);
    }

    fn bind_kind(&mut self, name: &'tree str, kind: BindingKind) {
        self.scopes
            .last_mut()
            .expect("binding scope")
            .insert(name, kind);
    }

    fn lookup(&self, name: &str) -> Option<BindingKind> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).copied())
    }

    pub(super) fn contains(&self, name: &str) -> bool {
        self.lookup(name) == Some(BindingKind::Constant)
    }

    pub(super) fn is_read_only(&self, name: &str) -> bool {
        matches!(
            self.lookup(name),
            Some(BindingKind::Constant | BindingKind::ReadOnly)
        )
    }

    pub(super) fn shadows_global(&self, name: &str) -> bool {
        self.scopes[1..]
            .iter()
            .any(|scope| scope.contains_key(name))
    }

    pub(crate) fn is_initializer(&self, expr: &Expr, types: &HashMap<Span, TypeKind>) -> bool {
        let is_const = |expr| self.is_initializer(expr, types);
        match expr {
            Expr::IntLit { .. }
            | Expr::UintLit { .. }
            | Expr::FloatLit { .. }
            | Expr::BoolLit { .. } => true,
            Expr::Ident { name, .. } => self.contains(name),
            Expr::Unary {
                op: UnaryOp::Pos | UnaryOp::Neg | UnaryOp::Not | UnaryOp::BitNot,
                expr,
                ..
            } => is_const(expr),
            Expr::Binary { lhs, rhs, .. } => is_const(lhs) && is_const(rhs),
            Expr::ArithmeticChain { first, steps, .. } => {
                is_const(first) && steps.iter().all(|step| is_const(&step.rhs))
            },
            Expr::Sequence { operands, .. } => self.version == 100 && operands.iter().all(is_const),
            Expr::Ternary {
                cond, then, else_, ..
            } => is_const(cond) && is_const(then) && is_const(else_),
            Expr::Member { base, .. } => is_const(base),
            Expr::Index { base, index, .. } => is_const(base) && is_const(index),
            Expr::Call { callee, args, .. } => {
                if !args.iter().all(|arg| is_const(arg)) {
                    return false;
                }
                if numeric_constructor(callee, self.version).is_some()
                    || self.struct_names.contains(callee.as_str())
                {
                    return true;
                }
                let args: Option<Vec<_>> = args
                    .iter()
                    .map(|arg| types.get(&arg.span()).copied())
                    .collect();
                args.is_some_and(|args| {
                    crate::check::is_constant_builtin(callee, &args, self.version)
                })
            },
            _ => false,
        }
    }
}

pub(crate) fn modified_name<'a>(expr: &'a Expr, call_outputs: &HashSet<Span>) -> Option<&'a str> {
    if call_outputs.contains(&expr.span()) {
        return lvalue_name(expr);
    }
    let target = match expr {
        Expr::Assign { lhs, .. } => lhs,
        Expr::Unary {
            op: UnaryOp::PreInc | UnaryOp::PreDec | UnaryOp::PostInc | UnaryOp::PostDec,
            expr,
            ..
        } => expr,
        _ => return None,
    };
    lvalue_name(target)
}

pub(crate) fn lvalue_name(mut target: &Expr) -> Option<&str> {
    loop {
        match target {
            Expr::Ident { name, .. } => return Some(name),
            Expr::Member { base, .. } | Expr::Index { base, .. } => target = base,
            _ => return None,
        }
    }
}
