/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Byte-level lexer for ESSL 1.00 source. Produces a flat `Vec<Token>`;
//! parser consumes by index. ESSL source is small (single shader file),
//! so collecting up-front beats streaming.

use crate::error::{Error, ErrorKind};
use crate::span::Span;
use crate::token::{Keyword, Punct, Token, TokenKind};

pub fn lex(src: &str) -> Result<Vec<Token>, Error> {
    lex_version(src, 100)
}

pub(crate) fn lex_version(src: &str, version: u32) -> Result<Vec<Token>, Error> {
    let mut tokens = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let b = bytes[i];
        // Whitespace
        if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
            continue;
        }
        // Comments
        if b == b'/' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'/' {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if bytes[i + 1] == b'*' {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
                continue;
            }
        }
        // Identifier or keyword
        if is_ident_start(b) {
            let word_start = i;
            i += 1;
            while i < bytes.len() && is_ident_continue(bytes[i]) {
                i += 1;
            }
            let word = &src[word_start..i];
            let keyword = Keyword::from_word(word).filter(|keyword| {
                version >= 300
                    || !matches!(
                        keyword,
                        Keyword::Uint | Keyword::Uvec2 | Keyword::Uvec3 | Keyword::Uvec4
                    )
            });
            let kind = if let Some(k) = keyword {
                TokenKind::Keyword(k)
            } else {
                TokenKind::Ident(word.to_string())
            };
            tokens.push(Token {
                kind,
                span: Span::new(word_start, i),
            });
            continue;
        }
        // Number literal
        if b.is_ascii_digit() || (b == b'.' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit())
        {
            i = lex_number(src, bytes, i, version, &mut tokens)?;
            continue;
        }
        // Punctuation. Order matters: longer matches first.
        if let Some((p, len)) = match_punct(bytes, i) {
            tokens.push(Token {
                kind: TokenKind::Punct(p),
                span: Span::new(i, i + len),
            });
            i += len;
            continue;
        }
        return Err(Error::new(
            ErrorKind::UnexpectedByte(b),
            Span::new(start, start + 1),
        ));
    }
    Ok(tokens)
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn lex_number(
    src: &str,
    bytes: &[u8],
    start: usize,
    version: u32,
    out: &mut Vec<Token>,
) -> Result<usize, Error> {
    if bytes.get(start) == Some(&b'0') && matches!(bytes.get(start + 1), Some(b'x' | b'X')) {
        let mut end = start + 2;
        while bytes.get(end).is_some_and(u8::is_ascii_hexdigit) {
            end += 1;
        }
        let (kind, end) = integer_token(src, start, end, version, 16)?;
        out.push(Token {
            kind,
            span: Span::new(start, end),
        });
        return Ok(end);
    }
    let mut i = start;
    let mut is_float = false;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        is_float = true;
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        is_float = true;
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        let exp_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp_start {
            return Err(Error::new(ErrorKind::MalformedNumber, Span::new(start, i)));
        }
    }
    // Keep the existing float suffix handling independent of integer types.
    let kind = if is_float {
        if matches!(bytes.get(i), Some(b'f' | b'F')) {
            i += 1;
        }
        let v: f64 = src[start..i]
            .trim_end_matches(['f', 'F'])
            .parse()
            .map_err(|_| Error::new(ErrorKind::MalformedNumber, Span::new(start, i)))?;
        TokenKind::FloatLit(v)
    } else {
        let (kind, end) = integer_token(src, start, i, version, 10)?;
        i = end;
        kind
    };
    out.push(Token {
        kind,
        span: Span::new(start, i),
    });
    Ok(i)
}

fn integer_token(
    src: &str,
    start: usize,
    digits_end: usize,
    version: u32,
    radix: u32,
) -> Result<(TokenKind, usize), Error> {
    let unsigned = matches!(src.as_bytes().get(digits_end), Some(b'u' | b'U'));
    let end = digits_end + usize::from(unsigned);
    let malformed = || Error::new(ErrorKind::MalformedNumber, Span::new(start, end));
    if unsigned && version < 300 {
        return Err(malformed());
    }
    let digits_start = start + if radix == 16 { 2 } else { 0 };
    let digits = &src[digits_start..digits_end];
    let kind = if unsigned {
        let radix = if radix == 10 && digits.starts_with('0') {
            8
        } else {
            radix
        };
        TokenKind::UintLit(u32::from_str_radix(digits, radix).map_err(|_| malformed())?)
    } else if radix == 16 {
        let bits = u32::from_str_radix(digits, 16).map_err(|_| malformed())?;
        TokenKind::IntLit(i64::from(bits as i32))
    } else {
        TokenKind::IntLit(digits.parse().map_err(|_| malformed())?)
    };
    Ok((kind, end))
}

fn match_punct(bytes: &[u8], i: usize) -> Option<(Punct, usize)> {
    let b = bytes[i];
    let b2 = bytes.get(i + 1).copied();
    // Two-byte matches first.
    if let Some(n) = b2 {
        let pair = (b, n);
        let two = match pair {
            (b'=', b'=') => Some(Punct::Eq),
            (b'!', b'=') => Some(Punct::Ne),
            (b'<', b'=') => Some(Punct::Le),
            (b'>', b'=') => Some(Punct::Ge),
            (b'&', b'&') => Some(Punct::AndAnd),
            (b'|', b'|') => Some(Punct::OrOr),
            (b'+', b'+') => Some(Punct::PlusPlus),
            (b'-', b'-') => Some(Punct::MinusMinus),
            (b'+', b'=') => Some(Punct::PlusEq),
            (b'-', b'=') => Some(Punct::MinusEq),
            (b'*', b'=') => Some(Punct::StarEq),
            (b'/', b'=') => Some(Punct::SlashEq),
            (b'<', b'<') => Some(Punct::Shl),
            (b'>', b'>') => Some(Punct::Shr),
            _ => None,
        };
        if let Some(p) = two {
            return Some((p, 2));
        }
    }
    let one = match b {
        b'(' => Punct::LParen,
        b')' => Punct::RParen,
        b'{' => Punct::LBrace,
        b'}' => Punct::RBrace,
        b'[' => Punct::LBracket,
        b']' => Punct::RBracket,
        b',' => Punct::Comma,
        b';' => Punct::Semi,
        b'.' => Punct::Dot,
        b'=' => Punct::Assign,
        b'+' => Punct::Plus,
        b'-' => Punct::Minus,
        b'*' => Punct::Star,
        b'/' => Punct::Slash,
        b'%' => Punct::Percent,
        b'<' => Punct::Lt,
        b'>' => Punct::Gt,
        b'!' => Punct::Bang,
        b'&' => Punct::Amp,
        b'|' => Punct::Pipe,
        b'^' => Punct::Caret,
        b'~' => Punct::Tilde,
        b'?' => Punct::Question,
        b':' => Punct::Colon,
        _ => return None,
    };
    Some((one, 1))
}
