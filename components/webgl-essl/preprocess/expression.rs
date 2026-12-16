// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use crate::token::{Punct, Token, TokenKind};
use crate::{Error, Span};

use super::invalid;
use super::source::{Lexeme, as_token};

pub(super) fn evaluate(tokens: &[Lexeme], language: u32, span: Span) -> Result<bool, Error> {
    let tokens = convert(tokens, language)?;
    let mut expression = Expression { tokens: &tokens };
    expression
        .parse(0, true, 0)
        .filter(|_| expression.tokens.is_empty())
        .map(|value| value != 0)
        .ok_or_else(|| invalid(span, "invalid or undefined conditional expression"))
}

pub(super) fn line_control(
    tokens: &[Lexeme],
    language: u32,
    span: Span,
) -> Result<(u32, Option<u32>), Error> {
    let tokens = convert(tokens, language)?;
    let mut expression = Expression { tokens: &tokens };
    let invalid_line = || invalid(span, "invalid #line expression");
    let line = expression
        .parse(0, true, 0)
        .and_then(|line| u32::try_from(line).ok())
        .ok_or_else(invalid_line)?;
    let file = if expression.tokens.is_empty() {
        None
    } else {
        Some(
            expression
                .parse(0, true, 0)
                .and_then(|file| u32::try_from(file).ok())
                .ok_or_else(invalid_line)?,
        )
    };
    if !expression.tokens.is_empty() {
        return Err(invalid_line());
    }
    Ok((line, file))
}

fn convert(tokens: &[Lexeme], language: u32) -> Result<Vec<Token>, Error> {
    tokens
        .iter()
        .map(|token| as_token(token, language))
        .collect()
}
struct Expression<'a> {
    tokens: &'a [Token],
}

impl Expression<'_> {
    fn punct(&mut self, expected: Punct) -> bool {
        if matches!(self.tokens.first().map(|token| &token.kind), Some(TokenKind::Punct(p)) if *p == expected)
        {
            self.tokens = &self.tokens[1..];
            true
        } else {
            false
        }
    }

    fn parse(&mut self, min_binding: u8, evaluate: bool, depth: u8) -> Option<i64> {
        if depth >= 64 {
            return None;
        }
        let (first, rest) = self.tokens.split_first()?;
        self.tokens = rest;
        let mut value = match &first.kind {
            TokenKind::IntLit(n) => *n,
            TokenKind::UintLit(n) => i64::from(*n),
            TokenKind::Ident(_) if evaluate => return None,
            TokenKind::Ident(_) => 0,
            TokenKind::Punct(Punct::LParen) => {
                let nested = self.parse(0, evaluate, depth + 1)?;
                self.punct(Punct::RParen).then_some(nested)?
            },
            TokenKind::Punct(Punct::Bang) => i64::from(self.parse(12, evaluate, depth + 1)? == 0),
            TokenKind::Punct(Punct::Minus) => self.parse(12, evaluate, depth + 1)?.wrapping_neg(),
            TokenKind::Punct(Punct::Plus) => self.parse(12, evaluate, depth + 1)?,
            TokenKind::Punct(Punct::Tilde) => !self.parse(12, evaluate, depth + 1)?,
            _ => return None,
        };
        while let Some(Token {
            kind: TokenKind::Punct(op),
            ..
        }) = self.tokens.first()
        {
            let binding = binding(*op);
            if binding == 0 || binding < min_binding {
                break;
            }
            self.tokens = &self.tokens[1..];
            let rhs_active = evaluate
                && !(*op == Punct::AndAnd && value == 0 || *op == Punct::OrOr && value != 0);
            let rhs = self.parse(binding + 1, rhs_active, depth + 1)?;
            if evaluate {
                value = binary(*op, value, rhs)?;
            }
        }
        Some(value)
    }
}

fn binding(op: Punct) -> u8 {
    use Punct::*;
    match op {
        OrOr => 1,
        AndAnd => 2,
        Pipe => 3,
        Caret => 4,
        Amp => 5,
        Eq | Ne => 6,
        Lt | Le | Gt | Ge => 7,
        Shl | Shr => 8,
        Plus | Minus => 9,
        Star | Slash | Percent => 10,
        _ => 0,
    }
}

fn binary(op: Punct, a: i64, b: i64) -> Option<i64> {
    use Punct::*;
    Some(match op {
        OrOr => i64::from(a != 0 || b != 0),
        AndAnd => i64::from(a != 0 && b != 0),
        Pipe => a | b,
        Caret => a ^ b,
        Amp => a & b,
        Eq => i64::from(a == b),
        Ne => i64::from(a != b),
        Lt => i64::from(a < b),
        Le => i64::from(a <= b),
        Gt => i64::from(a > b),
        Ge => i64::from(a >= b),
        Shl => a.checked_shl(b.try_into().ok()?)?,
        Shr => a.checked_shr(b.try_into().ok()?)?,
        Plus => a.wrapping_add(b),
        Minus => a.wrapping_sub(b),
        Star => a.wrapping_mul(b),
        Slash => a.checked_div(b)?,
        Percent => a.checked_rem(b)?,
        _ => return None,
    })
}
