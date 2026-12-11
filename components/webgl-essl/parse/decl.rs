/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! External declarations: precision, globals, functions, and the helpers
//! that recognize types / storage qualifiers / precision qualifiers.

use crate::ast::{
    ExternalDecl, FunctionDef, FunctionPrototype, GlobalDecl, Param, ParamDirection, PrecisionDecl,
    PrecisionQualifier, StorageQualifier, StructField, TypeKind, TypeSpec,
};
use crate::error::{Error, ErrorKind};
use crate::span::Span;
use crate::token::{Keyword, Punct, TokenKind};

use super::Parser;

impl Parser {
    pub(super) fn external_decl(
        &mut self,
        declarations: &mut Vec<ExternalDecl>,
    ) -> Result<(), Error> {
        let declaration = if let Some(start) = self.eat_keyword(Keyword::Precision) {
            self.precision_decl(start)?
        } else if let Some(start) = self.eat_keyword(Keyword::Layout) {
            self.expect_punct(Punct::LParen, "`(` after layout")?;
            let qualifier = self.expect_ident("layout qualifier")?;
            if qualifier.0 == "location" {
                return self.location_decl(start, declarations);
            }
            self.layout_uniform_block(start, qualifier)?
        } else if matches!(self.peek_kind(), Some(TokenKind::Keyword(Keyword::Uniform)))
            && matches!(self.peek_at(1), Some(TokenKind::Ident(_)))
            && matches!(self.peek_at(2), Some(TokenKind::Punct(Punct::LBrace)))
        {
            let start = self.bump().expect("uniform keyword").span;
            self.uniform_block(start, self.uniform_matrix_order)?
        } else if let Some(storage) = self.peek_storage_qualifier() {
            return self.global_decl(storage, None, declarations);
        } else {
            return self.type_starting_decl(declarations);
        };
        declarations.push(declaration);
        Ok(())
    }

    pub(super) fn struct_field_line(&mut self, fields: &mut Vec<StructField>) -> Result<(), Error> {
        // `<type> <name> [, <name>]* ;` — multiple fields can share one type.
        let precision = self.maybe_precision_qualifier();
        let ty = self.type_spec()?;
        loop {
            let (name, name_span) = self.expect_ident("field name")?;
            let array = self.optional_array_length()?;
            let field_span = ty
                .span
                .merge(array.as_ref().map_or(name_span, |(_, span)| *span));
            fields.push(StructField {
                ty: ty.clone(),
                precision,
                name,
                name_span,
                array_length: array.map(|(length, _)| length),
                span: field_span,
            });
            match self.peek_kind() {
                Some(TokenKind::Punct(Punct::Comma)) => {
                    self.bump();
                    continue;
                },
                Some(TokenKind::Punct(Punct::Semi)) => {
                    self.bump();
                    return Ok(());
                },
                Some(k) => {
                    return Err(Error::new(
                        ErrorKind::Expected {
                            wanted: "`,` or `;`",
                            got: k.label(),
                        },
                        self.peek_span(),
                    ));
                },
                None => {
                    return Err(Error::new(
                        ErrorKind::UnexpectedEof {
                            wanted: "`,` or `;`",
                        },
                        self.peek_span(),
                    ));
                },
            }
        }
    }

    fn precision_decl(&mut self, kw_span: Span) -> Result<ExternalDecl, Error> {
        let q = match self.peek_kind() {
            Some(TokenKind::Keyword(k)) => {
                PrecisionQualifier::from_keyword(*k).ok_or_else(|| {
                    Error::new(
                        ErrorKind::Expected {
                            wanted: "precision qualifier",
                            got: self.peek_kind().unwrap().label(),
                        },
                        self.peek_span(),
                    )
                })?
            },
            Some(k) => {
                return Err(Error::new(
                    ErrorKind::Expected {
                        wanted: "precision qualifier",
                        got: k.label(),
                    },
                    self.peek_span(),
                ));
            },
            None => {
                return Err(Error::new(
                    ErrorKind::UnexpectedEof {
                        wanted: "precision qualifier",
                    },
                    self.peek_span(),
                ));
            },
        };
        self.bump();
        let ty = self.type_spec()?;
        let semi = self.expect_punct(Punct::Semi, "`;`")?;
        Ok(ExternalDecl::Precision(PrecisionDecl {
            qualifier: q,
            ty,
            span: kw_span.merge(semi),
        }))
    }

    pub(super) fn peek_storage_qualifier(&self) -> Option<(StorageQualifier, Span)> {
        match self.peek_kind() {
            Some(TokenKind::Keyword(Keyword::Attribute)) => {
                Some((StorageQualifier::Attribute, self.peek_span()))
            },
            Some(TokenKind::Keyword(Keyword::Uniform)) => {
                Some((StorageQualifier::Uniform, self.peek_span()))
            },
            Some(TokenKind::Keyword(Keyword::Varying)) => {
                Some((StorageQualifier::Varying, self.peek_span()))
            },
            Some(TokenKind::Keyword(Keyword::Const)) => {
                Some((StorageQualifier::Const, self.peek_span()))
            },
            Some(TokenKind::Keyword(Keyword::In)) => Some((StorageQualifier::In, self.peek_span())),
            Some(TokenKind::Keyword(Keyword::Out)) => {
                Some((StorageQualifier::Out, self.peek_span()))
            },
            Some(TokenKind::Keyword(Keyword::Centroid)) => {
                Some((StorageQualifier::Centroid, self.peek_span()))
            },
            Some(TokenKind::Keyword(Keyword::Flat)) => {
                Some((StorageQualifier::Flat, self.peek_span()))
            },
            Some(TokenKind::Keyword(Keyword::Smooth)) => {
                Some((StorageQualifier::Smooth, self.peek_span()))
            },
            _ => None,
        }
    }

    fn location_decl(
        &mut self,
        start: Span,
        declarations: &mut Vec<ExternalDecl>,
    ) -> Result<(), Error> {
        self.expect_punct(Punct::Assign, "`=` after location")?;
        let location = match self.peek_kind() {
            Some(TokenKind::IntLit(value)) => u32::try_from(*value).ok(),
            Some(TokenKind::UintLit(value)) => Some(*value),
            _ => None,
        }
        .ok_or_else(|| {
            Error::new(
                ErrorKind::Expected {
                    wanted: "a nonnegative integer location",
                    got: self
                        .peek_kind()
                        .map_or("end of file".into(), TokenKind::label),
                },
                self.peek_span(),
            )
        })?;
        self.bump();
        self.expect_punct(Punct::RParen, "`)` after location")?;
        let storage = self
            .peek_storage_qualifier()
            .filter(|(qualifier, _)| {
                matches!(qualifier, StorageQualifier::In | StorageQualifier::Out)
            })
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::Expected {
                        wanted: "`in` or `out` after layout",
                        got: self
                            .peek_kind()
                            .map_or("end of file".into(), TokenKind::label),
                    },
                    self.peek_span(),
                )
            })?;
        self.global_decl((storage.0, start), Some(location), declarations)
    }

    fn global_decl(
        &mut self,
        storage: (StorageQualifier, Span),
        location: Option<u32>,
        declarations: &mut Vec<ExternalDecl>,
    ) -> Result<(), Error> {
        let (mut sq, start_span) = storage;
        self.bump();
        let interpolation =
            if matches!(
                sq,
                StorageQualifier::Flat | StorageQualifier::Smooth | StorageQualifier::Centroid
            ) && let Some((direction @ (StorageQualifier::In | StorageQualifier::Out), _)) =
                self.peek_storage_qualifier()
            {
                self.bump();
                Some(std::mem::replace(&mut sq, direction))
            } else {
                None
            };
        let precision = self.maybe_precision_qualifier();
        let ty = self.type_spec()?;
        let (name, name_span) = self.expect_ident("variable name")?;
        self.global_declarators(
            declarations,
            GlobalDecl {
                storage: sq,
                location,
                interpolation,
                precision,
                ty,
                name,
                name_span,
                array_length: None,
                array_length_expr: None,
                init: None,
                span: start_span,
            },
        )
    }

    fn global_array_length(&mut self) -> Result<(Option<u32>, Option<crate::ast::Expr>), Error> {
        let Some((length, _)) = self.optional_array_length()? else {
            return Ok((None, None));
        };
        let Some(value) = length.integer_literal() else {
            return Ok((None, Some(length)));
        };
        let elements = u32::try_from(value)
            .ok()
            .filter(|&value| value > 0)
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::Unsupported {
                        what: "global array bounds must be positive integral constant expressions",
                    },
                    length.span(),
                )
            })?;
        Ok((Some(elements), None))
    }

    pub(super) fn global_initializer(
        &mut self,
        storage: StorageQualifier,
    ) -> Result<Option<crate::ast::Expr>, Error> {
        if matches!(storage, StorageQualifier::None | StorageQualifier::Const)
            && self.eat_punct(Punct::Assign).is_some()
        {
            return self.assignment_expr().map(Some);
        }
        Ok(None)
    }

    fn type_starting_decl(&mut self, declarations: &mut Vec<ExternalDecl>) -> Result<(), Error> {
        let start = self.peek_span();
        let precision = self.maybe_precision_qualifier();
        let ty = self.type_spec()?;
        let (name, name_span) = self.expect_ident("function or variable name")?;
        if matches!(self.peek_kind(), Some(TokenKind::Punct(Punct::LParen))) {
            declarations.push(self.function_tail(ty, precision, name, name_span)?);
            return Ok(());
        }
        self.global_declarators(
            declarations,
            GlobalDecl {
                storage: StorageQualifier::None,
                location: None,
                interpolation: None,
                precision,
                ty,
                name,
                name_span,
                array_length: None,
                array_length_expr: None,
                init: None,
                span: start,
            },
        )
    }

    pub(super) fn global_declarators(
        &mut self,
        declarations: &mut Vec<ExternalDecl>,
        mut declaration: GlobalDecl,
    ) -> Result<(), Error> {
        loop {
            let (array_length, array_length_expr) = self.global_array_length()?;
            let init = self.global_initializer(declaration.storage)?;
            let comma = self.eat_punct(Punct::Comma);
            let end = match comma {
                Some(span) => span,
                None => self.expect_punct(Punct::Semi, "`,` or `;` after declarator")?,
            };
            declarations.push(ExternalDecl::Global(GlobalDecl {
                array_length,
                array_length_expr,
                init,
                span: declaration.span.merge(end),
                ..declaration.clone()
            }));
            if comma.is_none() {
                return Ok(());
            }
            (declaration.name, declaration.name_span) = self.expect_ident("variable name")?;
            declaration.span = declaration.name_span;
        }
    }

    fn function_tail(
        &mut self,
        return_ty: TypeSpec,
        precision: Option<PrecisionQualifier>,
        name: String,
        name_span: Span,
    ) -> Result<ExternalDecl, Error> {
        let start = return_ty.span;
        self.expect_punct(Punct::LParen, "`(`")?;
        let params = self.parse_params()?;
        self.expect_punct(Punct::RParen, "`)`")?;
        if let Some(end) = self.eat_punct(Punct::Semi) {
            return Ok(ExternalDecl::FunctionPrototype(FunctionPrototype {
                return_ty,
                precision,
                name,
                name_span,
                params,
                span: start.merge(end),
            }));
        }
        let body = self.function_body(&params)?;
        let body_span = body.span;
        Ok(ExternalDecl::Function(FunctionDef {
            return_ty,
            precision,
            name,
            name_span,
            params,
            body,
            span: start.merge(body_span),
        }))
    }

    fn parse_params(&mut self) -> Result<Vec<Param>, Error> {
        if matches!(self.peek_kind(), Some(TokenKind::Punct(Punct::RParen))) {
            return Ok(Vec::new());
        }
        // `(void)` is the explicit-empty form; one-token lookahead picks
        // it without consuming `void` if it's actually a first-param type.
        if matches!(self.peek_kind(), Some(TokenKind::Keyword(Keyword::Void))) {
            if matches!(self.peek_at(1), Some(TokenKind::Punct(Punct::RParen))) {
                self.bump();
                return Ok(Vec::new());
            }
        }
        let mut params = Vec::new();
        loop {
            let start = self.peek_span();
            let is_const = matches!(self.peek_kind(), Some(TokenKind::Keyword(Keyword::Const)));
            if is_const {
                self.bump();
            }
            let direction = match self.peek_kind() {
                Some(TokenKind::Keyword(Keyword::Out)) => {
                    self.bump();
                    ParamDirection::Out
                },
                Some(TokenKind::Keyword(Keyword::InOut)) => {
                    self.bump();
                    ParamDirection::InOut
                },
                Some(TokenKind::Keyword(Keyword::In)) => {
                    self.bump();
                    ParamDirection::In
                },
                _ => ParamDirection::In,
            };
            if is_const && direction.writes() {
                return Err(Error::new(
                    ErrorKind::Expected {
                        wanted: "input direction for a const parameter",
                        got: format!("{direction:?}"),
                    },
                    start,
                ));
            }
            let precision = self.maybe_precision_qualifier();
            let ty = self.type_spec()?;
            if ty.kind == TypeKind::Void {
                return Err(Error::new(
                    ErrorKind::Unsupported {
                        what: "void parameter",
                    },
                    ty.span,
                ));
            }
            let (name, name_span) = if matches!(self.peek_kind(), Some(TokenKind::Ident(_))) {
                self.expect_ident("parameter name")?
            } else {
                (String::new(), ty.span)
            };
            let (array_length, end) = self
                .optional_array_length()?
                .map_or((None, name_span), |(length, span)| (Some(length), span));
            params.push(Param {
                ty,
                name,
                precision,
                array_length,
                direction,
                is_const,
                span: start.merge(end),
            });
            match self.peek_kind() {
                Some(TokenKind::Punct(Punct::Comma)) => {
                    self.bump();
                    continue;
                },
                Some(TokenKind::Punct(Punct::RParen)) => break,
                Some(k) => {
                    return Err(Error::new(
                        ErrorKind::Expected {
                            wanted: "`,` or `)`",
                            got: k.label(),
                        },
                        self.peek_span(),
                    ));
                },
                None => {
                    return Err(Error::new(
                        ErrorKind::UnexpectedEof {
                            wanted: "`,` or `)`",
                        },
                        self.peek_span(),
                    ));
                },
            }
        }
        Ok(params)
    }

    pub(super) fn maybe_precision_qualifier(&mut self) -> Option<PrecisionQualifier> {
        match self.peek_kind() {
            Some(TokenKind::Keyword(k)) => {
                if let Some(q) = PrecisionQualifier::from_keyword(*k) {
                    self.bump();
                    Some(q)
                } else {
                    None
                }
            },
            _ => None,
        }
    }

    pub(super) fn type_spec(&mut self) -> Result<TypeSpec, Error> {
        match self.peek_kind() {
            Some(TokenKind::Keyword(k)) => {
                if let Some(tk) = TypeKind::from_keyword(*k) {
                    let span = self.peek_span();
                    self.bump();
                    Ok(TypeSpec { kind: tk, span })
                } else {
                    Err(Error::new(
                        ErrorKind::Expected {
                            wanted: "type",
                            got: self.peek_kind().unwrap().label(),
                        },
                        self.peek_span(),
                    ))
                }
            },
            Some(TokenKind::Ident(name)) => {
                // Accept identifiers that name a previously-declared
                // struct as user types.
                if let Some(idx) = self.struct_index(name) {
                    let span = self.peek_span();
                    self.bump();
                    Ok(TypeSpec {
                        kind: TypeKind::Struct(idx),
                        span,
                    })
                } else {
                    Err(Error::new(
                        ErrorKind::Expected {
                            wanted: "type",
                            got: self.peek_kind().unwrap().label(),
                        },
                        self.peek_span(),
                    ))
                }
            },
            Some(k) => Err(Error::new(
                ErrorKind::Expected {
                    wanted: "type",
                    got: k.label(),
                },
                self.peek_span(),
            )),
            None => Err(Error::new(
                ErrorKind::UnexpectedEof { wanted: "type" },
                self.peek_span(),
            )),
        }
    }
}
