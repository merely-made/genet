// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! ESSL preprocessing with separate compiler spans and authored locations.

mod expression;
mod macros;
mod source;

use std::fmt::Write as _;

use crate::ast::FRAG_DEPTH_EXT;
use crate::{Error, ErrorKind, ShaderExtensions, Span, lex, token::Token};

use macros::{Macros, one_name};
pub(crate) use source::SourceMap;
use source::{Input, Lexeme, LineControl, Origin, compiler_tokens, identifier, is_space};

const DEPTH_MACRO: &str = "GL_EXT_frag_depth";

#[derive(Default, PartialEq)]
enum DepthDirective {
    #[default]
    Disable,
    Enable,
    Warn,
}

struct Branch {
    parent_active: bool,
    active: bool,
    matched: bool,
    has_else: bool,
}

pub(crate) struct Prepared {
    pub(crate) version: Option<u32>,
    pub(crate) tokens: Vec<Token>,
    pub(crate) length: usize,
    pub(crate) source_map: SourceMap,
    pub(crate) ext_frag_depth_builtin: bool,
    pub(crate) info_log: String,
}

pub(crate) fn prepare(source: &str, extensions: ShaderExtensions) -> Result<Prepared, Error> {
    if !source.contains(['#', '\\', '\r', '\x0b', '\x0c'])
        && !source.contains("/*")
        && !source.contains("__")
        && !source.contains("GL_")
    {
        return Ok(Prepared {
            version: None,
            tokens: lex::lex_version(source, 100)?,
            length: source.len(),
            source_map: SourceMap::default(),
            ext_frag_depth_builtin: false,
            info_log: String::new(),
        });
    }
    let input = Input::new(source)?;
    let mut pp = Preprocessor {
        input: &input,
        lines: LineControl {
            physical: 1,
            logical: 1,
            file: 0,
        },
        version: None,
        seen: false,
        seen_code: false,
        branches: Vec::new(),
        macros: Macros::new(extensions),
        depth: DepthDirective::Disable,
        info_log: String::new(),
        code: Vec::new(),
        expanded: Vec::new(),
    };
    let mut start = 0;
    for line in input.text.split_inclusive('\n') {
        pp.line(start, line)?;
        start += line.len();
    }
    if !pp.branches.is_empty() {
        let end = input.source_len;
        return Err(invalid(Span::new(end, end), "missing #endif"));
    }
    pp.flush()?;
    let (tokens, length, source_map) =
        compiler_tokens(pp.expanded, pp.version.unwrap_or(100), input.source_len)?;
    Ok(Prepared {
        version: pp.version,
        tokens,
        length,
        source_map,
        ext_frag_depth_builtin: pp.depth != DepthDirective::Disable,
        info_log: pp.info_log,
    })
}

struct Preprocessor<'a> {
    input: &'a Input,
    lines: LineControl,
    version: Option<u32>,
    seen: bool,
    seen_code: bool,
    branches: Vec<Branch>,
    macros: Macros,
    depth: DepthDirective,
    info_log: String,
    code: Vec<Lexeme>,
    expanded: Vec<Lexeme>,
}

impl Preprocessor<'_> {
    fn line(&mut self, start: usize, line: &str) -> Result<(), Error> {
        let trimmed = line.trim_start_matches(|c: char| c.is_ascii() && is_space(c as u8));
        if trimmed.is_empty() {
            return Ok(());
        }
        let active = self.branches.last().is_none_or(|branch| branch.active);
        let Some(directive) = trimmed.strip_prefix('#') else {
            if active {
                self.seen_code = true;
                self.code
                    .extend(self.input.tokenize(start, line, self.lines));
            }
            self.seen = true;
            return Ok(());
        };

        self.flush()?;
        let origin = self.input.origin(start, start + line.len(), self.lines);
        let span = origin.span;
        let directive_start = start + line.len() - directive.len();
        let tokens = self.input.tokenize(directive_start, directive, self.lines);
        let Some((name, args)) = tokens.split_first() else {
            self.seen = true;
            return Ok(());
        };
        let language = self.version.unwrap_or(100);
        match name.text.as_ref() {
            "if" | "ifdef" | "ifndef" => {
                let matched = active
                    && match name.text.as_ref() {
                        "if" => self.condition(args, language, span)?,
                        "ifdef" => self.macros.defined(one_name(args, span)?, language),
                        _ => !self.macros.defined(one_name(args, span)?, language),
                    };
                self.branches.push(Branch {
                    parent_active: active,
                    active: matched,
                    matched,
                    has_else: false,
                });
            },
            "elif" | "else" => {
                let mut branch = self
                    .branches
                    .pop()
                    .ok_or_else(|| invalid(span, "missing opening #if"))?;
                let is_else = name.text.as_ref() == "else";
                if branch.has_else || is_else && !args.is_empty() {
                    return Err(invalid(span, "unexpected conditional branch"));
                }
                branch.has_else = is_else;
                branch.active = branch.parent_active
                    && !branch.matched
                    && (is_else || self.condition(args, language, span)?);
                branch.matched |= branch.active;
                self.branches.push(branch);
            },
            "endif" => {
                if self.branches.pop().is_none() || !args.is_empty() {
                    return Err(invalid(span, "unexpected #endif"));
                }
            },
            _ if !active => {},
            "version" if !self.seen => {
                let mut words = args.iter().map(|token| token.text.as_ref());
                self.version = match (words.next(), words.next(), words.next()) {
                    (Some("100"), None, None) => Some(100),
                    (Some("300"), Some("es"), None) => Some(300),
                    _ => return Err(invalid(span, "invalid #version")),
                };
            },
            "define" => self.macros.define(args, span)?,
            "undef" => self.macros.undefine(args, span)?,
            "line" => {
                let expanded = self.macros.expand(args.to_vec(), language, false)?;
                let (logical, file) = expression::line_control(&expanded, language, span)?;
                let next_physical = self
                    .input
                    .physical_line(start + line.len() - 1)
                    .saturating_add(1);
                self.lines = LineControl {
                    physical: next_physical,
                    logical,
                    file: file.unwrap_or(self.lines.file),
                };
            },
            "extension" => self.extension(args, origin, language)?,
            "error" => return Err(invalid(span, trimmed)),
            "pragma" => {},
            _ => return Err(invalid(span, trimmed)),
        }
        self.seen = true;
        Ok(())
    }

    fn condition(&mut self, tokens: &[Lexeme], language: u32, span: Span) -> Result<bool, Error> {
        let expanded = self.macros.expand(tokens.to_vec(), language, true)?;
        expression::evaluate(&expanded, language, span)
    }

    fn extension(&mut self, tokens: &[Lexeme], origin: Origin, language: u32) -> Result<(), Error> {
        let span = origin.span;
        let [name, colon, behavior] = tokens else {
            return Err(invalid(span, "invalid #extension directive"));
        };
        if !identifier(&name.text) || colon.text.as_ref() != ":" {
            return Err(invalid(span, "invalid #extension directive"));
        }
        if self.seen_code && (self.version == Some(300) || behavior.text.as_ref() == "disable") {
            return Err(invalid(span, "#extension must precede shader code"));
        }
        let name = name.text.as_ref();
        let behavior = behavior.text.as_ref();
        let available = self.macros.frag_depth_available(language);
        if name == DEPTH_MACRO {
            if self.seen_code {
                return Err(invalid(span, "#extension must precede shader code"));
            }
            if available {
                self.depth = match behavior {
                    "enable" | "require" => DepthDirective::Enable,
                    "warn" => DepthDirective::Warn,
                    "disable" => DepthDirective::Disable,
                    _ => return Err(invalid(span, "unsupported #extension behavior")),
                };
                return Ok(());
            }
            if behavior == "require" {
                return Err(invalid(
                    span,
                    "GL_EXT_frag_depth is not enabled on this context",
                ));
            }
            if matches!(behavior, "enable" | "warn" | "disable") {
                self.warn(origin, "GL_EXT_frag_depth is not enabled on this context");
            }
        } else if name == "all" && available && matches!(behavior, "warn" | "disable") {
            if self.seen_code {
                return Err(invalid(span, "#extension must precede shader code"));
            }
            self.depth = if behavior == "warn" {
                DepthDirective::Warn
            } else {
                DepthDirective::Disable
            };
        }
        match behavior {
            "warn" | "disable" => Ok(()),
            "enable" if name != "all" => Ok(()),
            _ => Err(invalid(span, "unsupported #extension behavior")),
        }
    }

    fn warn(&mut self, origin: Origin, message: &str) {
        let _ = writeln!(
            self.info_log,
            "WARNING: {}:{}: {message}",
            origin.file, origin.line
        );
    }

    fn flush(&mut self) -> Result<(), Error> {
        let code = std::mem::take(&mut self.code);
        let expanded = self
            .macros
            .expand(code, self.version.unwrap_or(100), false)?;
        if self.depth == DepthDirective::Warn {
            for token in &expanded {
                if token.text.as_ref() == FRAG_DEPTH_EXT {
                    self.warn(token.origin, "gl_FragDepthEXT uses GL_EXT_frag_depth");
                }
            }
        }
        self.expanded.extend(expanded);
        Ok(())
    }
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
