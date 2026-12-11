/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Source declarations for aggregate shader types and interface blocks.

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
    /// Inherits the block's matrix order unless the field overrides it.
    pub matrix_order: Option<MatrixOrder>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UniformBlockInstance {
    pub name: String,
    pub name_span: Span,
    pub array_length: Option<Expr>,
}
