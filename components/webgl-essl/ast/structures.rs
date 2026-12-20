use crate::span::Span;

use super::{Expr, PrecisionQualifier, TypeSpec};

#[derive(Debug, Clone, PartialEq)]
pub struct StructDecl {
    pub name: Option<String>,
    pub name_span: Option<Span>,
    pub fields: Vec<StructField>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StructField {
    pub ty: TypeSpec,
    pub precision: Option<PrecisionQualifier>,
    pub name: String,
    pub name_span: Span,
    pub array_length: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub enum MatrixOrder {
    #[default]
    ColumnMajor,
    RowMajor,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UniformBlockDecl {
    pub name: String,
    pub name_span: Span,
    pub members: Vec<UniformBlockMember>,
    pub instance: Option<UniformBlockInstance>,
    pub matrix_order: MatrixOrder,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UniformBlockMember {
    pub field: StructField,
    pub matrix_order: Option<MatrixOrder>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UniformBlockInstance {
    pub name: String,
    pub name_span: Span,
    pub array_length: Option<Expr>,
}
