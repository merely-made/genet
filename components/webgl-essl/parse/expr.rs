/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Expressions: Pratt-driven climbing-precedence loop, primary atoms
//! (literals, identifiers, parenthesized expressions, constructor calls),
//! and the binding-power tables that govern operator precedence.
//!
//! Technique borrowed from chumsky's `pratt` module and matklad's
//! "Simple but Powerful Pratt Parsing"
//! (<https://matklad.github.io/2020/04/13/simple-but-powerful-pratt-parsing.html>).
//! Higher binding power = tighter binding. Left-associative pairs have
//! `r_bp > l_bp`; right-associative have `r_bp < l_bp`.

use crate::ast::{
    ArithmeticStep, AssignOp, BinOp, Expr, MAX_EXPR_DEPTH, MAX_EXPR_NODES, TypeKind, UnaryOp,
};
use crate::error::{Error, ErrorKind};
use crate::span::Span;
use crate::token::{Keyword, Punct, Token, TokenKind};

use super::{Parser, ScopedName};

mod budget;
use budget::{ParsedExpr, Usage, expression_limit};

impl Parser {
    pub(super) fn expr(&mut self) -> Result<Expr, Error> {
        self.sequence().map(|parsed| parsed.node)
    }

    pub(super) fn assignment_expr(&mut self) -> Result<Expr, Error> {
        self.expr_bp(0).map(|parsed| parsed.node)
    }

    fn sequence(&mut self) -> Result<ParsedExpr, Error> {
        let first = self.expr_bp(0)?;
        if self.eat_punct(Punct::Comma).is_none() {
            return Ok(first);
        }
        let mut span = first.span();
        let mut usage = first.usage;
        let mut operands = vec![first.node];
        loop {
            let next = self.expr_bp(0)?;
            span = span.merge(next.span());
            usage = usage.combine(next.usage);
            usage.nodes += 1; // Account for the comma even in the flat tree.
            if usage.nodes > MAX_EXPR_NODES {
                return Err(expression_limit(span, "node count", MAX_EXPR_NODES));
            }
            operands.push(next.node);
            if self.eat_punct(Punct::Comma).is_none() {
                break;
            }
        }
        usage.depth += 1;
        ParsedExpr::checked(Expr::Sequence { operands, span }, usage)
    }

    fn expr_bp(&mut self, min_bp: u8) -> Result<ParsedExpr, Error> {
        if self.expression_recursion == MAX_EXPR_DEPTH {
            return Err(expression_limit(
                self.peek_span(),
                "syntax depth",
                MAX_EXPR_DEPTH,
            ));
        }
        self.expression_recursion += 1;
        let result = self.expr_inner(min_bp);
        self.expression_recursion -= 1;
        result
    }

    fn expr_inner(&mut self, min_bp: u8) -> Result<ParsedExpr, Error> {
        // Prefix or primary.
        let mut lhs = if let Some(TokenKind::Punct(p)) = self.peek_kind() {
            if let Some(r_bp) = prefix_bp(*p) {
                let op_punct = *p;
                let op_span = self.peek_span();
                self.bump();
                let rhs = self.expr_bp(r_bp)?;
                let op = prefix_op_from_punct(op_punct);
                let span = op_span.merge(rhs.span());
                ParsedExpr::checked(
                    Expr::Unary {
                        op,
                        expr: Box::new(rhs.node),
                        span,
                    },
                    rhs.usage.parent(),
                )?
            } else {
                self.primary_expr()?
            }
        } else {
            self.primary_expr()?
        };

        // Postfix + infix + ternary loop.
        loop {
            let p = match self.peek_kind() {
                Some(TokenKind::Punct(p)) => *p,
                _ => break,
            };
            if let Some(l_bp) = postfix_bp(p) {
                if l_bp < min_bp {
                    break;
                }
                let op_span = self.peek_span();
                self.bump();
                lhs = self.apply_postfix(lhs, p, op_span)?;
                continue;
            }
            if p == Punct::Question {
                // Ternary `cond ? then : else_`. Binding power 3 sits
                // between assign (2) and log-or (3 too, but checked
                // after this arm). Right-associative: both branches
                // accept assignment via `expr_bp(0)`, so a nested
                // ternary in `else_` is grabbed via that recursion.
                let l_bp = TERNARY_BP;
                if l_bp < min_bp {
                    break;
                }
                self.bump();
                let then = self.sequence()?;
                self.expect_punct(Punct::Colon, "`:` (ternary)")?;
                let else_ = self.expr_bp(0)?;
                let span = lhs.span().merge(else_.span());
                let usage = lhs.usage.combine(then.usage).combine(else_.usage).parent();
                lhs = ParsedExpr::checked(
                    Expr::Ternary {
                        cond: Box::new(lhs.node),
                        then: Box::new(then.node),
                        else_: Box::new(else_.node),
                        span,
                    },
                    usage,
                )?;
                continue;
            }
            if let Some((l_bp, r_bp)) = infix_bp(p) {
                if l_bp < min_bp {
                    break;
                }
                self.bump();
                let rhs = self.expr_bp(r_bp)?;
                lhs = make_infix(p, lhs, rhs)?;
                continue;
            }
            break;
        }
        Ok(lhs)
    }

    fn apply_postfix(
        &mut self,
        lhs: ParsedExpr,
        p: Punct,
        op_span: Span,
    ) -> Result<ParsedExpr, Error> {
        match p {
            Punct::LParen => {
                let (args, args_usage) = self.call_args()?;
                let rparen = self.expect_punct(Punct::RParen, "`)`")?;
                // Callable shape is `ident(args)`; non-ident bases reach
                // here as `<computed>` so the validator rejects them.
                let callee_name = match &lhs.node {
                    Expr::Ident { name, .. } => match self.scoped_name(name) {
                        Some(ScopedName::Structure(index)) => {
                            super::struct_def::local_struct_name(index, name)
                        },
                        Some(ScopedName::Value) => format!("$value_{name}"),
                        None => name.clone(),
                    },
                    _ => "<computed>".to_string(),
                };
                let lhs_span = lhs.span();
                ParsedExpr::checked(
                    Expr::Call {
                        callee: callee_name,
                        callee_span: lhs_span,
                        args,
                        span: lhs_span.merge(rparen),
                    },
                    args_usage.parent(),
                )
            },
            Punct::Dot => {
                let (field, field_span) = self.expect_ident("field or swizzle")?;
                let base_span = lhs.span();
                ParsedExpr::checked(
                    Expr::Member {
                        base: Box::new(lhs.node),
                        field,
                        field_span,
                        span: base_span.merge(field_span),
                    },
                    lhs.usage.parent(),
                )
            },
            Punct::LBracket => {
                let index = self.sequence()?;
                let rbr = self.expect_punct(Punct::RBracket, "`]`")?;
                let base_span = lhs.span();
                if self.fragment_output_alias
                    && matches!(&lhs.node, Expr::Ident { name, .. } if name == "gl_FragData")
                {
                    let span = base_span.merge(rbr);
                    return if matches!(index.node, Expr::IntLit { value: 0, .. }) {
                        Ok(ParsedExpr::leaf(Expr::Ident {
                            name: crate::ast::LEGACY_FRAG_DATA_ZERO.into(),
                            span,
                        }))
                    } else {
                        Err(Error::new(
                            ErrorKind::Unsupported {
                                what: "fragment draw-buffer outputs beyond gl_FragData[0]",
                            },
                            span,
                        ))
                    };
                }
                ParsedExpr::checked(
                    Expr::Index {
                        base: Box::new(lhs.node),
                        index: Box::new(index.node),
                        span: base_span.merge(rbr),
                    },
                    lhs.usage.combine(index.usage).parent(),
                )
            },
            Punct::PlusPlus | Punct::MinusMinus => {
                let op = if p == Punct::PlusPlus {
                    UnaryOp::PostInc
                } else {
                    UnaryOp::PostDec
                };
                let base_span = lhs.span();
                ParsedExpr::checked(
                    Expr::Unary {
                        op,
                        expr: Box::new(lhs.node),
                        span: base_span.merge(op_span),
                    },
                    lhs.usage.parent(),
                )
            },
            _ => unreachable!("postfix_bp returned Some for non-postfix `{p:?}`"),
        }
    }

    fn primary_expr(&mut self) -> Result<ParsedExpr, Error> {
        match self.peek_kind() {
            Some(TokenKind::IntLit(_)) => {
                let span = self.peek_span();
                let value = match self.bump().unwrap().kind {
                    TokenKind::IntLit(v) => v,
                    _ => unreachable!(),
                };
                Ok(ParsedExpr::leaf(Expr::IntLit { value, span }))
            },
            Some(TokenKind::UintLit(_)) => {
                let Token {
                    kind: TokenKind::UintLit(value),
                    span,
                } = self.bump().unwrap()
                else {
                    unreachable!()
                };
                Ok(ParsedExpr::leaf(Expr::UintLit { value, span }))
            },
            Some(TokenKind::FloatLit(_)) => {
                let span = self.peek_span();
                let value = match self.bump().unwrap().kind {
                    TokenKind::FloatLit(v) => v,
                    _ => unreachable!(),
                };
                Ok(ParsedExpr::leaf(Expr::FloatLit { value, span }))
            },
            Some(TokenKind::Keyword(Keyword::True)) => {
                let span = self.peek_span();
                self.bump();
                Ok(ParsedExpr::leaf(Expr::BoolLit { value: true, span }))
            },
            Some(TokenKind::Keyword(Keyword::False)) => {
                let span = self.peek_span();
                self.bump();
                Ok(ParsedExpr::leaf(Expr::BoolLit { value: false, span }))
            },
            Some(TokenKind::Punct(Punct::LParen)) => {
                self.bump();
                let inner = self.sequence()?;
                self.expect_punct(Punct::RParen, "`)`")?;
                Ok(inner)
            },
            Some(TokenKind::Ident(_)) => {
                let span = self.peek_span();
                let name = match self.bump().unwrap().kind {
                    TokenKind::Ident(s) => s,
                    _ => unreachable!(),
                };
                // Postfix `(` / `.` / `[` / `++` / `--` are handled by
                // [`Self::apply_postfix`] via the Pratt loop.
                Ok(ParsedExpr::leaf(Expr::Ident { name, span }))
            },
            // Constructor: `<type-keyword>(args)`. Type keywords cannot
            // stand alone as expressions, so primary eats the whole call
            // shape directly.
            Some(TokenKind::Keyword(k)) if TypeKind::from_keyword(*k).is_some() => {
                let callee_span = self.peek_span();
                let kw = *k;
                self.bump();
                self.expect_punct(Punct::LParen, "`(` (constructor)")?;
                let (args, args_usage) = self.call_args()?;
                let rparen = self.expect_punct(Punct::RParen, "`)`")?;
                ParsedExpr::checked(
                    Expr::Call {
                        callee: type_keyword_spelling(kw).to_string(),
                        callee_span,
                        args,
                        span: callee_span.merge(rparen),
                    },
                    args_usage.parent(),
                )
            },
            Some(k) => Err(Error::new(
                ErrorKind::Expected {
                    wanted: "expression",
                    got: k.label(),
                },
                self.peek_span(),
            )),
            None => Err(Error::new(
                ErrorKind::UnexpectedEof {
                    wanted: "expression",
                },
                self.peek_span(),
            )),
        }
    }

    fn call_args(&mut self) -> Result<(Vec<Expr>, Usage), Error> {
        let mut args = Vec::new();
        let mut usage = Usage::default();
        if matches!(self.peek_kind(), Some(TokenKind::Punct(Punct::RParen))) {
            return Ok((args, usage));
        }
        loop {
            let arg = self.expr_bp(0)?;
            usage = usage.combine(arg.usage);
            if usage.nodes >= MAX_EXPR_NODES {
                return Err(expression_limit(arg.span(), "node count", MAX_EXPR_NODES));
            }
            args.push(arg.node);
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
        Ok((args, usage))
    }
}

// ---------- binding-power tables --------------------------------------
//
// Numbers gapped by 2. Renumbered for ESSL 3.00's full precedence
// table: shift / relational / equality / bitwise AND / bitwise XOR /
// bitwise OR all need slots between additive and the logical
// operators.

/// Binding power for the ternary `?:` operator. Sits between
/// assignment (l_bp = 2) and logical OR (l_bp = 5), checked as a
/// special case in the Pratt loop because ternary is mixfix.
const TERNARY_BP: u8 = 3;

fn infix_bp(p: Punct) -> Option<(u8, u8)> {
    Some(match p {
        Punct::Assign | Punct::PlusEq | Punct::MinusEq | Punct::StarEq | Punct::SlashEq => (2, 1),
        Punct::OrOr => (5, 6),
        Punct::CaretCaret => (6, 7),
        Punct::AndAnd => (7, 8),
        Punct::Pipe => (9, 10),
        Punct::Caret => (11, 12),
        Punct::Amp => (13, 14),
        Punct::Eq | Punct::Ne => (15, 16),
        Punct::Lt | Punct::Le | Punct::Gt | Punct::Ge => (17, 18),
        Punct::Shl | Punct::Shr => (19, 20),
        Punct::Plus | Punct::Minus => (21, 22),
        Punct::Star | Punct::Slash | Punct::Percent => (23, 24),
        _ => return None,
    })
}

fn prefix_bp(p: Punct) -> Option<u8> {
    Some(match p {
        Punct::Plus
        | Punct::Minus
        | Punct::Bang
        | Punct::Tilde
        | Punct::PlusPlus
        | Punct::MinusMinus => 25,
        _ => return None,
    })
}

fn postfix_bp(p: Punct) -> Option<u8> {
    Some(match p {
        Punct::LParen | Punct::Dot | Punct::LBracket | Punct::PlusPlus | Punct::MinusMinus => 27,
        _ => return None,
    })
}

fn prefix_op_from_punct(p: Punct) -> UnaryOp {
    match p {
        Punct::Plus => UnaryOp::Pos,
        Punct::Minus => UnaryOp::Neg,
        Punct::Bang => UnaryOp::Not,
        Punct::Tilde => UnaryOp::BitNot,
        Punct::PlusPlus => UnaryOp::PreInc,
        Punct::MinusMinus => UnaryOp::PreDec,
        _ => unreachable!("prefix_bp returned Some for non-prefix `{p:?}`"),
    }
}

fn make_infix(p: Punct, lhs: ParsedExpr, rhs: ParsedExpr) -> Result<ParsedExpr, Error> {
    let span = lhs.span().merge(rhs.span());
    if let Some(op) = assign_op_from_punct(p) {
        return ParsedExpr::checked(
            Expr::Assign {
                op,
                lhs: Box::new(lhs.node),
                rhs: Box::new(rhs.node),
                span,
            },
            lhs.usage.combine(rhs.usage).parent(),
        );
    }
    let op = match p {
        Punct::OrOr => BinOp::LogOr,
        Punct::AndAnd => BinOp::LogAnd,
        Punct::CaretCaret => BinOp::LogXor,
        Punct::Pipe => BinOp::BitOr,
        Punct::Caret => BinOp::BitXor,
        Punct::Amp => BinOp::BitAnd,
        Punct::Eq => BinOp::Eq,
        Punct::Ne => BinOp::Ne,
        Punct::Lt => BinOp::Lt,
        Punct::Le => BinOp::Le,
        Punct::Gt => BinOp::Gt,
        Punct::Ge => BinOp::Ge,
        Punct::Shl => BinOp::Shl,
        Punct::Shr => BinOp::Shr,
        Punct::Plus => BinOp::Add,
        Punct::Minus => BinOp::Sub,
        Punct::Star => BinOp::Mul,
        Punct::Slash => BinOp::Div,
        Punct::Percent => BinOp::Rem,
        _ => unreachable!("infix_bp returned Some for non-binary `{p:?}`"),
    };
    let mut usage = lhs.usage.combine(rhs.usage).parent();
    let node = match lhs.node {
        Expr::ArithmeticChain {
            first, mut steps, ..
        } if op.eager_arithmetic() => {
            usage.depth = lhs.usage.depth.max(rhs.usage.depth + 1);
            steps.push(ArithmeticStep {
                op,
                rhs: rhs.node,
                span,
            });
            Expr::ArithmeticChain { first, steps, span }
        },
        Expr::Binary {
            op: previous,
            lhs: first,
            rhs: second,
            span: previous_span,
        } if op.eager_arithmetic() && previous.eager_arithmetic() => {
            usage.depth = lhs.usage.depth.max(rhs.usage.depth + 1);
            Expr::ArithmeticChain {
                first,
                steps: vec![
                    ArithmeticStep {
                        op: previous,
                        rhs: *second,
                        span: previous_span,
                    },
                    ArithmeticStep {
                        op,
                        rhs: rhs.node,
                        span,
                    },
                ],
                span,
            }
        },
        left => Expr::Binary {
            op,
            lhs: Box::new(left),
            rhs: Box::new(rhs.node),
            span,
        },
    };
    ParsedExpr::checked(node, usage)
}

fn assign_op_from_punct(p: Punct) -> Option<AssignOp> {
    Some(match p {
        Punct::Assign => AssignOp::Assign,
        Punct::PlusEq => AssignOp::AddAssign,
        Punct::MinusEq => AssignOp::SubAssign,
        Punct::StarEq => AssignOp::MulAssign,
        Punct::SlashEq => AssignOp::DivAssign,
        _ => return None,
    })
}

fn type_keyword_spelling(k: Keyword) -> &'static str {
    match k {
        Keyword::Void => "void",
        Keyword::Bool => "bool",
        Keyword::Int => "int",
        Keyword::Uint => "uint",
        Keyword::Float => "float",
        Keyword::Vec2 => "vec2",
        Keyword::Vec3 => "vec3",
        Keyword::Vec4 => "vec4",
        Keyword::Bvec2 => "bvec2",
        Keyword::Bvec3 => "bvec3",
        Keyword::Bvec4 => "bvec4",
        Keyword::Ivec2 => "ivec2",
        Keyword::Ivec3 => "ivec3",
        Keyword::Ivec4 => "ivec4",
        Keyword::Uvec2 => "uvec2",
        Keyword::Uvec3 => "uvec3",
        Keyword::Uvec4 => "uvec4",
        Keyword::Mat2 => "mat2",
        Keyword::Mat3 => "mat3",
        Keyword::Mat4 => "mat4",
        Keyword::Mat2x3 => "mat2x3",
        Keyword::Mat2x4 => "mat2x4",
        Keyword::Mat3x2 => "mat3x2",
        Keyword::Mat3x4 => "mat3x4",
        Keyword::Mat4x2 => "mat4x2",
        Keyword::Mat4x3 => "mat4x3",
        Keyword::Sampler2D => "sampler2D",
        Keyword::SamplerCube => "samplerCube",
        Keyword::Sampler3D => "sampler3D",
        Keyword::Sampler2DArray => "sampler2DArray",
        Keyword::ISampler2D => "isampler2D",
        Keyword::ISamplerCube => "isamplerCube",
        Keyword::ISampler3D => "isampler3D",
        Keyword::ISampler2DArray => "isampler2DArray",
        Keyword::USampler2D => "usampler2D",
        Keyword::USamplerCube => "usamplerCube",
        Keyword::USampler3D => "usampler3D",
        Keyword::USampler2DArray => "usampler2DArray",
        Keyword::Sampler2DShadow => "sampler2DShadow",
        Keyword::SamplerCubeShadow => "samplerCubeShadow",
        Keyword::Sampler2DArrayShadow => "sampler2DArrayShadow",
        _ => "<non-type-keyword>",
    }
}
