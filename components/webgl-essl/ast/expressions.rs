/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use crate::span::Span;

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    IntLit {
        value: i64,
        span: Span,
    },
    UintLit {
        value: u32,
        span: Span,
    },
    FloatLit {
        value: f64,
        span: Span,
    },
    BoolLit {
        value: bool,
        span: Span,
    },
    Ident {
        name: String,
        span: Span,
    },
    /// `callee(arg, arg, ...)`. ESSL constructors (`vec4(...)`) and function
    /// calls share this shape; the validator distinguishes them later via
    /// the type/symbol table.
    Call {
        callee: String,
        callee_span: Span,
        args: Vec<Expr>,
        span: Span,
    },
    /// `<lhs> = <rhs>`, `<lhs> += <rhs>`, etc.
    Assign {
        op: AssignOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        span: Span,
    },
    /// `<lhs> <op> <rhs>`. Arithmetic, comparison, logical.
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        span: Span,
    },
    /// Ordered evaluation of a left-associated arithmetic sequence.
    ArithmeticChain {
        first: Box<Expr>,
        steps: Vec<ArithmeticStep>,
        span: Span,
    },
    /// Comma operator: evaluate each operand in order, then yield the last.
    Sequence {
        operands: Vec<Expr>,
        span: Span,
    },
    /// `<op> <expr>` for prefix ops, or `<expr> <op>` for postfix
    /// `++` / `--`. The validator enforces the prefix-vs-postfix
    /// difference on the same `UnaryOp` enum.
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
        span: Span,
    },
    /// `<base>.<field>`. ESSL swizzles (`.xyz`) and struct field access
    /// both lower to this; the validator picks an interpretation by
    /// inspecting `base`'s type.
    Member {
        base: Box<Expr>,
        field: String,
        field_span: Span,
        span: Span,
    },
    /// `<base>[<index>]` — array or vector subscript.
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    /// `<cond> ? <then> : <else_>`. Right-associative; precedence sits
    /// between assignment (looser) and logical-or (tighter).
    Ternary {
        cond: Box<Expr>,
        then: Box<Expr>,
        else_: Box<Expr>,
        span: Span,
    },
}

/// One operator and right operand; its span describes the running result.
#[derive(Debug, Clone, PartialEq)]
pub struct ArithmeticStep {
    pub op: BinOp,
    pub rhs: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum AssignOp {
    Assign,
    AddAssign,
    SubAssign,
    MulAssign,
    DivAssign,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum UnaryOp {
    /// `-x`
    Neg,
    /// `+x` (rare but ESSL allows it)
    Pos,
    /// `!x`
    Not,
    /// `~x` — bitwise complement. ESSL 3.00 only on integer operands.
    BitNot,
    /// `++x`
    PreInc,
    /// `--x`
    PreDec,
    /// `x++`
    PostInc,
    /// `x--`
    PostDec,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    LogAnd,
    LogXor,
    LogOr,
    /// `<<` — left shift. ESSL 3.00 only.
    Shl,
    /// `>>` — right shift. ESSL 3.00 only.
    Shr,
    /// `&` — bitwise AND. ESSL 3.00 only.
    BitAnd,
    /// `|` — bitwise OR. ESSL 3.00 only.
    BitOr,
    /// `^` — bitwise XOR. ESSL 3.00 only.
    BitXor,
}

impl Expr {
    pub(crate) fn integer_literal(&self) -> Option<i64> {
        match self {
            Self::IntLit { value, .. } => Some(*value),
            Self::UintLit { value, .. } => Some(i64::from(*value)),
            Self::Unary {
                op: UnaryOp::Pos,
                expr,
                ..
            } => expr.integer_literal(),
            Self::Unary {
                op: UnaryOp::Neg,
                expr,
                ..
            } => expr.integer_literal()?.checked_neg(),
            _ => None,
        }
    }
    pub fn span(&self) -> Span {
        match self {
            Expr::IntLit { span, .. }
            | Expr::UintLit { span, .. }
            | Expr::FloatLit { span, .. }
            | Expr::BoolLit { span, .. }
            | Expr::Ident { span, .. }
            | Expr::Call { span, .. }
            | Expr::Assign { span, .. }
            | Expr::Binary { span, .. }
            | Expr::ArithmeticChain { span, .. }
            | Expr::Sequence { span, .. }
            | Expr::Unary { span, .. }
            | Expr::Member { span, .. }
            | Expr::Index { span, .. }
            | Expr::Ternary { span, .. } => *span,
        }
    }
}

impl BinOp {
    pub(crate) fn eager_arithmetic(self) -> bool {
        matches!(
            self,
            Self::Add | Self::Sub | Self::Mul | Self::Div | Self::Rem
        )
    }
}

/// A full 2,048-component default uniform stage can be summed with an
/// ordinary conversion per operand. Keep the total work bounded as well
/// as the number of recursively nested AST layers.
pub(crate) const MAX_EXPR_NODES: usize = 8192;
pub(crate) const MAX_EXPR_DEPTH: usize = 64;
