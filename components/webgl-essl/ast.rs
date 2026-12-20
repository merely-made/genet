use crate::span::Span;
use crate::token::Keyword;

pub(crate) const LEGACY_FRAG_DATA_ZERO: &str = "gl_FragData[0]";
pub(crate) const FRAG_DEPTH_EXT: &str = "gl_FragDepthEXT";
pub(crate) const FRAG_COORD: &str = "gl_FragCoord";
pub(crate) const FRONT_FACING: &str = "gl_FrontFacing";
pub(crate) const DEPTH_RANGE: &str = "gl_DepthRange";
pub(crate) const DEPTH_RANGE_TYPE: &str = "gl_DepthRangeParameters";
pub(crate) const DEPTH_RANGE_FIELDS: [&str; 3] = ["near", "far", "diff"];
pub(crate) const DEPTH_RANGE_DECL: Span = Span { start: 0, end: 0 };
pub(crate) const DERIVATIVES: [&str; 3] = ["dFdx", "dFdy", "fwidth"];

pub(crate) fn is_derivative(name: &str) -> bool {
    DERIVATIVES.contains(&name)
}

mod expressions;
mod sampler;
mod structures;
pub use expressions::{ArithmeticStep, AssignOp, BinOp, Expr, UnaryOp};
pub(crate) use expressions::{MAX_EXPR_DEPTH, MAX_EXPR_NODES};
pub use sampler::{SamplerClass, SamplerDimension, SamplerType};
pub use structures::{
    MatrixOrder, StructDecl, StructField, UniformBlockDecl, UniformBlockInstance,
    UniformBlockMember,
};

#[derive(Debug, Clone, PartialEq)]
pub struct TranslationUnit {
    pub decls: Vec<ExternalDecl>,
    pub span: Span,
    pub version: Option<u32>,
    pub(crate) source_map: crate::preprocess::SourceMap,
    pub(crate) ext_frag_depth_builtin: bool,
    pub(crate) draw_buffers: Option<u32>,
    pub(crate) broadcast_color: bool,
    pub(crate) ext_shader_texture_lod_builtin: bool,
    pub(crate) oes_standard_derivatives_builtin: bool,
    pub(crate) invariants: std::collections::BTreeMap<String, Span>,
    pub(crate) invariant_all: bool,
    pub(crate) preprocessor_info: String,
}

impl TranslationUnit {
    pub(crate) fn effective_version(&self) -> u32 {
        self.version.unwrap_or(100)
    }

    pub(crate) fn fragment_depth_name(&self) -> Option<&'static str> {
        match self.effective_version() {
            300 => Some("gl_FragDepth"),
            100 if self.ext_frag_depth_builtin => Some(FRAG_DEPTH_EXT),
            _ => None,
        }
    }

    pub(crate) fn derivatives_available(&self) -> bool {
        self.effective_version() == 300 || self.oes_standard_derivatives_builtin
    }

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
    Precision(PrecisionDecl),
    Global(GlobalDecl),
    Function(FunctionDef),
    FunctionPrototype(FunctionPrototype),
    Struct(StructDecl),
    UniformBlock(UniformBlockDecl),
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
    pub location: Option<u32>,
    pub interpolation: Option<StorageQualifier>,
    pub precision: Option<PrecisionQualifier>,
    pub ty: TypeSpec,
    pub name: String,
    pub name_span: Span,
    pub array_length: Option<u32>,
    pub array_length_expr: Option<Expr>,
    pub init: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FunctionDef {
    pub return_ty: TypeSpec,
    pub precision: Option<PrecisionQualifier>,
    pub name: String,
    pub name_span: Span,
    pub params: Vec<Param>,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FunctionPrototype {
    pub return_ty: TypeSpec,
    pub precision: Option<PrecisionQualifier>,
    pub name: String,
    pub name_span: Span,
    pub params: Vec<Param>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub ty: TypeSpec,
    pub name: String,
    pub precision: Option<PrecisionQualifier>,
    pub array_length: Option<Expr>,
    pub direction: ParamDirection,
    pub is_const: bool,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ParamDirection {
    In,
    Out,
    InOut,
}

impl ParamDirection {
    pub(crate) fn writes(self) -> bool {
        self != Self::In
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum StorageQualifier {
    None,
    Attribute,
    Uniform,
    Varying,
    Const,
    In,
    Out,
    Centroid,
    Flat,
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
    Struct(u32),
    UniformBlock(u32),
}

impl TypeKind {
    pub(crate) fn is_unsigned(self) -> bool {
        matches!(self, Self::Uint | Self::Uvec2 | Self::Uvec3 | Self::Uvec4)
    }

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
    Return {
        value: Option<Expr>,
        span: Span,
    },
    Decl(LocalDecl),
    DeclList {
        declarations: Vec<LocalDecl>,
        span: Span,
    },
    Block(Block),
    If {
        cond: Expr,
        then: Box<Stmt>,
        else_: Option<Box<Stmt>>,
        span: Span,
    },
    While {
        cond: Expr,
        body: Box<Stmt>,
        span: Span,
    },
    For {
        init: ForInit,
        cond: Option<Expr>,
        step: Option<Expr>,
        body: Box<Stmt>,
        span: Span,
    },
    Do {
        body: Box<Stmt>,
        cond: Expr,
        span: Span,
    },
    Break {
        span: Span,
    },
    Continue {
        span: Span,
    },
    Discard {
        span: Span,
    },
    Switch {
        discriminant: Expr,
        body: Block,
        span: Span,
    },
    Case {
        value: Expr,
        span: Span,
    },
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
