/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Statements: control flow (`if` / `while` / `for` / `do`), jumps,
//! local declarations, and the block body each function definition
//! consumes.

use crate::ast::{Block, ExternalDecl, ForInit, LocalDecl, Param, Stmt, TypeKind, TypeSpec};
use crate::error::{Error, ErrorKind};
use crate::token::{Keyword, Punct, TokenKind};

use super::Parser;

/// Discriminator shared by the three single-keyword jumps so they go
/// through one handler.
#[derive(Clone, Copy)]
enum JumpKind {
    Break,
    Continue,
    Discard,
}

impl Parser {
    pub(super) fn block(&mut self) -> Result<Block, Error> {
        self.in_struct_scope(Self::block_scoped)
    }

    pub(super) fn function_body(&mut self, params: &[Param]) -> Result<Block, Error> {
        self.in_struct_scope(|parser| {
            for param in params {
                if !param.name.is_empty() {
                    parser.declare_local_value(&param.name, param.span)?;
                }
            }
            parser.block_scoped()
        })
    }

    fn in_struct_scope<T>(
        &mut self,
        parse: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.struct_scopes.push(Default::default());
        let result = parse(self);
        self.struct_scopes.pop();
        result
    }

    fn block_scoped(&mut self) -> Result<Block, Error> {
        let lbrace = self.expect_punct(Punct::LBrace, "`{`")?;
        let mut stmts = Vec::new();
        loop {
            match self.peek_kind() {
                Some(TokenKind::Punct(Punct::RBrace)) | None => break,
                _ => stmts.push(self.stmt()?),
            }
        }
        let rbrace = self.expect_punct(Punct::RBrace, "`}`")?;
        Ok(Block {
            stmts,
            span: lbrace.merge(rbrace),
        })
    }

    fn stmt(&mut self) -> Result<Stmt, Error> {
        match self.peek_kind() {
            Some(TokenKind::Keyword(Keyword::Return)) => return self.parse_return(),
            Some(TokenKind::Keyword(Keyword::If)) => return self.parse_if(),
            Some(TokenKind::Keyword(Keyword::While)) => return self.parse_while(),
            Some(TokenKind::Keyword(Keyword::For)) => return self.parse_for(),
            Some(TokenKind::Keyword(Keyword::Do)) => return self.parse_do(),
            Some(TokenKind::Keyword(Keyword::Break)) => {
                return self.parse_simple_jump(JumpKind::Break);
            },
            Some(TokenKind::Keyword(Keyword::Continue)) => {
                return self.parse_simple_jump(JumpKind::Continue);
            },
            Some(TokenKind::Keyword(Keyword::Discard)) => {
                return self.parse_simple_jump(JumpKind::Discard);
            },
            Some(TokenKind::Keyword(Keyword::Switch)) => return self.parse_switch(),
            Some(TokenKind::Keyword(Keyword::Case)) => return self.parse_case_label(),
            Some(TokenKind::Keyword(Keyword::Default)) => return self.parse_default_label(),
            Some(TokenKind::Punct(Punct::LBrace)) => {
                let b = self.block()?;
                return Ok(Stmt::Block(b));
            },
            Some(TokenKind::Punct(Punct::Semi)) => {
                let span = self.expect_punct(Punct::Semi, "semicolon")?;
                return Ok(Stmt::Block(Block {
                    stmts: Vec::new(),
                    span,
                }));
            },
            _ => {},
        }
        if self.peek_starts_local_decl() {
            let (mut declarations, span) = self.local_declarations()?;
            return Ok(if declarations.len() == 1 {
                Stmt::Decl(declarations.remove(0))
            } else {
                Stmt::DeclList { declarations, span }
            });
        }
        let e = self.expr()?;
        self.expect_punct(Punct::Semi, "`;`")?;
        Ok(Stmt::Expr(e))
    }

    fn parse_return(&mut self) -> Result<Stmt, Error> {
        let start = self.peek_span();
        self.bump();
        let value = if matches!(self.peek_kind(), Some(TokenKind::Punct(Punct::Semi))) {
            None
        } else {
            Some(self.expr()?)
        };
        let semi = self.expect_punct(Punct::Semi, "`;`")?;
        Ok(Stmt::Return {
            value,
            span: start.merge(semi),
        })
    }

    fn parse_if(&mut self) -> Result<Stmt, Error> {
        let start = self.peek_span();
        self.bump();
        self.expect_punct(Punct::LParen, "`(`")?;
        let cond = self.expr()?;
        self.expect_punct(Punct::RParen, "`)`")?;
        let then = Box::new(self.in_struct_scope(Self::stmt)?);
        let else_ = if matches!(self.peek_kind(), Some(TokenKind::Keyword(Keyword::Else))) {
            self.bump();
            Some(Box::new(self.in_struct_scope(Self::stmt)?))
        } else {
            None
        };
        let end = match &else_ {
            Some(s) => s.span(),
            None => then.span(),
        };
        Ok(Stmt::If {
            cond,
            then,
            else_,
            span: start.merge(end),
        })
    }

    fn parse_while(&mut self) -> Result<Stmt, Error> {
        let start = self.peek_span();
        self.bump();
        self.expect_punct(Punct::LParen, "`(`")?;
        let cond = self.expr()?;
        self.expect_punct(Punct::RParen, "`)`")?;
        let body = Box::new(self.in_struct_scope(Self::stmt)?);
        let span = start.merge(body.span());
        Ok(Stmt::While { cond, body, span })
    }

    fn parse_do(&mut self) -> Result<Stmt, Error> {
        let start = self.peek_span();
        self.bump();
        let body = Box::new(self.in_struct_scope(Self::stmt)?);
        match self.peek_kind() {
            Some(TokenKind::Keyword(Keyword::While)) => {
                self.bump();
            },
            other => {
                return Err(Error::new(
                    ErrorKind::Expected {
                        wanted: "`while` after `do <body>`",
                        got: other.map(|k| k.label()).unwrap_or_else(|| "<eof>".into()),
                    },
                    self.peek_span(),
                ));
            },
        };
        self.expect_punct(Punct::LParen, "`(`")?;
        let cond = self.expr()?;
        self.expect_punct(Punct::RParen, "`)`")?;
        let semi = self.expect_punct(Punct::Semi, "`;`")?;
        Ok(Stmt::Do {
            body,
            cond,
            span: start.merge(semi),
        })
    }

    fn parse_for(&mut self) -> Result<Stmt, Error> {
        self.in_struct_scope(Self::parse_for_scoped)
    }

    fn parse_for_scoped(&mut self) -> Result<Stmt, Error> {
        let start = self.peek_span();
        self.bump();
        self.expect_punct(Punct::LParen, "`(`")?;
        let init = if matches!(self.peek_kind(), Some(TokenKind::Punct(Punct::Semi))) {
            self.bump();
            ForInit::Empty
        } else if self.peek_starts_local_decl() {
            let (mut declarations, _) = self.local_declarations()?;
            if declarations.len() == 1 {
                ForInit::Decl(declarations.remove(0))
            } else {
                ForInit::DeclList(declarations)
            }
        } else {
            let e = self.expr()?;
            self.expect_punct(Punct::Semi, "`;` after for-init")?;
            ForInit::Expr(e)
        };
        let cond = if matches!(self.peek_kind(), Some(TokenKind::Punct(Punct::Semi))) {
            None
        } else {
            Some(self.expr()?)
        };
        self.expect_punct(Punct::Semi, "`;` after for-cond")?;
        let step = if matches!(self.peek_kind(), Some(TokenKind::Punct(Punct::RParen))) {
            None
        } else {
            Some(self.expr()?)
        };
        self.expect_punct(Punct::RParen, "`)`")?;
        // A braced for-body shares the initializer's scope.
        let body = if matches!(self.peek_kind(), Some(TokenKind::Punct(Punct::LBrace))) {
            Box::new(Stmt::Block(self.block_scoped()?))
        } else {
            Box::new(self.stmt()?)
        };
        let span = start.merge(body.span());
        Ok(Stmt::For {
            init,
            cond,
            step,
            body,
            span,
        })
    }

    fn parse_simple_jump(&mut self, kind: JumpKind) -> Result<Stmt, Error> {
        let span_start = self.peek_span();
        self.bump();
        let semi = self.expect_punct(Punct::Semi, "`;`")?;
        let span = span_start.merge(semi);
        Ok(match kind {
            JumpKind::Break => Stmt::Break { span },
            JumpKind::Continue => Stmt::Continue { span },
            JumpKind::Discard => Stmt::Discard { span },
        })
    }

    fn peek_starts_local_decl(&self) -> bool {
        match self.peek_kind() {
            Some(TokenKind::Keyword(k)) => {
                if matches!(
                    k,
                    Keyword::Const
                        | Keyword::Lowp
                        | Keyword::Mediump
                        | Keyword::Highp
                        | Keyword::Struct
                ) {
                    return true;
                }
                if TypeKind::from_keyword(*k).is_some() {
                    let next = self.peek_at(1);
                    return !matches!(next, Some(TokenKind::Punct(Punct::LParen)));
                }
                false
            },
            // User-defined struct types: an Ident that names a
            // known struct followed by an Ident (the variable
            // name) starts a local decl.
            Some(TokenKind::Ident(name)) if self.struct_index(name).is_some() => {
                let next = self.peek_at(1);
                matches!(next, Some(TokenKind::Ident(_)))
            },
            _ => false,
        }
    }

    fn parse_switch(&mut self) -> Result<Stmt, Error> {
        let start = self.peek_span();
        self.bump();
        self.expect_punct(Punct::LParen, "`(` after `switch`")?;
        let discriminant = self.expr()?;
        self.expect_punct(Punct::RParen, "`)`")?;
        let body = self.block()?;
        let span = start.merge(body.span);
        Ok(Stmt::Switch {
            discriminant,
            body,
            span,
        })
    }

    fn parse_case_label(&mut self) -> Result<Stmt, Error> {
        let start = self.peek_span();
        self.bump();
        let value = self.expr()?;
        let colon = self.expect_punct(Punct::Colon, "`:` after `case <value>`")?;
        Ok(Stmt::Case {
            value,
            span: start.merge(colon),
        })
    }

    fn parse_default_label(&mut self) -> Result<Stmt, Error> {
        let start = self.peek_span();
        self.bump();
        let colon = self.expect_punct(Punct::Colon, "`:` after `default`")?;
        Ok(Stmt::Default {
            span: start.merge(colon),
        })
    }

    fn local_declarations(&mut self) -> Result<(Vec<LocalDecl>, crate::span::Span), Error> {
        let const_start = self.eat_keyword(Keyword::Const);
        let precision = self.maybe_precision_qualifier();
        let ty = if let Some(start) = self.eat_keyword(Keyword::Struct) {
            let (structure, kind) = self.struct_body(start)?;
            let ty = TypeSpec {
                kind,
                span: structure.span,
            };
            // A standalone named type specifier creates no object, even if
            // the fully specified type carries a qualifier such as const.
            let type_only = structure.name.is_some();
            self.local_structs.push(ExternalDecl::Struct(structure));
            if type_only && let Some(end) = self.eat_punct(Punct::Semi) {
                return Ok((Vec::new(), start.merge(end)));
            }
            ty
        } else {
            self.type_spec()?
        };
        let start = const_start.unwrap_or(ty.span);
        let mut declarations = Vec::new();
        loop {
            let (name, name_span) = self.expect_ident("variable name")?;
            let array_length = self.optional_array_length()?.map(|(expr, _)| expr);
            let init = if self.eat_punct(Punct::Assign).is_some() {
                Some(self.assignment_expr()?)
            } else {
                None
            };
            self.declare_local_value(&name, name_span)?;
            let comma = self.eat_punct(Punct::Comma);
            let end = match comma {
                Some(span) => span,
                None => self.expect_punct(Punct::Semi, "`,` or `;` after declarator")?,
            };
            declarations.push(LocalDecl {
                is_const: const_start.is_some(),
                precision,
                ty: ty.clone(),
                name,
                name_span,
                array_length,
                init,
                span: if declarations.is_empty() {
                    start
                } else {
                    name_span
                }
                .merge(end),
            });
            if comma.is_none() {
                return Ok((declarations, start.merge(end)));
            }
        }
    }
}
