/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Parser entry point + shared token-stream helpers. Grammar handlers
//! live in three submodules so each stays inspectable in one screen:
//!
//! - [`decl`] — external declarations (precision, globals, functions).
//! - [`stmt`] — statements (control flow, jumps, locals, blocks).
//! - [`expr`] — Pratt-driven expressions and primary atoms.
//!
//! Each submodule adds methods to [`Parser`] via `impl Parser { ... }`
//! blocks, so the call graph stays a single state machine despite the
//! split. The token-stream helpers ([`Parser::peek`] / [`Parser::bump`]
//! / [`Parser::expect_punct`] / [`Parser::expect_ident`] /
//! [`Parser::eat_keyword`]) live here; submodules read them through
//! private-but-child-visible Rust scoping rules.

use crate::ast::{
    DEPTH_RANGE, DEPTH_RANGE_DECL, DEPTH_RANGE_FIELDS, DEPTH_RANGE_TYPE, ExternalDecl, MatrixOrder,
    PrecisionQualifier, StructDecl, StructField, TranslationUnit, TypeKind, TypeSpec,
};
use crate::error::{Error, ErrorKind};
use crate::span::Span;
use crate::token::{Keyword, Punct, Token, TokenKind};

mod decl;
mod expr;
mod stmt;
mod struct_def;
mod uniform_block;

#[derive(Clone, Copy)]
enum ScopedName {
    Structure(u32),
    Value,
}

pub fn parse(tokens: Vec<Token>, src_len: usize) -> Result<TranslationUnit, Error> {
    parse_unit(tokens, src_len, false, None)
}

/// A legacy fragment exposes either the single indexed alias or the real
/// output array. Both forms allow invariant declarations of the built-ins.
pub(crate) fn parse_fragment(
    tokens: Vec<Token>,
    src_len: usize,
    draw_buffers: Option<u32>,
) -> Result<TranslationUnit, Error> {
    parse_unit(tokens, src_len, true, draw_buffers)
}

fn parse_unit(
    tokens: Vec<Token>,
    src_len: usize,
    legacy_fragment: bool,
    draw_buffers: Option<u32>,
) -> Result<TranslationUnit, Error> {
    let mut p = Parser {
        tokens,
        idx: 0,
        src_len,
        fragment_output_alias: legacy_fragment && draw_buffers.is_none(),
        expression_recursion: 0,
        struct_indices: std::collections::HashMap::new(),
        struct_scopes: Vec::new(),
        local_structs: Vec::new(),
        next_struct_index: 0,
        uniform_matrix_order: MatrixOrder::default(),
    };
    let start = p.peek_span().start;
    let mut decls = Vec::new();
    if p.tokens.iter().any(|token| {
        matches!(&token.kind, TokenKind::Ident(name) if name == DEPTH_RANGE || name == DEPTH_RANGE_TYPE)
    }) {
        // Intern the implicit type before authored structures. It participates
        // in ordinary member access and aggregate copies, not user reflection.
        let span = DEPTH_RANGE_DECL;
        p.struct_indices.insert(DEPTH_RANGE_TYPE.into(), 0);
        p.next_struct_index = 1;
        decls.push(ExternalDecl::Struct(StructDecl {
            name: Some(DEPTH_RANGE_TYPE.into()),
            name_span: None,
            fields: DEPTH_RANGE_FIELDS
                .map(|name| StructField {
                    ty: TypeSpec { kind: TypeKind::Float, span },
                    precision: Some(PrecisionQualifier::High),
                    name: name.into(),
                    name_span: span,
                    array_length: None,
                    span,
                })
                .into(),
            span,
        }));
    }
    while !p.at_end() {
        // A standalone invariant declaration of an existing fragment
        // output introduces neither a symbol nor a static write. Both names
        // may be qualified, even though writing to both is illegal.
        if legacy_fragment
            && matches!(p.peek_kind(), Some(TokenKind::Ident(word)) if word == "invariant")
            && matches!(p.peek_at(1), Some(TokenKind::Ident(name))
                if matches!(name.as_str(), "gl_FragColor" | "gl_FragData"))
        {
            p.bump();
            p.bump();
            p.expect_punct(Punct::Semi, "`;` after invariant declaration")?;
            continue;
        }
        if !p.file_scope_struct(&mut decls)? {
            p.external_decl(&mut decls)?;
        }
        // Only the declarations' nominal shapes are hoisted. Their names
        // were resolved under lexical scope while parsing the function.
        decls.append(&mut p.local_structs);
    }
    Ok(TranslationUnit {
        decls,
        span: Span::new(start, src_len),
        // Filled by the upper-layer [`crate::parse_source`] when the
        // raw text carried a `#version` directive; the byte-level
        // parser itself does not see that directive.
        version: None,
        source_map: Default::default(),
        ext_frag_depth_builtin: false,
        draw_buffers,
        broadcast_color: false,
        ext_shader_texture_lod_builtin: false,
        oes_standard_derivatives_builtin: false,
        preprocessor_info: String::new(),
    })
}

struct Parser {
    tokens: Vec<Token>,
    idx: usize,
    src_len: usize,
    fragment_output_alias: bool,
    expression_recursion: usize,
    uniform_matrix_order: MatrixOrder,
    /// User-defined struct names seen so far at file scope,
    /// mapped to their index in the translation unit's struct
    /// registry (assigned in source order). `type_spec` accepts
    /// any identifier in this map as a user-named struct type.
    struct_indices: std::collections::HashMap<String, u32>,
    struct_scopes: Vec<std::collections::HashMap<String, ScopedName>>,
    local_structs: Vec<ExternalDecl>,
    next_struct_index: u32,
}

impl Parser {
    fn at_end(&self) -> bool {
        self.idx >= self.tokens.len()
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.idx)
    }

    fn peek_kind(&self) -> Option<&TokenKind> {
        self.peek().map(|t| &t.kind)
    }

    fn peek_span(&self) -> Span {
        match self.peek() {
            Some(t) => t.span,
            None => Span::new(self.src_len, self.src_len),
        }
    }

    fn bump(&mut self) -> Option<Token> {
        if self.idx < self.tokens.len() {
            let t = self.tokens[self.idx].clone();
            self.idx += 1;
            Some(t)
        } else {
            None
        }
    }

    fn expect_punct(&mut self, want: Punct, label: &'static str) -> Result<Span, Error> {
        match self.peek_kind() {
            Some(TokenKind::Punct(p)) if *p == want => {
                let sp = self.peek_span();
                self.bump();
                Ok(sp)
            },
            Some(k) => Err(Error::new(
                ErrorKind::Expected {
                    wanted: label,
                    got: k.label(),
                },
                self.peek_span(),
            )),
            None => Err(Error::new(
                ErrorKind::UnexpectedEof { wanted: label },
                self.peek_span(),
            )),
        }
    }

    fn expect_ident(&mut self, label: &'static str) -> Result<(String, Span), Error> {
        match self.peek_kind() {
            Some(TokenKind::Ident(_)) => {
                let span = self.peek_span();
                let name = match self.bump().unwrap().kind {
                    TokenKind::Ident(s) => s,
                    _ => unreachable!(),
                };
                Ok((name, span))
            },
            Some(k) => Err(Error::new(
                ErrorKind::Expected {
                    wanted: label,
                    got: k.label(),
                },
                self.peek_span(),
            )),
            None => Err(Error::new(
                ErrorKind::UnexpectedEof { wanted: label },
                self.peek_span(),
            )),
        }
    }

    fn eat_keyword(&mut self, kw: Keyword) -> Option<Span> {
        match self.peek_kind() {
            Some(TokenKind::Keyword(k)) if *k == kw => {
                let sp = self.peek_span();
                self.bump();
                Some(sp)
            },
            _ => None,
        }
    }

    /// Peek the token at `idx + offset`, or `None` if past the end. Used
    /// by the two-token lookaheads in [`stmt::peek_starts_local_decl`]
    /// and [`decl::parse_params`].
    fn peek_at(&self, offset: usize) -> Option<&TokenKind> {
        self.tokens.get(self.idx + offset).map(|t| &t.kind)
    }
}
