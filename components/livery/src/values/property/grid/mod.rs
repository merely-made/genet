// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! CSS Grid values (css-grid-2 §7, §8): track lists with line names,
//! repetitions and subgrid, implicit track sizes, template areas, and grid
//! lines. Parsing runs on `cssparser` tokens so escapes, signs and case
//! follow CSS Syntax; serialization is the specified form, empty line-name
//! lists dropped. Computed and resolved forms are the consumers' business.

use std::fmt;

use cssparser::{Parser, Token};

use super::{LengthPercentage, ParseError};

mod areas;
mod line;
mod shorthand;
mod track;

pub use areas::{GridAreas, GridTemplateAreas, NamedArea};
pub use line::GridLine;
pub use shorthand::{
    GridParts, GridTemplateParts, computed_grid_shorthand, parse_placement, serialize_placement,
};
pub use track::{
    GridAutoTracks, GridTemplate, LineNameListEntry, RepeatCount, TrackBreadth, TrackListEntry,
    TrackSize,
};

/// A line name or area name: a `<custom-ident>` as authored, unescaped.
pub type GridIdent = Box<str>;

pub(super) type TokenResult<T> = Result<T, cssparser::ParseError<()>>;

pub(super) fn invalid<T>() -> TokenResult<T> {
    Err(cssparser::ParseError::custom(()))
}

/// Run a whole-value parser over `input`, requiring it to consume every token.
pub(super) fn parse_whole<T>(
    input: &str,
    expected: &'static str,
    parse: impl for<'i> FnOnce(&mut Parser<'i>) -> TokenResult<T>,
) -> Result<T, ParseError> {
    let mut parser = Parser::new(input);
    parser
        .parse_entirely(parse)
        .map_err(|_| ParseError::expected(expected))
}

const CSS_WIDE: [&str; 6] = [
    "initial",
    "inherit",
    "unset",
    "default",
    "revert",
    "revert-layer",
];

/// A `<custom-ident>` other than the CSS-wide keywords and `excluded`.
pub(super) fn custom_ident(name: &str, excluded: &[&str]) -> Option<GridIdent> {
    let reserved = CSS_WIDE
        .iter()
        .chain(excluded)
        .any(|keyword| name.eq_ignore_ascii_case(keyword));
    (!reserved).then(|| name.into())
}

pub(super) fn write_ident(formatter: &mut fmt::Formatter<'_>, name: &str) -> fmt::Result {
    cssparser::serialize_identifier(name, formatter)
}

/// Consume one component value and parse its source text as a
/// `<length-percentage>`, calc and math functions included.
pub(super) fn length_percentage<'i>(input: &mut Parser<'i>) -> TokenResult<LengthPercentage> {
    let start = input.position();
    let token = input.next()?.clone();
    match token {
        Token::Function(_) => input.parse_nested_block(|block| {
            while block.next().is_ok() {}
            Ok(())
        })?,
        Token::Dimension { .. } | Token::Percentage { .. } | Token::Number { .. } => {},
        _ => return invalid(),
    }
    input
        .slice_from(start)
        .trim()
        .parse::<LengthPercentage>()
        .or_else(|_| invalid())
}

/// Whether a parsed `<length-percentage>` is a plain negative value, which
/// track sizes reject at parse time (math functions clamp later instead).
pub(super) fn is_negative(value: LengthPercentage) -> bool {
    match value {
        LengthPercentage::Length(length) => length.value < 0.0,
        LengthPercentage::Percentage(percentage) => percentage < 0.0,
        _ => false,
    }
}
