/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Tree walker + visitor trait for the parse AST.
//!
//! Three-phase visit (Pre / In / Post) modeled on mozangle's
//! `TIntermTraverser` (cargo registry path
//! `mozangle-0.5.5/gfx/angle/checkout/src/compiler/translator/tree_util/`).
//! The walker stays stateless; path tracking, scope stacks, diagnostic
//! collection all live on the visitor.
//!
//! Design rationale: [`genet/design_docs/archive_docs/2026-12-07/2026-05-28_webgl_essl_typecheck_visitor_design.md`](../../design_docs/archive_docs/2026-12-07/2026-05-28_webgl_essl_typecheck_visitor_design.md).

use crate::ast::*;

/// Three-phase visit position. `Pre` fires before descending into
/// children; `Post` fires after the subtree finishes; `In` fires
/// between meaningful child boundaries (between then / else of an
/// `if`, between cond / body of `while`, between siblings of a block
/// or call-args list).
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Visit {
    Pre,
    In,
    Post,
}

/// Walk control returned from a Pre-phase visit. `Skip` prunes the
/// subtree; from In or Post phases the return is ignored (matches
/// `TIntermTraverser`'s "false from PreVisit skips children" contract
/// with the polarity inverted to read naturally).
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Walk {
    Continue,
    Skip,
}

/// Override the methods for the node kinds you care about; defaults
/// return [`Walk::Continue`]. The `'tree` lifetime threads the parse
/// tree's borrow through every method, so visitors can hold
/// references to nodes in their own state without cloning.
pub trait Visitor<'tree> {
    fn visit_translation_unit(&mut self, _node: &'tree TranslationUnit, _visit: Visit) -> Walk {
        Walk::Continue
    }
    fn visit_precision_decl(&mut self, _node: &'tree PrecisionDecl, _visit: Visit) -> Walk {
        Walk::Continue
    }
    fn visit_global_decl(&mut self, _node: &'tree GlobalDecl, _visit: Visit) -> Walk {
        Walk::Continue
    }
    fn visit_function_prototype(&mut self, _node: &'tree FunctionPrototype, _visit: Visit) -> Walk {
        Walk::Continue
    }
    fn visit_function_def(&mut self, _node: &'tree FunctionDef, _visit: Visit) -> Walk {
        Walk::Continue
    }
    fn visit_struct_decl(&mut self, _node: &'tree StructDecl, _visit: Visit) -> Walk {
        Walk::Continue
    }
    fn visit_uniform_block(&mut self, _node: &'tree UniformBlockDecl, _visit: Visit) -> Walk {
        Walk::Continue
    }
    fn visit_block(&mut self, _node: &'tree Block, _visit: Visit) -> Walk {
        Walk::Continue
    }
    /// Enter or leave a lexical scope. A brace block can share a scope
    /// already opened for function parameters or a loop header.
    fn visit_scope(&mut self, _visit: Visit) {}
    fn visit_stmt(&mut self, _node: &'tree Stmt, _visit: Visit) -> Walk {
        Walk::Continue
    }
    fn visit_local_decl(&mut self, _node: &'tree LocalDecl, _visit: Visit) -> Walk {
        Walk::Continue
    }
    fn visit_expr(&mut self, _node: &'tree Expr, _visit: Visit) -> Walk {
        Walk::Continue
    }
}

// ---------- walk functions ---------------------------------------------

pub fn walk_translation_unit<'tree, V: Visitor<'tree>>(v: &mut V, tu: &'tree TranslationUnit) {
    if matches!(v.visit_translation_unit(tu, Visit::Pre), Walk::Skip) {
        return;
    }
    let n = tu.decls.len();
    for (i, decl) in tu.decls.iter().enumerate() {
        walk_external_decl(v, decl);
        if i + 1 < n {
            v.visit_translation_unit(tu, Visit::In);
        }
    }
    v.visit_translation_unit(tu, Visit::Post);
}

pub fn walk_external_decl<'tree, V: Visitor<'tree>>(v: &mut V, decl: &'tree ExternalDecl) {
    match decl {
        ExternalDecl::Precision(p) => {
            if matches!(v.visit_precision_decl(p, Visit::Pre), Walk::Skip) {
                return;
            }
            v.visit_precision_decl(p, Visit::Post);
        },
        ExternalDecl::Global(g) => {
            if matches!(v.visit_global_decl(g, Visit::Pre), Walk::Skip) {
                return;
            }
            if let Some(length) = &g.array_length_expr {
                walk_expr(v, length);
            }
            if let Some(init) = &g.init {
                walk_expr(v, init);
            }
            v.visit_global_decl(g, Visit::Post);
        },
        ExternalDecl::Function(f) => walk_function_def(v, f),
        ExternalDecl::FunctionPrototype(p) => {
            if matches!(v.visit_function_prototype(p, Visit::Pre), Walk::Continue) {
                walk_parameter_extents(v, &p.params);
                v.visit_function_prototype(p, Visit::Post);
            }
        },
        ExternalDecl::Struct(s) => {
            if matches!(v.visit_struct_decl(s, Visit::Pre), Walk::Skip) {
                return;
            }
            for field in &s.fields {
                if let Some(length) = &field.array_length {
                    walk_expr(v, length);
                }
            }
            v.visit_struct_decl(s, Visit::Post);
        },
        ExternalDecl::UniformBlock(block) => {
            if matches!(v.visit_uniform_block(block, Visit::Pre), Walk::Skip) {
                return;
            }
            for member in &block.members {
                if let Some(length) = &member.field.array_length {
                    walk_expr(v, length);
                }
            }
            if let Some(length) = block
                .instance
                .as_ref()
                .and_then(|instance| instance.array_length.as_ref())
            {
                walk_expr(v, length);
            }
            v.visit_uniform_block(block, Visit::Post);
        },
        ExternalDecl::UniformBlockDefaults(_) => {},
    }
}

fn walk_parameter_extents<'tree, V: Visitor<'tree>>(v: &mut V, params: &'tree [Param]) {
    for param in params {
        if let Some(length) = &param.array_length {
            walk_expr(v, length);
        }
    }
}

pub fn walk_function_def<'tree, V: Visitor<'tree>>(v: &mut V, f: &'tree FunctionDef) {
    walk_parameter_extents(v, &f.params);
    in_scope(v, |v| {
        if matches!(v.visit_function_def(f, Visit::Pre), Walk::Continue) {
            walk_block_contents(v, &f.body);
            v.visit_function_def(f, Visit::Post);
        }
    });
}

pub fn walk_block<'tree, V: Visitor<'tree>>(v: &mut V, block: &'tree Block) {
    in_scope(v, |v| walk_block_contents(v, block));
}

fn in_scope<'tree, V: Visitor<'tree>>(v: &mut V, f: impl FnOnce(&mut V)) {
    v.visit_scope(Visit::Pre);
    f(v);
    v.visit_scope(Visit::Post);
}

fn walk_block_contents<'tree, V: Visitor<'tree>>(v: &mut V, block: &'tree Block) {
    if matches!(v.visit_block(block, Visit::Pre), Walk::Skip) {
        return;
    }
    let n = block.stmts.len();
    for (i, stmt) in block.stmts.iter().enumerate() {
        walk_stmt(v, stmt);
        if i + 1 < n {
            v.visit_block(block, Visit::In);
        }
    }
    v.visit_block(block, Visit::Post);
}

pub fn walk_stmt<'tree, V: Visitor<'tree>>(v: &mut V, stmt: &'tree Stmt) {
    walk_stmt_inner(v, stmt, true);
}

fn walk_stmt_inner<'tree, V: Visitor<'tree>>(
    v: &mut V,
    stmt: &'tree Stmt,
    block_opens_scope: bool,
) {
    if matches!(v.visit_stmt(stmt, Visit::Pre), Walk::Skip) {
        return;
    }
    match stmt {
        Stmt::Expr(e) => walk_expr(v, e),
        Stmt::Return { value: Some(e), .. } => walk_expr(v, e),
        Stmt::Return { value: None, .. } => {},
        Stmt::Decl(d) => walk_local_decl(v, d),
        Stmt::DeclList { declarations, .. } => {
            for declaration in declarations {
                walk_local_decl(v, declaration);
            }
        },
        Stmt::Block(b) if block_opens_scope => walk_block(v, b),
        Stmt::Block(b) => walk_block_contents(v, b),
        Stmt::If {
            cond, then, else_, ..
        } => {
            walk_expr(v, cond);
            v.visit_stmt(stmt, Visit::In);
            in_scope(v, |v| walk_stmt_inner(v, then, false));
            if let Some(e) = else_ {
                v.visit_stmt(stmt, Visit::In);
                in_scope(v, |v| walk_stmt_inner(v, e, false));
            }
        },
        Stmt::While { cond, body, .. } => in_scope(v, |v| {
            walk_expr(v, cond);
            v.visit_stmt(stmt, Visit::In);
            walk_stmt_inner(v, body, false);
        }),
        Stmt::Do { body, cond, .. } => {
            in_scope(v, |v| walk_stmt_inner(v, body, false));
            v.visit_stmt(stmt, Visit::In);
            walk_expr(v, cond);
        },
        Stmt::For {
            init,
            cond,
            step,
            body,
            ..
        } => in_scope(v, |v| {
            match init {
                ForInit::Empty => {},
                ForInit::Decl(d) => walk_local_decl(v, d),
                ForInit::DeclList(declarations) => {
                    for declaration in declarations {
                        walk_local_decl(v, declaration);
                    }
                },
                ForInit::Expr(e) => walk_expr(v, e),
            }
            if let Some(c) = cond {
                walk_expr(v, c);
            }
            if let Some(s) = step {
                walk_expr(v, s);
            }
            walk_stmt_inner(v, body, false);
        }),
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Discard { .. } => {},
        Stmt::Switch {
            discriminant, body, ..
        } => {
            walk_expr(v, discriminant);
            v.visit_stmt(stmt, Visit::In);
            walk_block(v, body);
        },
        Stmt::Case { value, .. } => walk_expr(v, value),
        Stmt::Default { .. } => {},
    }
    v.visit_stmt(stmt, Visit::Post);
}

pub fn walk_local_decl<'tree, V: Visitor<'tree>>(v: &mut V, decl: &'tree LocalDecl) {
    if matches!(v.visit_local_decl(decl, Visit::Pre), Walk::Skip) {
        return;
    }
    if let Some(length) = &decl.array_length {
        walk_expr(v, length);
    }
    if let Some(init) = &decl.init {
        walk_expr(v, init);
    }
    v.visit_local_decl(decl, Visit::Post);
}

pub fn walk_expr<'tree, V: Visitor<'tree>>(v: &mut V, expr: &'tree Expr) {
    if matches!(v.visit_expr(expr, Visit::Pre), Walk::Skip) {
        return;
    }
    match expr {
        Expr::IntLit { .. }
        | Expr::UintLit { .. }
        | Expr::FloatLit { .. }
        | Expr::BoolLit { .. }
        | Expr::Ident { .. } => {},
        Expr::Call { args, .. } => {
            let n = args.len();
            for (i, a) in args.iter().enumerate() {
                walk_expr(v, a);
                if i + 1 < n {
                    v.visit_expr(expr, Visit::In);
                }
            }
        },
        Expr::Assign { lhs, rhs, .. } | Expr::Binary { lhs, rhs, .. } => {
            walk_expr(v, lhs);
            v.visit_expr(expr, Visit::In);
            walk_expr(v, rhs);
        },
        Expr::ArithmeticChain { first, steps, .. } => {
            walk_expr(v, first);
            for step in steps {
                v.visit_expr(expr, Visit::In);
                walk_expr(v, &step.rhs);
            }
        },
        Expr::Sequence { operands, .. } => {
            for (i, operand) in operands.iter().enumerate() {
                if i > 0 {
                    v.visit_expr(expr, Visit::In);
                }
                walk_expr(v, operand);
            }
        },
        Expr::Unary { expr: inner, .. } => walk_expr(v, inner),
        Expr::Member { base, .. } => walk_expr(v, base),
        Expr::Index { base, index, .. } => {
            walk_expr(v, base);
            v.visit_expr(expr, Visit::In);
            walk_expr(v, index);
        },
        Expr::Ternary {
            cond, then, else_, ..
        } => {
            walk_expr(v, cond);
            v.visit_expr(expr, Visit::In);
            walk_expr(v, then);
            v.visit_expr(expr, Visit::In);
            walk_expr(v, else_);
        },
    }
    v.visit_expr(expr, Visit::Post);
}
