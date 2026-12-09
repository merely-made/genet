// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! `<grid-line>` (css-grid-2 §8.3): the value of the placement longhands.

use std::{fmt, str::FromStr};

use cssparser::{Parser, Token};

use super::{GridIdent, ParseError, TokenResult, custom_ident, invalid, parse_whole, write_ident};

/// One edge of a grid item's placement.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GridLine {
    Auto,
    /// A bare `<custom-ident>`: a named line or the edge of a named area.
    Ident(GridIdent),
    /// The `index`th line (non-zero; negative counts from the end), among
    /// lines called `name` when given.
    Line {
        index: i32,
        name: Option<GridIdent>,
    },
    /// A span of `count` (at least one) lines, of lines called `name` when
    /// given.
    Span {
        count: u32,
        name: Option<GridIdent>,
    },
}

impl GridLine {
    pub(crate) fn parse_tokens<'i>(input: &mut Parser<'i>) -> TokenResult<Self> {
        if input
            .try_parse(|input| input.expect_ident_matching("auto"))
            .is_ok()
        {
            return Ok(Self::Auto);
        }
        let mut span = false;
        let mut integer = None;
        let mut name = None;
        let mut components = 0;
        let mut span_at = 0;
        loop {
            if !span
                && input
                    .try_parse(|input| input.expect_ident_matching("span"))
                    .is_ok()
            {
                span = true;
                span_at = components;
                components += 1;
                continue;
            }
            if integer.is_none()
                && let Ok(value) = input.try_parse(parse_integer)
            {
                integer = Some(value);
                components += 1;
                continue;
            }
            if name.is_none()
                && let Ok(ident) = input.try_parse(|input| {
                    let ident = input.expect_ident()?.clone();
                    custom_ident(&ident, &["span", "auto"]).map_or_else(invalid, Ok)
                })
            {
                name = Some(ident);
                components += 1;
                continue;
            }
            break;
        }
        // `span` sits at either end: `2 span a` splits the
        // `<integer> || <custom-ident>` group it must stand beside.
        if span && span_at == 1 && components == 3 {
            return invalid();
        }
        match (span, integer, name) {
            (true, Some((count, math)), name) if count >= 1 || math => Ok(Self::Span {
                count: count.max(1) as u32,
                name,
            }),
            (true, None, Some(name)) => Ok(Self::Span {
                count: 1,
                name: Some(name),
            }),
            (false, Some((index, _)), name) if index != 0 => Ok(Self::Line { index, name }),
            (false, None, Some(name)) => Ok(Self::Ident(name)),
            _ => invalid(),
        }
    }
}

/// An `<integer [min,inf]>`: a literal below `min` is invalid, a math
/// function's result clamps to it (css-values-4 range checking).
pub(super) fn parse_integer_from<'i>(input: &mut Parser<'i>, min: i32) -> TokenResult<i32> {
    match parse_integer(input)? {
        (value, false) if value < min => invalid(),
        (value, _) => Ok(value.max(min)),
    }
}

/// An `<integer>` and whether it came from a math function, which resolves
/// to a number rounded to the nearest integer, halves up (css-values-4
/// section 10.9).
fn parse_integer<'i>(input: &mut Parser<'i>) -> TokenResult<(i32, bool)> {
    let start = input.position();
    match input.next()?.clone() {
        Token::Number {
            int_value: Some(value),
            ..
        } => Ok((value, false)),
        Token::Function(_) => {
            input.parse_nested_block(|block| {
                while block.next().is_ok() {}
                Ok::<_, cssparser::ParseError<()>>(())
            })?;
            let value = crate::values::calc::parse_number(input.slice_from(start).trim())
                .or_else(|_| invalid())?;
            Ok((
                (value + 0.5)
                    .floor()
                    .clamp(i32::MIN as f32, i32::MAX as f32) as i32,
                true,
            ))
        },
        _ => invalid(),
    }
}

impl FromStr for GridLine {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        parse_whole(input, "a grid line", Self::parse_tokens)
    }
}

impl fmt::Display for GridLine {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::Ident(name) => write_ident(formatter, name),
            Self::Line { index, name } => {
                index.fmt(formatter)?;
                if let Some(name) = name {
                    formatter.write_str(" ")?;
                    write_ident(formatter, name)?;
                }
                Ok(())
            },
            Self::Span { count, name } => {
                formatter.write_str("span")?;
                if *count != 1 || name.is_none() {
                    write!(formatter, " {count}")?;
                }
                if let Some(name) = name {
                    formatter.write_str(" ")?;
                    write_ident(formatter, name)?;
                }
                Ok(())
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_lines_serialize_in_canonical_order() {
        for (input, expected) in [
            ("AuTo", "auto"),
            ("+90 -a-", "90 -a-"),
            ("az 2", "2 az"),
            ("i 2 SpAn", "span 2 i"),
            ("span 1 i", "span i"),
            ("2 SpAn", "span 2"),
            ("-zπ", "-zπ"),
            ("\\31st", "\\31 st"),
            ("calc(1.1) -a-", "1 -a-"),
            ("span calc(-1)", "span 1"),
        ] {
            assert_eq!(
                input.parse::<GridLine>().expect(input).to_string(),
                expected
            );
        }
    }

    #[test]
    fn invalid_grid_lines_reject() {
        for input in [
            "'string'",
            "1.0",
            "1 2",
            "+-3",
            "0",
            "span",
            "sPaN",
            "\"1st\"",
            "1st",
            "auto 1",
            "1 auto",
            "span 0",
            "span -1",
            "initial a",
            "span auto",
            "a b",
            "2 span first",
            "first span 2",
        ] {
            assert!(input.parse::<GridLine>().is_err(), "{input}");
        }
    }
}
