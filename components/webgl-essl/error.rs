use std::fmt;

use crate::span::{Span, line_column};

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Error {
    pub kind: ErrorKind,
    pub span: Span,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum ErrorKind {
    UnexpectedByte(u8),
    MalformedNumber,
    Expected { wanted: &'static str, got: String },
    UnexpectedEof { wanted: &'static str },
    Unsupported { what: &'static str },
    TokenTooLong { limit: usize },
    ExpressionLimit {
        resource: &'static str,
        limit: usize,
    },
}

impl Error {
    pub fn new(kind: ErrorKind, span: Span) -> Self {
        Self { kind, span }
    }

    pub fn display<'a>(&'a self, src: &'a str) -> ErrorDisplay<'a> {
        ErrorDisplay { err: self, src }
    }
}

pub struct ErrorDisplay<'a> {
    err: &'a Error,
    src: &'a str,
}

impl fmt::Display for ErrorDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (line, col) = line_column(self.src, self.err.span.start);
        match &self.err.kind {
            ErrorKind::UnexpectedByte(b) => {
                write!(f, "{line}:{col}: unexpected byte 0x{b:02x}")
            },
            ErrorKind::MalformedNumber => write!(f, "{line}:{col}: malformed number literal"),
            ErrorKind::Expected { wanted, got } => {
                write!(f, "{line}:{col}: expected {wanted}, got {got}")
            },
            ErrorKind::UnexpectedEof { wanted } => {
                write!(
                    f,
                    "{line}:{col}: unexpected end of input, expected {wanted}"
                )
            },
            ErrorKind::TokenTooLong { limit } => {
                write!(
                    f,
                    "{line}:{col}: GLSL token exceeds the WebGL limit ({limit})"
                )
            },
            ErrorKind::ExpressionLimit { resource, limit } => {
                write!(
                    f,
                    "{line}:{col}: expression exceeds the {resource} limit ({limit})"
                )
            },
            ErrorKind::Unsupported { what } => {
                write!(f, "{line}:{col}: spike does not yet support {what}")
            },
        }
    }
}
