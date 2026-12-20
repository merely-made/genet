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
    Call {
        callee: String,
        callee_span: Span,
        args: Vec<Expr>,
        span: Span,
    },
    Assign {
        op: AssignOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        span: Span,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        span: Span,
    },
    ArithmeticChain {
        first: Box<Expr>,
        steps: Vec<ArithmeticStep>,
        span: Span,
    },
    Sequence {
        operands: Vec<Expr>,
        span: Span,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
        span: Span,
    },
    Member {
        base: Box<Expr>,
        field: String,
        field_span: Span,
        span: Span,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    Ternary {
        cond: Box<Expr>,
        then: Box<Expr>,
        else_: Box<Expr>,
        span: Span,
    },
}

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
    Neg,
    Pos,
    Not,
    BitNot,
    PreInc,
    PreDec,
    PostInc,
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
    Shl,
    Shr,
    BitAnd,
    BitOr,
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

pub(crate) const MAX_EXPR_NODES: usize = 8192;
pub(crate) const MAX_EXPR_DEPTH: usize = 64;
