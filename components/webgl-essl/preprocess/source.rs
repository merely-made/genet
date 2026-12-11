// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::sync::Arc;

use crate::{Error, ErrorKind, Span, lex, token::Token};

use super::invalid;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Origin {
    pub(crate) span: Span,
    pub(crate) line: u32,
    pub(crate) file: u32,
}

#[derive(Clone)]
pub(super) struct Lexeme {
    pub(super) text: Arc<str>,
    pub(super) origin: Origin,
    pub(super) hidden: Vec<u32>,
    pub(super) separated: bool,
}

impl Lexeme {
    pub(super) fn integer(value: i64, origin: Origin) -> Self {
        Self {
            text: value.to_string().into(),
            origin,
            hidden: Vec::new(),
            separated: false,
        }
    }
}

pub(super) struct Input {
    pub(super) text: String,
    byte_offsets: Vec<usize>,
    line_starts: Vec<usize>,
    pub(super) source_len: usize,
}

impl Input {
    pub(super) fn new(source: &str) -> Result<Self, Error> {
        let raw = source.as_bytes();
        let mut text = Vec::with_capacity(raw.len());
        let mut byte_offsets = Vec::with_capacity(raw.len() + 1);
        let mut line_starts = vec![0];
        let mut i = 0;
        while i < raw.len() {
            let splice =
                raw[i] == b'\\' && raw.get(i + 1).is_some_and(|b| matches!(b, b'\r' | b'\n'));
            let start = i;
            i += usize::from(splice);
            if matches!(raw[i], b'\r' | b'\n') {
                let next = raw.get(i + 1);
                let paired = matches!((raw[i], next), (b'\r', Some(b'\n')) | (b'\n', Some(b'\r')));
                i += 1 + usize::from(paired);
                line_starts.push(i);
                if !splice {
                    text.push(b'\n');
                    byte_offsets.push(start);
                }
            } else {
                text.push(raw[i]);
                byte_offsets.push(i);
                i += 1;
            }
        }
        byte_offsets.push(raw.len());
        // Comments are replaced by whitespace after splicing. A multiline
        // block comment does not terminate a directive, but its physical
        // lines remain counted by the independent location table.
        let mut i = 0;
        while i + 1 < text.len() {
            let end = match &text[i..i + 2] {
                b"//" => text[i + 2..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .map_or(text.len(), |n| i + 2 + n),
                b"/*" => text[i + 2..]
                    .windows(2)
                    .position(|bytes| bytes == b"*/")
                    .map(|n| i + 4 + n)
                    .ok_or_else(|| {
                        invalid(
                            Span::new(byte_offsets[i], raw.len()),
                            "unterminated block comment",
                        )
                    })?,
                _ => {
                    i += 1;
                    continue;
                },
            };
            text[i..end].fill(b' ');
            i = end;
        }
        Ok(Self {
            text: String::from_utf8(text).expect("normalizing ASCII syntax preserves UTF-8"),
            byte_offsets,
            line_starts,
            source_len: raw.len(),
        })
    }

    pub(super) fn physical_line(&self, offset: usize) -> u32 {
        self.line_starts
            .partition_point(|start| *start <= self.byte_offsets[offset]) as u32
    }

    pub(super) fn origin(&self, start: usize, end: usize, lines: LineControl) -> Origin {
        let byte_start = self.byte_offsets[start];
        // Trailing splices are not part of a token; when a token itself
        // crosses one, its physical span still encompasses the source.
        let byte_end = if end == start {
            byte_start
        } else {
            self.byte_offsets[end - 1] + 1
        };
        Origin {
            span: Span::new(byte_start, byte_end),
            line: lines
                .logical
                .saturating_add(self.physical_line(start).saturating_sub(lines.physical)),
            file: lines.file,
        }
    }

    pub(super) fn tokenize(&self, start: usize, text: &str, lines: LineControl) -> Vec<Lexeme> {
        let mut lexemes = Vec::new();
        let mut index = 0;
        let mut separated = false;
        let bytes = text.as_bytes();
        while index < bytes.len() {
            if is_space(bytes[index]) {
                index += 1;
                separated = true;
                continue;
            }
            let first = index;
            let byte = bytes[index];
            index += 1;
            if ident_start(byte) {
                while bytes.get(index).is_some_and(|&b| ident_continue(b)) {
                    index += 1;
                }
            } else if byte.is_ascii_digit()
                || byte == b'.' && bytes.get(index).is_some_and(u8::is_ascii_digit)
            {
                while bytes.get(index).is_some_and(|&next| {
                    ident_continue(next)
                        || next == b'.'
                        || matches!(next, b'+' | b'-') && matches!(bytes[index - 1], b'e' | b'E')
                }) {
                    index += 1;
                }
            } else if let Some((_, length)) = lex::match_punct(bytes, first) {
                index = first + length;
            } else if !byte.is_ascii() {
                index = first
                    + text[first..]
                        .chars()
                        .next()
                        .expect("a character")
                        .len_utf8();
            }
            lexemes.push(Lexeme {
                text: text[first..index].into(),
                origin: self.origin(start + first, start + index, lines),
                hidden: Vec::new(),
                separated,
            });
            separated = false;
        }
        lexemes
    }
}

#[derive(Clone, Copy)]
pub(super) struct LineControl {
    pub(super) physical: u32,
    pub(super) logical: u32,
    pub(super) file: u32,
}

pub(super) fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\x0b' | b'\x0c' | b'\n')
}

fn ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

fn ident_continue(byte: u8) -> bool {
    ident_start(byte) || byte.is_ascii_digit()
}

pub(super) fn identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(ident_start) && bytes.all(ident_continue)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SourceMap {
    entries: Vec<(Span, Origin)>,
    end: Option<(usize, usize)>,
}

impl SourceMap {
    pub(crate) fn location(&self, start: usize) -> Option<Origin> {
        let index = self
            .entries
            .partition_point(|(virtual_span, _)| virtual_span.start <= start);
        let (virtual_span, origin) = self.entries.get(index.checked_sub(1)?)?;
        (start < virtual_span.end).then_some(*origin)
    }

    pub(crate) fn original(&self, span: Span) -> Span {
        if let Some((virtual_end, original_end)) = self.end
            && span.start >= virtual_end
        {
            return Span::new(original_end, original_end);
        }
        let Some(first) = self.location(span.start) else {
            return span;
        };
        self.location(span.end.saturating_sub(1))
            .map_or(first.span, |last| first.span.merge(last.span))
    }
}

pub(super) fn compiler_tokens(
    expanded: Vec<Lexeme>,
    version: u32,
    original_len: usize,
) -> Result<(Vec<Token>, usize, SourceMap), Error> {
    let mut cursor = 0;
    let mut tokens = Vec::with_capacity(expanded.len());
    let mut entries = Vec::with_capacity(expanded.len());
    for lexeme in expanded {
        let mut token = as_token(&lexeme, version)?;
        // Never key generated syntax by its provenance. Repeated arguments
        // and adjacent expansions get separate, ordered compiler spans.
        let start = cursor.max(lexeme.origin.span.start);
        let end = start + lexeme.text.len();
        token.span = Span::new(start, end);
        cursor = end;
        entries.push((token.span, lexeme.origin));
        tokens.push(token);
    }
    let length = cursor.max(original_len);
    Ok((
        tokens,
        length,
        SourceMap {
            entries,
            end: Some((length, original_len)),
        },
    ))
}

pub(super) fn as_token(lexeme: &Lexeme, version: u32) -> Result<Token, Error> {
    let mut converted = lex::lex_version(&lexeme.text, version).map_err(|mut error| {
        error.span = lexeme.origin.span;
        error
    })?;
    if converted.len() != 1 {
        return Err(Error::new(ErrorKind::MalformedNumber, lexeme.origin.span));
    }
    Ok(converted.pop().expect("one token"))
}
