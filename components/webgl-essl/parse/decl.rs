/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! External declarations: precision, globals, functions, and the helpers
//! that recognize types / storage qualifiers / precision qualifiers.

use crate::ast::{
    ExternalDecl, FunctionDef, GlobalDecl, Param, PrecisionDecl, PrecisionQualifier,
    StorageQualifier, StructDecl, StructField, TypeKind, TypeSpec,
};
use crate::error::{Error, ErrorKind};
use crate::span::Span;
use crate::token::{Keyword, Punct, TokenKind};

use super::Parser;

impl Parser {
    pub(super) fn external_decl(&mut self) -> Result<ExternalDecl, Error> {
        if let Some(start) = self.eat_keyword(Keyword::Precision) {
            return self.precision_decl(start);
        }
        if let Some(start) = self.eat_keyword(Keyword::Struct) {
            return self.struct_decl(start);
        }
        if let Some(start) = self.eat_keyword(Keyword::Layout) {
            self.expect_punct(Punct::LParen, "`(` after layout")?;
            let qualifier = self.expect_ident("layout qualifier")?;
            return if qualifier.0 == "location" {
                self.location_decl(start)
            } else {
                self.layout_uniform_block(start, qualifier)
            };
        }
        if matches!(self.peek_kind(), Some(TokenKind::Keyword(Keyword::Uniform)))
            && matches!(self.peek_at(1), Some(TokenKind::Ident(_)))
            && matches!(self.peek_at(2), Some(TokenKind::Punct(Punct::LBrace)))
        {
            let start = self.bump().expect("uniform keyword").span;
            return self.uniform_block(start, self.uniform_matrix_order);
        }
        if let Some(storage) = self.peek_storage_qualifier() {
            return self.global_decl(storage, None);
        }
        // A type starts either a function definition or a global decl
        // without a storage qualifier. The next-after-name token picks:
        // `(` => function, `;` => global.
        self.type_starting_decl()
    }

    fn struct_decl(&mut self, start: Span) -> Result<ExternalDecl, Error> {
        let (name, name_span) = match self.peek_kind() {
            Some(TokenKind::Ident(_)) => {
                let (n, s) = self.expect_ident("struct name")?;
                (Some(n), Some(s))
            },
            _ => (None, None),
        };
        // Register the name in the parser's struct-index map so
        // subsequent `type_spec` calls accept it as a user type.
        // The index matches the order this StructDecl will appear
        // in the translation unit's decls list (counting only
        // Struct ExternalDecls).
        if let Some(n) = &name {
            let idx = self.struct_indices.len() as u32;
            self.struct_indices.insert(n.clone(), idx);
        }
        self.expect_punct(Punct::LBrace, "`{` (struct body)")?;
        let mut fields = Vec::new();
        loop {
            match self.peek_kind() {
                Some(TokenKind::Punct(Punct::RBrace)) | None => break,
                _ => self.struct_field_line(&mut fields)?,
            }
        }
        self.expect_punct(Punct::RBrace, "`}` (struct body)")?;
        let semi = self.expect_punct(Punct::Semi, "`;` after struct")?;
        Ok(ExternalDecl::Struct(StructDecl {
            name,
            name_span,
            fields,
            span: start.merge(semi),
        }))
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

    fn location_decl(&mut self, start: Span) -> Result<ExternalDecl, Error> {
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
        self.global_decl((storage.0, start), Some(location))
    }

    fn global_decl(
        &mut self,
        storage: (StorageQualifier, Span),
        location: Option<u32>,
    ) -> Result<ExternalDecl, Error> {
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
        let array_length = if matches!(sq, StorageQualifier::Uniform | StorageQualifier::Out)
            && matches!(self.peek_kind(), Some(TokenKind::Punct(Punct::LBracket)))
        {
            self.bump();
            let length = self.expr()?;
            let elements = length
                .integer_literal()
                .and_then(|value| u32::try_from(value).ok())
                .filter(|&value| value > 0)
                .ok_or_else(|| {
                    Error::new(
                        ErrorKind::Unsupported {
                            what: "global array bounds other than positive integer literals",
                        },
                        length.span(),
                    )
                })?;
            self.expect_punct(Punct::RBracket, "`]`")?;
            Some(elements)
        } else {
            None
        };
        let init = if sq == StorageQualifier::Const
            && matches!(self.peek_kind(), Some(TokenKind::Punct(Punct::Assign)))
        {
            self.bump();
            Some(self.expr()?)
        } else {
            None
        };
        let semi = self.expect_punct(Punct::Semi, "`;`")?;
        Ok(ExternalDecl::Global(GlobalDecl {
            storage: sq,
            location,
            interpolation,
            precision,
            ty,
            name,
            name_span,
            array_length,
            init,
            span: start_span.merge(semi),
        }))
    }

    fn type_starting_decl(&mut self) -> Result<ExternalDecl, Error> {
        let ty = self.type_spec()?;
        let (name, name_span) = self.expect_ident("function or variable name")?;
        match self.peek_kind() {
            Some(TokenKind::Punct(Punct::LParen)) => self.function_def_tail(ty, name, name_span),
            Some(TokenKind::Punct(Punct::Semi)) => {
                let semi = self.peek_span();
                self.bump();
                Ok(ExternalDecl::Global(GlobalDecl {
                    storage: StorageQualifier::None,
                    location: None,
                    interpolation: None,
                    precision: None,
                    ty: ty.clone(),
                    name,
                    name_span,
                    array_length: None,
                    init: None,
                    span: ty.span.merge(semi),
                }))
            },
            Some(k) => Err(Error::new(
                ErrorKind::Expected {
                    wanted: "`(` (function) or `;` (variable)",
                    got: k.label(),
                },
                self.peek_span(),
            )),
            None => Err(Error::new(
                ErrorKind::UnexpectedEof {
                    wanted: "`(` or `;`",
                },
                self.peek_span(),
            )),
        }
    }

    fn function_def_tail(
        &mut self,
        return_ty: TypeSpec,
        name: String,
        name_span: Span,
    ) -> Result<ExternalDecl, Error> {
        let start = return_ty.span;
        self.expect_punct(Punct::LParen, "`(`")?;
        let params = self.parse_params()?;
        self.expect_punct(Punct::RParen, "`)`")?;
        let body = self.block()?;
        let body_span = body.span;
        Ok(ExternalDecl::Function(FunctionDef {
            return_ty,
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
            let ty = self.type_spec()?;
            let (name, name_span) = self.expect_ident("parameter name")?;
            let ty_span = ty.span;
            params.push(Param {
                ty,
                name,
                span: ty_span.merge(name_span),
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
                if let Some(&idx) = self.struct_indices.get(name) {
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
