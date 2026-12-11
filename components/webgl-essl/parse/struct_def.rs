// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use crate::ast::{ExternalDecl, GlobalDecl, StorageQualifier, StructDecl, TypeKind, TypeSpec};
use crate::error::{Error, ErrorKind};
use crate::span::Span;
use crate::token::{Keyword, Punct, TokenKind};

use super::Parser;

impl Parser {
    /// File-scope structure specifiers may name objects after the body.
    /// Emit the nominal type followed by each declarator so checking and
    /// lowering see the same nodes as in separate type and object declarations.
    pub(super) fn file_scope_struct(
        &mut self,
        decls: &mut Vec<ExternalDecl>,
    ) -> Result<bool, Error> {
        let (mut storage, _) = self
            .peek_storage_qualifier()
            .unwrap_or((StorageQualifier::None, self.peek_span()));
        let mut prefix = usize::from(storage != StorageQualifier::None);
        let interpolation = if matches!(
            storage,
            StorageQualifier::Flat | StorageQualifier::Smooth | StorageQualifier::Centroid
        ) {
            let direction = match self.peek_at(1) {
                Some(TokenKind::Keyword(Keyword::In)) => StorageQualifier::In,
                Some(TokenKind::Keyword(Keyword::Out)) => StorageQualifier::Out,
                _ => return Ok(false),
            };
            prefix += 1;
            Some(std::mem::replace(&mut storage, direction))
        } else {
            None
        };
        if !matches!(
            self.peek_at(prefix),
            Some(TokenKind::Keyword(Keyword::Struct))
        ) {
            return Ok(false);
        }
        for _ in 0..prefix {
            self.bump();
        }
        let start = self.eat_keyword(Keyword::Struct).expect("struct lookahead");
        let (definition, kind) = self.struct_body(start)?;
        if let Some(semi) = self.eat_punct(Punct::Semi) {
            decls.push(ExternalDecl::Struct(StructDecl {
                span: definition.span.merge(semi),
                ..definition
            }));
            return Ok(true);
        }
        let ty = TypeSpec {
            kind,
            span: definition.span,
        };
        decls.push(ExternalDecl::Struct(definition));
        loop {
            let (name, name_span) = self.expect_ident("variable name after struct")?;
            let array_length = self.global_array_length()?;
            let init =
                if storage == StorageQualifier::Const && self.eat_punct(Punct::Assign).is_some() {
                    Some(self.expr()?)
                } else {
                    None
                };
            let comma = self.eat_punct(Punct::Comma);
            let end = match comma {
                Some(span) => span,
                None => self.expect_punct(Punct::Semi, "`,` or `;` after struct declarator")?,
            };
            decls.push(ExternalDecl::Global(GlobalDecl {
                storage,
                location: None,
                interpolation,
                precision: None,
                ty: ty.clone(),
                name,
                name_span,
                array_length,
                init,
                span: name_span.merge(end),
            }));
            if comma.is_none() {
                return Ok(true);
            }
        }
    }

    fn struct_body(&mut self, start: Span) -> Result<(StructDecl, TypeKind), Error> {
        let (name, name_span) = if matches!(self.peek_kind(), Some(TokenKind::Ident(_))) {
            let (name, span) = self.expect_ident("struct name")?;
            if self.struct_indices.contains_key(&name) {
                return Err(Error::new(
                    ErrorKind::Expected {
                        wanted: "a new struct name",
                        got: name,
                    },
                    span,
                ));
            }
            (Some(name), Some(span))
        } else {
            (None, None)
        };
        // Count anonymous declarations too; later type indices must match
        // the checker and lowerer's source-ordered structure tables.
        let index = self.next_struct_index;
        self.next_struct_index += 1;
        if let Some(name) = &name {
            self.struct_indices.insert(name.clone(), index);
        }
        self.expect_punct(Punct::LBrace, "`{` (struct body)")?;
        let mut fields = Vec::new();
        while !matches!(
            self.peek_kind(),
            Some(TokenKind::Punct(Punct::RBrace)) | None
        ) {
            self.struct_field_line(&mut fields)?;
        }
        let close = self.expect_punct(Punct::RBrace, "`}` (struct body)")?;
        Ok((
            StructDecl {
                name,
                name_span,
                fields,
                span: start.merge(close),
            },
            TypeKind::Struct(index),
        ))
    }
}
