/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! ESSL AST. Spike coverage: enough surface to round-trip the canonical
//! triangle shaders plus uniform / varying / binary `*` expressions.
//! Type-check and validate live above this; the AST itself stays a faithful
//! parse tree, not a desugared IR.

use crate::span::Span;
use crate::token::Keyword;

/// The supported legacy draw-buffer element after parsing its subscript.
/// Its distinct name preserves which built-in the source actually wrote.
pub(crate) const LEGACY_FRAG_DATA_ZERO: &str = "gl_FragData[0]";

mod sampler;
mod structures;
pub use sampler::{SamplerClass, SamplerDimension, SamplerType};
pub use structures::{
    MatrixOrder, StructDecl, StructField, UniformBlockDecl, UniformBlockInstance,
    UniformBlockMember,
};

#[derive(Debug, Clone, PartialEq)]
pub struct TranslationUnit {
    pub decls: Vec<ExternalDecl>,
    pub span: Span,
    /// Numeric version from a `#version <N> <profile>` directive, if
    /// any. `Some(300)` for `#version 300 es` (ESSL 3.00), `Some(100)`
    /// for `#version 100` (ESSL 1.00, the WebGL 1 default), `None`
    /// when no directive is present (caller's stage / spec default
    /// applies).
    pub version: Option<u32>,
    pub(crate) source_map: crate::preprocess::SourceMap,
}

impl TranslationUnit {
    pub(crate) fn effective_version(&self) -> u32 {
        self.version.unwrap_or(100)
    }

    /// Last parsed default float precision, matching ESSL declaration order.
    /// Comments and local/inline qualifiers cannot affect this metadata.
    pub fn fragment_float_precision(&self) -> Option<PrecisionQualifier> {
        self.decls
            .iter()
            .filter_map(|decl| match decl {
                ExternalDecl::Precision(p) if p.ty.kind == TypeKind::Float => Some(p.qualifier),
                _ => None,
            })
            .last()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExternalDecl {
    /// `precision <q> <type>;`
    Precision(PrecisionDecl),
    /// `<storage> <type> <name>;` at file scope.
    Global(GlobalDecl),
    /// `<return-type> <name>(<params>) { <body> }`
    Function(FunctionDef),
    /// `struct <name>? { <fields> };` at file scope.
    Struct(StructDecl),
    /// `uniform <block> { <members> } <instance>?;`
    UniformBlock(UniformBlockDecl),
    /// `layout(...) uniform;` updates defaults for subsequent blocks.
    UniformBlockDefaults(Span),
}

#[derive(Debug, Clone, PartialEq)]
pub struct PrecisionDecl {
    pub qualifier: PrecisionQualifier,
    pub ty: TypeSpec,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GlobalDecl {
    pub storage: StorageQualifier,
    /// The ESSL 3.00 explicit input or output location, if declared.
    pub location: Option<u32>,
    /// The interpolation modifier on an `in` or `out` declaration.
    pub interpolation: Option<StorageQualifier>,
    pub precision: Option<PrecisionQualifier>,
    pub ty: TypeSpec,
    pub name: String,
    pub name_span: Span,
    pub array_length: Option<u32>,
    pub init: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FunctionDef {
    pub return_ty: TypeSpec,
    pub name: String,
    pub name_span: Span,
    pub params: Vec<Param>,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub ty: TypeSpec,
    pub name: String,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum StorageQualifier {
    /// No qualifier in source — local variable, or a function-scope decl.
    None,
    /// `attribute` — vertex-shader input. ESSL 1.00.
    Attribute,
    /// `uniform` — pipeline-constant input.
    Uniform,
    /// `varying` — vertex-to-fragment interpolated value. ESSL 1.00.
    Varying,
    /// `const` — compile-time constant.
    Const,
    /// `in` — stage input. ESSL 3.00. Replaces `attribute` and the
    /// in-direction of `varying`.
    In,
    /// `out` — stage output. ESSL 3.00. Replaces the out-direction of
    /// `varying`.
    Out,
    /// `centroid` — interpolation modifier (centroid sampling).
    /// ESSL 3.00.
    Centroid,
    /// `flat` — interpolation modifier (no interpolation). ESSL 3.00.
    Flat,
    /// `smooth` — interpolation modifier (default behavior, named for
    /// clarity). ESSL 3.00.
    Smooth,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum PrecisionQualifier {
    Low,
    Medium,
    High,
}

impl PrecisionQualifier {
    pub fn from_keyword(k: Keyword) -> Option<Self> {
        match k {
            Keyword::Lowp => Some(Self::Low),
            Keyword::Mediump => Some(Self::Medium),
            Keyword::Highp => Some(Self::High),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct TypeSpec {
    pub kind: TypeKind,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub enum TypeKind {
    Void,
    Bool,
    Int,
    Uint,
    Float,
    Vec2,
    Vec3,
    Vec4,
    Bvec2,
    Bvec3,
    Bvec4,
    Ivec2,
    Ivec3,
    Ivec4,
    Uvec2,
    Uvec3,
    Uvec4,
    Mat2,
    Mat3,
    Mat4,
    Mat2x3,
    Mat2x4,
    Mat3x2,
    Mat3x4,
    Mat4x2,
    Mat4x3,
    Sampler2D,
    SamplerCube,
    Sampler3D,
    Sampler2DArray,
    ISampler2D,
    ISamplerCube,
    ISampler3D,
    ISampler2DArray,
    USampler2D,
    USamplerCube,
    USampler3D,
    USampler2DArray,
    Sampler2DShadow,
    SamplerCubeShadow,
    Sampler2DArrayShadow,
    /// A user-declared struct, identified by its index in the
    /// translation unit's struct registry (the order in which
    /// `struct Foo {...};` external decls appear in the source).
    /// The field list is on the corresponding
    /// [`StructDecl`] in `tu.decls`.
    Struct(u32),
    /// A named interface block instance, only usable to access its members.
    UniformBlock(u32),
}

impl TypeKind {
    pub(crate) fn is_unsigned(self) -> bool {
        matches!(self, Self::Uint | Self::Uvec2 | Self::Uvec3 | Self::Uvec4)
    }

    /// The column and row count of a matrix, in ESSL's column-major order.
    pub fn matrix_dimensions(self) -> Option<(u32, u32)> {
        Some(match self {
            Self::Mat2 => (2, 2),
            Self::Mat3 => (3, 3),
            Self::Mat4 => (4, 4),
            Self::Mat2x3 => (2, 3),
            Self::Mat2x4 => (2, 4),
            Self::Mat3x2 => (3, 2),
            Self::Mat3x4 => (3, 4),
            Self::Mat4x2 => (4, 2),
            Self::Mat4x3 => (4, 3),
            _ => return None,
        })
    }

    pub(crate) fn matrix_kind(columns: u32, rows: u32) -> Option<Self> {
        Some(match (columns, rows) {
            (2, 2) => Self::Mat2,
            (3, 3) => Self::Mat3,
            (4, 4) => Self::Mat4,
            (2, 3) => Self::Mat2x3,
            (2, 4) => Self::Mat2x4,
            (3, 2) => Self::Mat3x2,
            (3, 4) => Self::Mat3x4,
            (4, 2) => Self::Mat4x2,
            (4, 3) => Self::Mat4x3,
            _ => return None,
        })
    }

    pub(crate) fn float_vector(width: u32) -> Option<Self> {
        Some(match width {
            2 => Self::Vec2,
            3 => Self::Vec3,
            4 => Self::Vec4,
            _ => return None,
        })
    }

    pub(crate) fn matrix_column(self) -> Option<Self> {
        let (_, rows) = self.matrix_dimensions()?;
        Self::float_vector(rows)
    }

    pub fn from_keyword(k: Keyword) -> Option<Self> {
        Some(match k {
            Keyword::Void => Self::Void,
            Keyword::Bool => Self::Bool,
            Keyword::Int => Self::Int,
            Keyword::Uint => Self::Uint,
            Keyword::Float => Self::Float,
            Keyword::Vec2 => Self::Vec2,
            Keyword::Vec3 => Self::Vec3,
            Keyword::Vec4 => Self::Vec4,
            Keyword::Bvec2 => Self::Bvec2,
            Keyword::Bvec3 => Self::Bvec3,
            Keyword::Bvec4 => Self::Bvec4,
            Keyword::Ivec2 => Self::Ivec2,
            Keyword::Ivec3 => Self::Ivec3,
            Keyword::Ivec4 => Self::Ivec4,
            Keyword::Uvec2 => Self::Uvec2,
            Keyword::Uvec3 => Self::Uvec3,
            Keyword::Uvec4 => Self::Uvec4,
            Keyword::Mat2 => Self::Mat2,
            Keyword::Mat3 => Self::Mat3,
            Keyword::Mat4 => Self::Mat4,
            Keyword::Mat2x3 => Self::Mat2x3,
            Keyword::Mat2x4 => Self::Mat2x4,
            Keyword::Mat3x2 => Self::Mat3x2,
            Keyword::Mat3x4 => Self::Mat3x4,
            Keyword::Mat4x2 => Self::Mat4x2,
            Keyword::Mat4x3 => Self::Mat4x3,
            _ => return Self::from_sampler_keyword(k),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Expr(Expr),
    /// `return [expr];`
    Return {
        value: Option<Expr>,
        span: Span,
    },
    /// `<type> <name>[ = <init>];` at block scope.
    Decl(LocalDecl),
    /// Multiple names declared by one type, in the enclosing scope.
    DeclList {
        declarations: Vec<LocalDecl>,
        span: Span,
    },
    /// `{ <stmts> }` as a statement (compound).
    Block(Block),
    /// `if (<cond>) <then> [else <else_>]`
    If {
        cond: Expr,
        then: Box<Stmt>,
        else_: Option<Box<Stmt>>,
        span: Span,
    },
    /// `while (<cond>) <body>`
    While {
        cond: Expr,
        body: Box<Stmt>,
        span: Span,
    },
    /// `for (<init> <cond>; <step>) <body>`. `init` carries its own
    /// trailing `;`.
    For {
        init: ForInit,
        cond: Option<Expr>,
        step: Option<Expr>,
        body: Box<Stmt>,
        span: Span,
    },
    /// `do <body> while (<cond>);`
    Do {
        body: Box<Stmt>,
        cond: Expr,
        span: Span,
    },
    /// `break;`
    Break {
        span: Span,
    },
    /// `continue;`
    Continue {
        span: Span,
    },
    /// `discard;` — fragment-shader only; parser accepts everywhere.
    Discard {
        span: Span,
    },
    /// `switch (<discriminant>) { <body> }`. ESSL 3.00. Case / default
    /// labels appear inside `body.stmts` as their own `Stmt` variants.
    Switch {
        discriminant: Expr,
        body: Block,
        span: Span,
    },
    /// `case <value>:` label inside a switch body. The value must be
    /// a constant integer expression per spec; the parser is
    /// permissive and accepts any expression, leaving the constant
    /// check to a later pass.
    Case {
        value: Expr,
        span: Span,
    },
    /// `default:` label inside a switch body.
    Default {
        span: Span,
    },
}

impl Stmt {
    pub fn span(&self) -> Span {
        match self {
            Stmt::Expr(e) => e.span(),
            Stmt::Return { span, .. }
            | Stmt::If { span, .. }
            | Stmt::While { span, .. }
            | Stmt::For { span, .. }
            | Stmt::Do { span, .. }
            | Stmt::Break { span }
            | Stmt::Continue { span }
            | Stmt::Discard { span }
            | Stmt::Switch { span, .. }
            | Stmt::Case { span, .. }
            | Stmt::Default { span }
            | Stmt::DeclList { span, .. } => *span,
            Stmt::Decl(d) => d.span,
            Stmt::Block(b) => b.span,
        }
    }
}

/// Initializer slot of a `for` loop. The semicolon between `init` and
/// `cond` is consumed by whichever variant carries it (the [`LocalDecl`]
/// and the expression form both eat their own trailing `;`).
#[derive(Debug, Clone, PartialEq)]
pub enum ForInit {
    Empty,
    Decl(LocalDecl),
    DeclList(Vec<LocalDecl>),
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocalDecl {
    pub is_const: bool,
    pub precision: Option<PrecisionQualifier>,
    pub ty: TypeSpec,
    pub name: String,
    pub name_span: Span,
    pub array_length: Option<Expr>,
    pub init: Option<Expr>,
    pub span: Span,
}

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
            | Expr::Unary { span, .. }
            | Expr::Member { span, .. }
            | Expr::Index { span, .. }
            | Expr::Ternary { span, .. } => *span,
        }
    }
}
