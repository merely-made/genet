// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! ESSL version and conditional directives. Keep source offsets in the token stream.

use crate::token::{Punct, Token, TokenKind};
use crate::{Error, ErrorKind, Span, lex};

struct Branch {
    parent_active: bool,
    active: bool,
    matched: bool,
    has_else: bool,
}

pub(crate) fn prepare(source: &str) -> Result<(Option<u32>, String), Error> {
    if !source.contains('#') {
        return Ok((None, source.to_owned()));
    }
    let uncommented = mask_comments(source);
    let mut output = uncommented.as_bytes().to_vec();
    let mut offset = 0;
    let mut version = None;
    let mut seen = false;
    let mut branches: Vec<Branch> = Vec::new();
    for physical_line in uncommented.split_inclusive('\n') {
        let start = offset;
        offset += physical_line.len();
        let active = branches.last().is_none_or(|branch| branch.active);
        let trimmed = physical_line.trim();
        let Some(line) = trimmed.strip_prefix('#') else {
            if !active {
                blank(&mut output[start..offset]);
            }
            seen |= !trimmed.is_empty();
            continue;
        };
        blank(&mut output[start..offset]);
        let span = Span::new(start, offset);
        let line = line.trim_start();
        let split = line
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(line.len());
        let (directive, argument) = line.split_at(split);
        let argument = argument.trim_start();
        let language = version.unwrap_or(100);
        match directive {
            "if" | "ifdef" | "ifndef" => {
                let matched = active
                    && match directive {
                        "if" => condition(argument, language, span)?,
                        "ifdef" => is_defined(argument, language, span)?,
                        _ => !is_defined(argument, language, span)?,
                    };
                branches.push(Branch {
                    parent_active: active,
                    active: matched,
                    matched,
                    has_else: false,
                });
            },
            "elif" | "else" => {
                let branch = branches
                    .last_mut()
                    .ok_or_else(|| invalid(span, "missing opening #if"))?;
                if branch.has_else || directive == "else" && !argument.is_empty() {
                    return Err(invalid(span, "unexpected conditional branch"));
                }
                branch.has_else = directive == "else";
                branch.active = branch.parent_active
                    && !branch.matched
                    && (branch.has_else || condition(argument, language, span)?);
                branch.matched |= branch.active;
            },
            "endif" => {
                if branches.pop().is_none() || !argument.is_empty() {
                    return Err(invalid(span, "unexpected #endif"));
                }
            },
            _ if !active => {},
            "version" if !seen => {
                let mut words = argument.split_whitespace();
                version = match (words.next(), words.next(), words.next()) {
                    (Some("100"), None, None) => Some(100),
                    (Some("300"), Some("es"), None) => Some(300),
                    _ => return Err(invalid(span, "invalid #version")),
                };
            },
            "pragma" => {},
            "" if argument.is_empty() => {},
            _ => return Err(invalid(span, line)),
        }
        seen = true;
    }
    if !branches.is_empty() {
        return Err(invalid(Span::new(offset, offset), "missing #endif"));
    }
    Ok((
        version,
        String::from_utf8(output).expect("blanking keeps valid UTF-8"),
    ))
}

fn invalid(span: Span, got: &str) -> Error {
    Error::new(
        ErrorKind::Expected {
            wanted: "an ESSL preprocessing directive",
            got: got.into(),
        },
        span,
    )
}

fn predefined(name: &str, version: u32) -> Option<i64> {
    match name {
        "GL_ES" | "GL_FRAGMENT_PRECISION_HIGH" => Some(1),
        "__VERSION__" => Some(i64::from(version)),
        _ => None,
    }
}

pub(crate) fn expand_predefined(tokens: &mut [Token], version: u32) {
    for token in tokens {
        if let TokenKind::Ident(name) = &token.kind
            && let Some(value) = predefined(name, version)
        {
            token.kind = TokenKind::IntLit(value);
        }
    }
}

fn is_defined(name: &str, version: u32, span: Span) -> Result<bool, Error> {
    let mut chars = name.chars();
    if !chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(invalid(span, "expected one macro name"));
    }
    Ok(predefined(name, version).is_some())
}

fn condition(argument: &str, version: u32, span: Span) -> Result<bool, Error> {
    let tokens = lex::lex_version(argument, version).map_err(|_| invalid(span, argument))?;
    let mut expression = Expression {
        tokens: &tokens,
        version,
    };
    let value = expression
        .parse(0, true, 0)
        .filter(|_| expression.tokens.is_empty());
    value.map(|n| n != 0).ok_or_else(|| invalid(span, argument))
}

struct Expression<'a> {
    tokens: &'a [Token],
    version: u32,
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
            TokenKind::Ident(name) if name == "defined" => {
                let grouped = self.punct(Punct::LParen);
                let (
                    Token {
                        kind: TokenKind::Ident(name),
                        ..
                    },
                    rest,
                ) = self.tokens.split_first()?
                else {
                    return None;
                };
                self.tokens = rest;
                if grouped && !self.punct(Punct::RParen) {
                    return None;
                }
                i64::from(predefined(name, self.version).is_some())
            },
            TokenKind::Ident(name) if evaluate => predefined(name, self.version)?,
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

fn blank(bytes: &mut [u8]) {
    for byte in bytes.iter_mut().filter(|byte| **byte != b'\n') {
        *byte = b' ';
    }
}

fn mask_comments(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut output = bytes.to_vec();
    let mut pos = 0;
    while pos + 1 < bytes.len() {
        let rest = &bytes[pos + 2..];
        let length = match &bytes[pos..pos + 2] {
            b"//" => rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len()),
            b"/*" => rest
                .windows(2)
                .position(|pair| pair == b"*/")
                .map_or(rest.len(), |end| end + 2),
            _ => {
                pos += 1;
                continue;
            },
        };
        let end = pos + length + 2;
        blank(&mut output[pos..end]);
        pos = end;
    }
    String::from_utf8(output).expect("blanking keeps valid UTF-8")
}
