/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use crate::ast::{
    Expr, ExternalDecl, MatrixOrder, UniformBlockDecl, UniformBlockInstance, UniformBlockMember,
};
use crate::error::{Error, ErrorKind};
use crate::span::Span;
use crate::token::{Keyword, Punct, TokenKind};

use super::Parser;

impl Parser {
    pub(super) fn eat_punct(&mut self, punct: Punct) -> Option<Span> {
        if self.peek_kind() != Some(&TokenKind::Punct(punct)) {
            return None;
        }
        self.bump().map(|token| token.span)
    }

    pub(super) fn layout_uniform_block(
        &mut self,
        start: Span,
        first: (String, Span),
    ) -> Result<ExternalDecl, Error> {
        let order = self
            .block_layout(first, true)?
            .unwrap_or(self.uniform_matrix_order);
        self.eat_keyword(Keyword::Uniform).ok_or_else(|| {
            Error::new(
                ErrorKind::Expected {
                    wanted: "`uniform` after block layout",
                    got: self
                        .peek_kind()
                        .map_or("end of file".into(), TokenKind::label),
                },
                self.peek_span(),
            )
        })?;
        if let Some(semi) = self.eat_punct(Punct::Semi) {
            self.uniform_matrix_order = order;
            return Ok(ExternalDecl::UniformBlockDefaults(start.merge(semi)));
        }
        self.uniform_block(start, order)
    }

    pub(super) fn uniform_block(
        &mut self,
        start: Span,
        matrix_order: MatrixOrder,
    ) -> Result<ExternalDecl, Error> {
        let (name, name_span) = self.expect_ident("uniform block name")?;
        self.expect_punct(Punct::LBrace, "`{` before uniform block members")?;
        let mut members = Vec::new();
        loop {
            let order = if self.eat_keyword(Keyword::Layout).is_some() {
                self.expect_punct(Punct::LParen, "`(` after layout")?;
                let first = self.expect_ident("uniform member layout qualifier")?;
                self.block_layout(first, false)?
            } else {
                None
            };
            let mut fields = Vec::new();
            self.struct_field_line(&mut fields)?;
            members.extend(fields.into_iter().map(|field| UniformBlockMember {
                field,
                matrix_order: order,
            }));
            if self.eat_punct(Punct::RBrace).is_some() {
                break;
            }
        }
        let instance = if matches!(self.peek_kind(), Some(TokenKind::Ident(_))) {
            let (name, name_span) = self.expect_ident("uniform block instance name")?;
            Some(UniformBlockInstance {
                name,
                name_span,
                array_length: self.optional_array_length()?.map(|(length, _)| length),
            })
        } else {
            None
        };
        let end = self.expect_punct(Punct::Semi, "`;` after uniform block")?;
        Ok(ExternalDecl::UniformBlock(UniformBlockDecl {
            name,
            name_span,
            members,
            instance,
            matrix_order,
            span: start.merge(end),
        }))
    }

    fn block_layout(
        &mut self,
        mut qualifier: (String, Span),
        allow_storage_layout: bool,
    ) -> Result<Option<MatrixOrder>, Error> {
        let mut order = None;
        loop {
            match qualifier.0.as_str() {
                "row_major" => order = Some(MatrixOrder::RowMajor),
                "column_major" => order = Some(MatrixOrder::ColumnMajor),
                "std140" if allow_storage_layout => {},
                "packed" | "shared" => {
                    return Err(Error::new(
                        ErrorKind::Unsupported {
                            what: "non-std140 uniform block storage",
                        },
                        qualifier.1,
                    ));
                },
                _ => {
                    return Err(Error::new(
                        ErrorKind::Expected {
                            wanted: "a permitted uniform block layout qualifier",
                            got: qualifier.0,
                        },
                        qualifier.1,
                    ));
                },
            }
            if self.eat_punct(Punct::Comma).is_none() {
                break;
            }
            qualifier = self.expect_ident("uniform block layout qualifier")?;
        }
        self.expect_punct(Punct::RParen, "`)` after uniform block layout")?;
        Ok(order)
    }

    pub(super) fn optional_array_length(&mut self) -> Result<Option<(Expr, Span)>, Error> {
        if self.eat_punct(Punct::LBracket).is_none() {
            return Ok(None);
        }
        let length = self.assignment_expr()?;
        let span = self.expect_punct(Punct::RBracket, "`]` after array length")?;
        Ok(Some((length, span)))
    }
}
