// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use crate::{Error, ErrorKind, ShaderExtensions, Span};

use super::source::{Lexeme, Origin, identifier};
use super::{ShaderExtension, invalid};

const MAX_EXPANSION_TOKENS: usize = 262_144;
const MAX_ARGUMENT_DEPTH: usize = 64;
const MAX_HIDE_SET: usize = 64;

#[derive(Debug, PartialEq)]
enum Piece {
    Token(Arc<str>),
    Parameter(usize),
}

#[derive(Debug)]
struct Macro {
    id: u32,
    parameters: Option<Vec<Arc<str>>>,
    replacement: Vec<Piece>,
    separation: Vec<bool>,
}

pub(super) struct Macros {
    definitions: HashMap<Arc<str>, Arc<Macro>>,
    next_id: u32,
    tokens_left: usize,
    extensions: ShaderExtensions,
}

impl Macros {
    pub(super) fn new(extensions: ShaderExtensions) -> Self {
        Self {
            definitions: HashMap::new(),
            next_id: 0,
            tokens_left: MAX_EXPANSION_TOKENS,
            extensions,
        }
    }

    pub(super) fn extension_available(&self, extension: ShaderExtension, language: u32) -> bool {
        extension.available(self.extensions, language)
    }

    fn builtin(&self, name: &str, language: u32, line: u32, file: u32) -> Option<i64> {
        if ShaderExtension::from_macro(name)
            .is_some_and(|extension| self.extension_available(extension, language))
        {
            Some(1)
        } else {
            predefined(name, language, line, file)
        }
    }

    pub(super) fn defined(&self, name: &str, language: u32) -> bool {
        self.builtin(name, language, 0, 0).is_some() || self.definitions.contains_key(name)
    }

    pub(super) fn define(
        &mut self,
        tokens: &[Lexeme],
        span: Span,
        limit: usize,
    ) -> Result<(), Error> {
        // Even unreferenced definitions must respect the token limit.
        // Check normalized lexemes, not the length of the replacement list.
        if let Some(token) = tokens.iter().find(|token| token.text.len() > limit) {
            return Err(Error::new(
                ErrorKind::TokenTooLong { limit },
                token.origin.span,
            ));
        }
        let (name, mut rest) = tokens
            .split_first()
            .ok_or_else(|| invalid(span, "missing macro name"))?;
        if !identifier(&name.text) {
            return Err(invalid(name.origin.span, "invalid macro name"));
        }
        if name.text.starts_with("GL_")
            || predefined(&name.text, 100, 0, 0).is_some()
            || name.text.as_ref() == "defined"
        {
            return Err(invalid(name.origin.span, "reserved macro name"));
        }
        // A parenthesis denotes parameters only when adjacent in the
        // normalized input, even if a splice joined its original spelling.
        let parameters = if rest
            .first()
            .is_some_and(|token| !token.separated && token.text.as_ref() == "(")
        {
            let (params, after) = parameters(&rest[1..], name.origin.span)?;
            rest = after;
            Some(params)
        } else {
            None
        };
        let replacement = rest
            .iter()
            .map(|token| {
                if token.text.as_ref() == "#" {
                    return Err(invalid(
                        token.origin.span,
                        "unsupported preprocessing operator",
                    ));
                }
                let index = parameters
                    .as_ref()
                    .and_then(|params| params.iter().position(|param| *param == token.text));
                Ok(match index {
                    Some(index) => Piece::Parameter(index),
                    None => Piece::Token(token.text.clone()),
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        // Identical redefinitions may vary the amount of whitespace, but
        // not the presence of a separation between replacement tokens.
        let separation: Vec<_> = rest.iter().skip(1).map(|token| token.separated).collect();
        if let Some(previous) = self.definitions.get(&name.text) {
            if previous.parameters == parameters
                && previous.replacement == replacement
                && previous.separation == separation
            {
                return Ok(());
            }
            return Err(invalid(name.origin.span, "incompatible macro redefinition"));
        }
        self.definitions.insert(
            name.text.clone(),
            Arc::new(Macro {
                id: self.next_id,
                parameters,
                replacement,
                separation,
            }),
        );
        self.next_id += 1;
        Ok(())
    }

    pub(super) fn undefine(&mut self, tokens: &[Lexeme], span: Span) -> Result<(), Error> {
        let name = one_name(tokens, span)?;
        if ShaderExtension::from_macro(name).is_some() || predefined(name, 100, 0, 0).is_some() {
            return Err(invalid(span, "cannot undefine a predefined macro"));
        }
        self.definitions.remove(name);
        Ok(())
    }

    pub(super) fn expand(
        &mut self,
        input: Vec<Lexeme>,
        language: u32,
        condition: bool,
    ) -> Result<Vec<Lexeme>, Error> {
        self.rescan(input.into(), language, condition, 0)
    }

    fn rescan(
        &mut self,
        mut pending: VecDeque<Lexeme>,
        language: u32,
        condition: bool,
        depth: usize,
    ) -> Result<Vec<Lexeme>, Error> {
        let mut output = Vec::new();
        while let Some(token) = pending.pop_front() {
            if condition && token.text.as_ref() == "defined" {
                // WebGL makes generated `defined` an error rather than
                // inheriting C++'s undefined preprocessor behavior.
                if !token.hidden.is_empty() {
                    return Err(invalid(
                        token.origin.span,
                        "macro expansion produced defined",
                    ));
                }
                output.push(self.consume_defined(&mut pending, token.origin, language)?);
                continue;
            }
            if let Some(value) =
                self.builtin(&token.text, language, token.origin.line, token.origin.file)
            {
                output.push(Lexeme::integer(value, token.origin));
                continue;
            }
            let Some(definition) = self.definitions.get(&token.text).cloned() else {
                output.push(token);
                continue;
            };
            if token.hidden.contains(&definition.id) {
                output.push(token);
                continue;
            }
            let (mut hidden, arguments) = if let Some(parameters) = &definition.parameters {
                if !take(&mut pending, "(") {
                    output.push(token);
                    continue;
                }
                if depth >= MAX_ARGUMENT_DEPTH {
                    return Err(invalid(token.origin.span, "macro argument nesting limit"));
                }
                let (args, close) = arguments(&mut pending, parameters.len(), token.origin.span)?;
                let mut expanded = vec![None; args.len()];
                for piece in &definition.replacement {
                    if let Piece::Parameter(index) = *piece
                        && expanded[index].is_none()
                    {
                        expanded[index] = Some(self.rescan(
                            args[index].clone().into(),
                            language,
                            false,
                            depth + 1,
                        )?);
                    }
                }
                // Only the macros disabled on both sides of the invocation
                // remain disabled when a function call crosses an expansion.
                let hidden = token
                    .hidden
                    .iter()
                    .copied()
                    .filter(|id| close.hidden.contains(id))
                    .collect();
                (hidden, expanded)
            } else {
                (token.hidden.clone(), Vec::new())
            };
            hide(&mut hidden, definition.id, token.origin.span)?;
            // Put replacement tokens back before unread input rather than
            // finishing a local string so aliases can consume following '('.
            for piece in definition.replacement.iter().rev() {
                match piece {
                    Piece::Token(text) => {
                        self.charge(1, token.origin.span)?;
                        pending.push_front(Lexeme {
                            text: text.clone(),
                            origin: token.origin,
                            hidden: hidden.clone(),
                            separated: false,
                        });
                    },
                    Piece::Parameter(index) => {
                        let expanded = arguments[*index]
                            .as_ref()
                            .expect("used argument is expanded");
                        self.charge(expanded.len(), token.origin.span)?;
                        for mut argument in expanded.iter().rev().cloned() {
                            for id in &hidden {
                                hide(&mut argument.hidden, *id, token.origin.span)?;
                            }
                            pending.push_front(argument);
                        }
                    },
                }
            }
        }
        Ok(output)
    }

    fn consume_defined(
        &self,
        pending: &mut VecDeque<Lexeme>,
        origin: Origin,
        language: u32,
    ) -> Result<Lexeme, Error> {
        let grouped = take(pending, "(");
        let name = pending
            .pop_front()
            .filter(|token| identifier(&token.text))
            .ok_or_else(|| invalid(origin.span, "defined requires a macro name"))?;
        if grouped && !take(pending, ")") {
            return Err(invalid(origin.span, "missing ')' after defined operand"));
        }
        Ok(Lexeme::integer(
            i64::from(self.defined(&name.text, language)),
            origin,
        ))
    }

    fn charge(&mut self, count: usize, span: Span) -> Result<(), Error> {
        self.tokens_left = self
            .tokens_left
            .checked_sub(count)
            .ok_or_else(|| invalid(span, "macro expansion token limit"))?;
        Ok(())
    }
}

fn parameters(mut rest: &[Lexeme], span: Span) -> Result<(Vec<Arc<str>>, &[Lexeme]), Error> {
    let mut params = Vec::new();
    if let Some(after) = strip_text(rest, ")") {
        return Ok((params, after));
    }
    loop {
        let (param, after) = rest
            .split_first()
            .ok_or_else(|| invalid(span, "missing macro parameter"))?;
        if !identifier(&param.text) || params.contains(&param.text) {
            return Err(invalid(
                param.origin.span,
                "invalid or duplicate macro parameter",
            ));
        }
        params.push(param.text.clone());
        if let Some(after) = strip_text(after, ")") {
            return Ok((params, after));
        }
        rest = strip_text(after, ",")
            .ok_or_else(|| invalid(span, "unterminated macro parameter list"))?;
    }
}

fn strip_text<'a>(tokens: &'a [Lexeme], expected: &str) -> Option<&'a [Lexeme]> {
    let (token, rest) = tokens.split_first()?;
    (token.text.as_ref() == expected).then_some(rest)
}

fn hide(hidden: &mut Vec<u32>, id: u32, span: Span) -> Result<(), Error> {
    if !hidden.contains(&id) {
        if hidden.len() >= MAX_HIDE_SET {
            return Err(invalid(span, "macro replacement nesting limit"));
        }
        hidden.push(id);
    }
    Ok(())
}

fn arguments(
    pending: &mut VecDeque<Lexeme>,
    arity: usize,
    span: Span,
) -> Result<(Vec<Vec<Lexeme>>, Lexeme), Error> {
    let mut args = vec![Vec::new()];
    let mut nested = 0usize;
    while let Some(token) = pending.pop_front() {
        match token.text.as_ref() {
            ")" if nested == 0 => {
                if arity == 0 && args.len() == 1 && args[0].is_empty() {
                    args.clear();
                }
                if args.len() != arity {
                    return Err(invalid(span, "wrong number of macro arguments"));
                }
                return Ok((args, token));
            },
            "," if nested == 0 => {
                args.push(Vec::new());
                continue;
            },
            "(" => nested += 1,
            ")" => nested -= 1,
            _ => {},
        }
        args.last_mut()
            .expect("argument list has an entry")
            .push(token);
    }
    Err(invalid(span, "unterminated macro invocation"))
}

fn take(pending: &mut VecDeque<Lexeme>, expected: &str) -> bool {
    if pending
        .front()
        .is_some_and(|token| token.text.as_ref() == expected)
    {
        pending.pop_front();
        true
    } else {
        false
    }
}

pub(super) fn one_name(tokens: &[Lexeme], span: Span) -> Result<&str, Error> {
    match tokens {
        [name] if identifier(&name.text) => Ok(&name.text),
        _ => Err(invalid(span, "expected one macro name")),
    }
}

fn predefined(name: &str, version: u32, line: u32, file: u32) -> Option<i64> {
    match name {
        "GL_ES" | "GL_FRAGMENT_PRECISION_HIGH" => Some(1),
        "__VERSION__" => Some(i64::from(version)),
        "__LINE__" => Some(i64::from(line)),
        "__FILE__" => Some(i64::from(file)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preprocess::source::{Input, LineControl};

    #[test]
    fn expanded_tokens_are_charged_before_they_join_the_pending_queue() {
        let source = Input::new("PAIR 1 2").unwrap();
        let lines = LineControl {
            physical: 1,
            logical: 1,
            file: 0,
        };
        let tokens = source.tokenize(0, &source.text, lines);
        let mut macros = Macros::new(ShaderExtensions::default());
        macros.define(&tokens, Span::new(0, 8), 256).unwrap();
        macros.tokens_left = 1;
        assert!(macros.expand(tokens[..1].to_vec(), 100, false).is_err());
    }
}
