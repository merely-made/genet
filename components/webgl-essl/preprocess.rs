// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! ESSL preprocessing with separate compiler spans and authored locations.

mod expression;
mod macros;
mod source;

use std::fmt::Write as _;

use crate::ast::FRAG_DEPTH_EXT;
use crate::shader_constants::ShaderConstants;
use crate::{Error, ErrorKind, ShaderExtensions, Span, lex, token::Token};

use macros::{Macros, one_name};
pub(crate) use source::SourceMap;
use source::{Input, Lexeme, LineControl, Origin, compiler_tokens, identifier, is_space};

#[derive(Clone, Copy)]
enum ShaderExtension {
    FragDepth,
    DrawBuffers,
    ShaderTextureLod,
    StandardDerivatives,
}

impl ShaderExtension {
    const ALL: [Self; 4] = [
        Self::FragDepth,
        Self::StandardDerivatives,
        Self::DrawBuffers,
        Self::ShaderTextureLod,
    ];

    fn macro_name(self) -> &'static str {
        match self {
            Self::FragDepth => "GL_EXT_frag_depth",
            Self::DrawBuffers => "GL_EXT_draw_buffers",
            Self::ShaderTextureLod => "GL_EXT_shader_texture_lod",
            Self::StandardDerivatives => "GL_OES_standard_derivatives",
        }
    }

    fn available(self, extensions: ShaderExtensions, language: u32) -> bool {
        language == 100
            && match self {
                Self::FragDepth => extensions.ext_frag_depth,
                Self::DrawBuffers => extensions.ext_draw_buffers,
                Self::ShaderTextureLod => extensions.ext_shader_texture_lod,
                Self::StandardDerivatives => extensions.oes_standard_derivatives,
            }
    }

    fn from_macro(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|extension| extension.macro_name() == name)
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum ExtensionDirective {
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
    pub(crate) ext_draw_buffers_builtin: bool,
    pub(crate) ext_shader_texture_lod_builtin: bool,
    pub(crate) oes_standard_derivatives_builtin: bool,
    invariant_all: Option<Span>,
    pub(crate) info_log: String,
}

impl Prepared {
    pub(crate) fn invariant_outputs(&self, fragment: bool) -> Result<bool, Error> {
        if let Some(span) = self.invariant_all
            && fragment
            && self.version == Some(300)
        {
            return Err(Error::new(
                ErrorKind::Unsupported {
                    what: "STDGL invariant(all) in ESSL 300 fragment shader",
                },
                span,
            ));
        }
        Ok(self.invariant_all.is_some())
    }
}

pub(crate) fn prepare(
    source: &str,
    extensions: ShaderExtensions,
    context_limit: Option<usize>,
) -> Result<Prepared, Error> {
    let prepared = preprocess(source, extensions, context_limit)?;
    let limit = context_limit
        .unwrap_or_else(|| ShaderConstants::portable_token_limit(prepared.version.unwrap_or(100)));
    if let Some(token) = prepared
        .tokens
        .iter()
        .find(|token| token.span.end - token.span.start > limit)
    {
        return Err(Error::new(
            ErrorKind::TokenTooLong { limit },
            prepared.source_map.original(token.span),
        ));
    }
    Ok(prepared)
}

fn preprocess(
    source: &str,
    extensions: ShaderExtensions,
    context_limit: Option<usize>,
) -> Result<Prepared, Error> {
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
            ext_draw_buffers_builtin: false,
            ext_shader_texture_lod_builtin: false,
            oes_standard_derivatives_builtin: false,
            invariant_all: None,
            info_log: String::new(),
        });
    }
    let input = Input::new(source)?;
    let mut pp = Preprocessor {
        input: &input,
        context_limit,
        lines: LineControl {
            physical: 1,
            logical: 1,
            file: 0,
        },
        version: None,
        seen: false,
        seen_code: false,
        invariant_all: None,
        branches: Vec::new(),
        macros: Macros::new(extensions),
        directives: [ExtensionDirective::Disable; ShaderExtension::ALL.len()],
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
    pp.warn_extension_uses();
    let ext_frag_depth_builtin = pp.admitted(ShaderExtension::FragDepth);
    let ext_draw_buffers_builtin = pp.admitted(ShaderExtension::DrawBuffers);
    let ext_shader_texture_lod_builtin = pp.admitted(ShaderExtension::ShaderTextureLod);
    let oes_standard_derivatives_builtin = pp.admitted(ShaderExtension::StandardDerivatives);
    let (tokens, length, source_map) =
        compiler_tokens(pp.expanded, pp.version.unwrap_or(100), input.source_len)?;
    Ok(Prepared {
        version: pp.version,
        tokens,
        length,
        source_map,
        ext_frag_depth_builtin,
        ext_draw_buffers_builtin,
        ext_shader_texture_lod_builtin,
        oes_standard_derivatives_builtin,
        invariant_all: pp.invariant_all,
        info_log: pp.info_log,
    })
}

struct Preprocessor<'a> {
    input: &'a Input,
    context_limit: Option<usize>,
    lines: LineControl,
    version: Option<u32>,
    seen: bool,
    seen_code: bool,
    invariant_all: Option<Span>,
    branches: Vec<Branch>,
    macros: Macros,
    directives: [ExtensionDirective; ShaderExtension::ALL.len()],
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
            "define" => {
                let limit = self
                    .context_limit
                    .unwrap_or_else(|| ShaderConstants::portable_token_limit(language));
                self.macros.define(args, span, limit)?;
            },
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
            "pragma" => {
                if args.iter().map(|arg| arg.text.as_ref()).eq([
                    "STDGL",
                    "invariant",
                    "(",
                    "all",
                    ")",
                ]) {
                    self.invariant_all = Some(span);
                }
            },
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
        // WebGL 1 allows late enable/require/warn in ESSL 100, for the
        // whole shader. ESSL 300 and disable always require early placement.
        if self.seen_code && (language == 300 || behavior.text.as_ref() == "disable") {
            return Err(invalid(span, "#extension must precede shader code"));
        }
        let name = name.text.as_ref();
        let behavior = behavior.text.as_ref();
        if let Some(extension) = ShaderExtension::from_macro(name) {
            if self.macros.extension_available(extension, language) {
                self.directives[extension as usize] = match behavior {
                    "enable" | "require" => ExtensionDirective::Enable,
                    "warn" => ExtensionDirective::Warn,
                    "disable" => ExtensionDirective::Disable,
                    _ => return Err(invalid(span, "unsupported #extension behavior")),
                };
                return Ok(());
            }
            let unavailable = || format!("{name} is not enabled on this context");
            if behavior == "require" {
                return Err(invalid(span, &unavailable()));
            }
            if matches!(behavior, "enable" | "warn" | "disable") {
                self.warn(origin, &unavailable());
            }
        } else if name == "all" && matches!(behavior, "warn" | "disable") {
            for extension in ShaderExtension::ALL {
                if !self.macros.extension_available(extension, language) {
                    continue;
                }
                self.directives[extension as usize] = if behavior == "warn" {
                    ExtensionDirective::Warn
                } else {
                    ExtensionDirective::Disable
                };
            }
        }
        match behavior {
            "warn" | "disable" => Ok(()),
            "enable" if name != "all" => Ok(()),
            _ => Err(invalid(span, "unsupported #extension behavior")),
        }
    }

    fn admitted(&self, extension: ShaderExtension) -> bool {
        self.directives[extension as usize] != ExtensionDirective::Disable
    }

    fn warn(&mut self, origin: Origin, message: &str) {
        log_warning(&mut self.info_log, origin, message);
    }

    fn flush(&mut self) -> Result<(), Error> {
        let code = std::mem::take(&mut self.code);
        let expanded = self
            .macros
            .expand(code, self.version.unwrap_or(100), false)?;
        self.expanded.extend(expanded);
        Ok(())
    }

    fn warn_extension_uses(&mut self) {
        // Match against the final behavior, including code that precedes
        // the last directive in an ESSL 100 shader.
        if self.directives[ShaderExtension::DrawBuffers as usize] == ExtensionDirective::Warn {
            for token in &self.expanded {
                if matches!(token.text.as_ref(), "gl_FragData" | "gl_FragColor") {
                    log_warning(
                        &mut self.info_log,
                        token.origin,
                        "fragment output uses GL_EXT_draw_buffers",
                    );
                }
            }
        }
        if self.directives[ShaderExtension::ShaderTextureLod as usize] == ExtensionDirective::Warn {
            for pair in self.expanded.windows(2) {
                if matches!(
                    pair[0].text.as_ref(),
                    "texture2DLodEXT"
                        | "texture2DProjLodEXT"
                        | "textureCubeLodEXT"
                        | "texture2DGradEXT"
                        | "texture2DProjGradEXT"
                        | "textureCubeGradEXT"
                ) && pair[1].text.as_ref() == "("
                {
                    log_warning(
                        &mut self.info_log,
                        pair[0].origin,
                        "texture lookup uses GL_EXT_shader_texture_lod",
                    );
                }
            }
        }
        if self.directives[ShaderExtension::FragDepth as usize] == ExtensionDirective::Warn {
            for token in &self.expanded {
                if token.text.as_ref() == FRAG_DEPTH_EXT {
                    log_warning(
                        &mut self.info_log,
                        token.origin,
                        "gl_FragDepthEXT uses GL_EXT_frag_depth",
                    );
                }
            }
        }
        if self.directives[ShaderExtension::StandardDerivatives as usize]
            == ExtensionDirective::Warn
        {
            for pair in self.expanded.windows(2) {
                if crate::ast::is_derivative(&pair[0].text) && pair[1].text.as_ref() == "(" {
                    log_warning(
                        &mut self.info_log,
                        pair[0].origin,
                        "derivative uses GL_OES_standard_derivatives",
                    );
                }
            }
        }
    }
}

fn log_warning(log: &mut String, origin: Origin, message: &str) {
    let _ = writeln!(log, "WARNING: {}:{}: {message}", origin.file, origin.line);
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
