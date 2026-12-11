// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use crate::ast::{ExternalDecl, GlobalDecl, StorageQualifier, StructDecl, TypeKind, TypeSpec};
use crate::error::{Error, ErrorKind};
use crate::span::Span;
use crate::token::{Keyword, Punct, TokenKind};

use super::{Parser, ScopedName};

impl Parser {
    pub(super) fn struct_index(&self, name: &str) -> Option<u32> {
        match self.scoped_name(name) {
            Some(ScopedName::Structure(index)) => Some(index),
            Some(ScopedName::Value) => None,
            None => self.struct_indices.get(name).copied(),
        }
    }

    pub(super) fn scoped_name(&self, name: &str) -> Option<ScopedName> {
        self.struct_scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).copied())
    }

    pub(super) fn declare_local_value(&mut self, name: &str, span: Span) -> Result<(), Error> {
        let scope = self
            .struct_scopes
            .last_mut()
            .expect("local declaration scope");
        if matches!(scope.get(name), Some(ScopedName::Structure(_))) {
            return Err(Error::new(
                ErrorKind::Expected {
                    wanted: "a name not already used by a type in this scope",
                    got: name.into(),
                },
                span,
            ));
        }
        scope.insert(name.into(), ScopedName::Value);
        Ok(())
    }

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
        let (name, name_span) = self.expect_ident("variable name after struct")?;
        self.global_declarators(
            decls,
            GlobalDecl {
                storage,
                location: None,
                interpolation,
                precision: None,
                ty,
                name,
                name_span,
                array_length: None,
                array_length_expr: None,
                init: None,
                span: name_span,
            },
        )?;
        Ok(true)
    }

    pub(super) fn struct_body(&mut self, start: Span) -> Result<(StructDecl, TypeKind), Error> {
        let local = !self.struct_scopes.is_empty();
        let index = self.next_struct_index;
        let (name, name_span) = if matches!(self.peek_kind(), Some(TokenKind::Ident(_))) {
            let (name, span) = self.expect_ident("struct name")?;
            if local
                && ["gl_", "webgl_", "_webgl_"]
                    .iter()
                    .any(|prefix| name.starts_with(prefix))
            {
                return Err(Error::new(
                    ErrorKind::Expected {
                        wanted: "an unreserved struct name",
                        got: name,
                    },
                    span,
                ));
            }
            if self.struct_scopes.last().map_or_else(
                || self.struct_indices.contains_key(&name),
                |names| names.contains_key(&name),
            ) {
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
        self.next_struct_index += 1;
        self.expect_punct(Punct::LBrace, "`{` (struct body)")?;
        let mut fields = Vec::new();
        while !matches!(
            self.peek_kind(),
            Some(TokenKind::Punct(Punct::RBrace)) | None
        ) {
            self.struct_field_line(&mut fields)?;
        }
        if local
            && let Some(length) = fields
                .iter()
                .filter_map(|field| field.array_length.as_ref())
                .find(|length| length.integer_literal().is_none())
        {
            // Local type shapes are registered out of lexical order. A
            // symbolic member size must not accidentally read a global
            // constant with the same name as a local binding.
            return Err(Error::new(
                ErrorKind::Unsupported {
                    what: "symbolic array lengths in local struct members",
                },
                length.span(),
            ));
        }
        let close = self.expect_punct(Punct::RBrace, "`}` (struct body)")?;
        let name = name.map(|name| {
            if let Some(scope) = self.struct_scopes.last_mut() {
                let internal = local_struct_name(index, &name);
                scope.insert(name, ScopedName::Structure(index));
                internal
            } else {
                self.struct_indices.insert(name.clone(), index);
                name
            }
        });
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

pub(super) fn local_struct_name(index: u32, name: &str) -> String {
    // '$' cannot appear in an authored GLSL identifier.
    format!("$struct_{index}_{name}")
}
