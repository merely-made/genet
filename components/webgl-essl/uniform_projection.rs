// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Reduce default uniforms to GL's addressable leaves after source validation.
//! A sampler cannot inhabit a WGSL value struct. Numeric arrays stay arrays,
//! while constant-indexed opaque elements each get their own binding.
//! The original, stage-independent interface is still checked at link time.
use crate::{
    ShaderConstants, Span,
    ast::*,
    check::{self, CheckResult},
    lower::{self, LoweringError},
    validate::ShaderStage,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

type Field = (String, Option<u32>, Shape);

#[derive(Clone, Debug, PartialEq)]
enum Shape {
    Leaf(TypeKind),
    Struct(Option<String>, Arc<[Field]>, bool),
}
#[derive(Default, Clone, Debug)]
pub(crate) struct Interfaces(HashMap<String, (Option<u32>, Shape)>);

impl Interfaces {
    pub(crate) fn check(&self, other: &Self) -> Result<(), String> {
        for (name, shape) in &self.0 {
            if other.0.get(name).is_some_and(|s| s != shape) {
                return Err(format!("incompatible uniform declaration: {name}"));
            }
        }
        Ok(())
    }
}

fn unsupported(what: &str) -> LoweringError {
    LoweringError::UnsupportedShape {
        what: what.to_owned(),
    }
}
impl Shape {
    fn project(&self, len: Option<u32>) -> bool {
        match self {
            Self::Leaf(kind) => len.is_some() && kind.sampler_type().is_some(),
            Self::Struct(_, _, projected) => len.is_some() || *projected,
        }
    }
    fn expand(
        &self,
        name: String,
        len: Option<u32>,
        leaves: &mut Vec<(String, TypeKind, Option<u32>)>,
        budget: usize,
    ) -> Result<(), LoweringError> {
        if leaves.len() >= budget {
            return Err(unsupported("aggregate exceeds default uniform capacity"));
        }
        if let Some(n) = len
            && self.project(len)
        {
            for i in 0..n {
                self.expand(format!("{name}[{i}]"), None, leaves, budget)?;
            }
        } else {
            match self {
                Self::Leaf(k) => leaves.push((name, *k, len)),
                Self::Struct(_, fields, _) => {
                    for (field, len, shape) in fields.iter() {
                        shape.expand(format!("{name}.{field}"), *len, leaves, budget)?;
                    }
                },
            }
        }
        Ok(())
    }
}

pub(crate) fn prepare(
    tu: &mut TranslationUnit,
    checked: CheckResult,
    stage: ShaderStage,
    constants: ShaderConstants,
) -> Result<(CheckResult, Interfaces), LoweringError> {
    let mut interfaces = Interfaces::default();
    if !tu
        .decls
        .iter()
        .any(|d| matches!(d,ExternalDecl::Global(g) if g.storage==StorageQualifier::Uniform))
    {
        return Ok((checked, interfaces));
    }
    let lengths = lower::fold_interface_dimensions(tu, &checked.types, constants)?;
    let mut shapes: Vec<Shape> = Vec::new();
    let mut declarations = Vec::new();
    let mut roots = HashSet::new();
    let mut paths = HashSet::new();
    let mut id = tu.span.end;
    let limits = constants.limits;
    let budget = (limits.uniforms.vertex.max(limits.uniforms.fragment) as usize) * 4
        + limits.textures.combined as usize;
    for decl in std::mem::take(&mut tu.decls) {
        let shape = |kind| match kind {
            TypeKind::Struct(i) => shapes[i as usize].clone(),
            kind => Shape::Leaf(kind),
        };
        match &decl {
            ExternalDecl::Struct(s) => {
                let fields: Arc<[Field]> = s
                    .fields
                    .iter()
                    .map(|f| {
                        (
                            f.name.clone(),
                            f.array_length.as_ref().map(|e| lengths[&e.span()]),
                            shape(f.ty.kind),
                        )
                    })
                    .collect();
                let projected = fields.iter().any(|(_, length, shape)| {
                    length.is_some()
                        || matches!(shape, Shape::Leaf(k) if k.sampler_type().is_some())
                        || shape.project(None)
                });
                shapes.push(Shape::Struct(s.name.clone(), fields, projected));
            },
            ExternalDecl::Global(g) if g.storage == StorageQualifier::Uniform => {
                let s = shape(g.ty.kind);
                interfaces
                    .0
                    .insert(g.name.clone(), (g.array_length, s.clone()));
                if s.project(g.array_length) {
                    roots.insert(g.name_span);
                    let mut leaves = Vec::new();
                    s.expand(
                        g.name.clone(),
                        g.array_length,
                        &mut leaves,
                        budget.saturating_sub(paths.len()),
                    )?;
                    for (name, kind, length) in leaves {
                        paths.insert(name.clone());
                        let mut leaf = g.clone();
                        leaf.name = name;
                        leaf.ty.kind = kind;
                        leaf.array_length = length;
                        leaf.array_length_expr = None;
                        // Activity uses declaration identity, not spelling.
                        id += 1;
                        leaf.name_span = Span::new(id, id);
                        declarations.push(ExternalDecl::Global(leaf));
                    }
                    continue;
                }
            },
            _ => {},
        }
        declarations.push(decl);
    }
    tu.decls = declarations;
    if roots.is_empty() {
        return Ok((checked, interfaces));
    }
    let pass = Projection {
        roots,
        paths,
        indices: lower::interface_indices(tu, &checked.types, constants),
        refs: checked.aggregate_refs,
    };
    for decl in &mut tu.decls {
        if let ExternalDecl::Function(f) = decl {
            pass.block(&mut f.body);
        }
    }
    let mut checked = check::check_with_constants(tu, Some(stage), constants);
    if !checked.diagnostics.is_empty() {
        return Err(unsupported(
            "aggregate uniform access cannot be projected to a leaf",
        ));
    }
    // Referencing element N makes elements 0..=N part of the active array.
    // The physical slots for one array are contiguous in declaration order.
    let mut active_prefix = None;
    for decl in tu.decls.iter().rev() {
        if let ExternalDecl::Global(g) = decl
            && g.ty.kind.sampler_type().is_some()
            && let Some((base, _)) = g.name.rsplit_once('[')
            && g.name.ends_with(']')
        {
            if checked.reachable_globals.contains(&g.name_span) {
                active_prefix = Some(base);
            } else if active_prefix == Some(base) {
                checked.reachable_globals.insert(g.name_span);
            }
        }
    }
    Ok((checked, interfaces))
}

struct Projection {
    roots: HashSet<Span>,
    paths: HashSet<String>,
    indices: HashMap<Span, i64>,
    refs: HashMap<Span, Span>,
}
impl Projection {
    fn path(&self, e: &Expr) -> Option<String> {
        match e {
            Expr::Ident { name, span } if self.roots.contains(self.refs.get(span)?) => {
                Some(name.clone())
            },
            Expr::Member { base, field, .. } => Some(format!("{}.{field}", self.path(base)?)),
            Expr::Index { base, index, .. } => Some(format!(
                "{}[{}]",
                self.path(base)?,
                self.indices.get(&index.span())?
            )),
            _ => None,
        }
    }
    fn expr(&self, e: &mut Expr) {
        if let Some(name) = self.path(e)
            && self.paths.contains(&name)
        {
            *e = Expr::Ident {
                name,
                span: e.span(),
            };
            return;
        }
        match e {
            Expr::Assign { lhs, rhs, .. } | Expr::Binary { lhs, rhs, .. } => {
                self.expr(lhs);
                self.expr(rhs);
            },
            Expr::Call { args, .. } | Expr::Sequence { operands: args, .. } => {
                for a in args {
                    self.expr(a)
                }
            },
            Expr::ArithmeticChain { first, steps, .. } => {
                self.expr(first);
                for s in steps {
                    self.expr(&mut s.rhs)
                }
            },
            Expr::Unary { expr, .. } | Expr::Member { base: expr, .. } => self.expr(expr),
            Expr::Index { base, index, .. } => {
                self.expr(base);
                self.expr(index);
            },
            Expr::Ternary {
                cond, then, else_, ..
            } => {
                self.expr(cond);
                self.expr(then);
                self.expr(else_);
            },
            _ => {},
        }
    }
    fn decl(&self, d: &mut LocalDecl) {
        if let Some(init) = &mut d.init {
            self.expr(init)
        }
    }
    fn block(&self, b: &mut Block) {
        for s in &mut b.stmts {
            self.stmt(s)
        }
    }
    fn stmt(&self, s: &mut Stmt) {
        match s {
            Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => self.expr(e),
            Stmt::Block(b) => self.block(b),
            Stmt::Decl(d) => self.decl(d),
            Stmt::DeclList { declarations, .. } => {
                for d in declarations {
                    self.decl(d)
                }
            },
            Stmt::If {
                cond, then, else_, ..
            } => {
                self.expr(cond);
                self.stmt(then);
                if let Some(s) = else_ {
                    self.stmt(s)
                }
            },
            Stmt::While { cond, body, .. } | Stmt::Do { cond, body, .. } => {
                self.expr(cond);
                self.stmt(body);
            },
            Stmt::Switch {
                discriminant, body, ..
            } => {
                self.expr(discriminant);
                self.block(body);
            },
            Stmt::For {
                init,
                cond,
                step,
                body,
                ..
            } => {
                match init {
                    ForInit::Expr(e) => self.expr(e),
                    ForInit::Decl(d) => self.decl(d),
                    ForInit::DeclList(ds) => {
                        for d in ds {
                            self.decl(d)
                        }
                    },
                    ForInit::Empty => {},
                }
                if let Some(e) = cond {
                    self.expr(e)
                }
                if let Some(e) = step {
                    self.expr(e)
                }
                self.stmt(body);
            },
            _ => {},
        }
    }
}
