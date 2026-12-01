// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! The legacy `clip` property (CSS Masking 1, section 6.1).

use std::{fmt, str::FromStr};

use super::super::{Interpolate, Length, ParseError, RelativeLengthEnvironment, ResolveViewport};

/// One edge of `clip: rect()`. `auto` names the box's own border edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClipEdge {
    Auto,
    Length(Length),
}

/// The bounded legacy `clip` value. In `rect()`, top and bottom are offsets
/// from the top border edge, and left and right are offsets from the left
/// border edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clip {
    Auto,
    Rect {
        top: ClipEdge,
        right: ClipEdge,
        bottom: ClipEdge,
        left: ClipEdge,
    },
}

impl Clip {
    pub const fn is_auto(&self) -> bool {
        matches!(self, Self::Auto)
    }

    /// The clip rectangle as `(left, top, right, bottom)` offsets from the
    /// top-left corner of a border box of the given size. The cascade has
    /// already resolved relative units. `auto` has no rectangle; an inverted
    /// rectangle collapses to an empty one.
    pub fn rect_px(&self, width: f32, height: f32) -> Option<(f32, f32, f32, f32)> {
        let Self::Rect {
            top,
            right,
            bottom,
            left,
        } = *self
        else {
            return None;
        };
        let px = |edge: ClipEdge, auto: f32| match edge {
            ClipEdge::Auto => auto,
            ClipEdge::Length(length) => length.unit.to_px(length.value, 16.0, 16.0),
        };
        let left = px(left, 0.0);
        let top = px(top, 0.0);
        Some((
            left,
            top,
            px(right, width).max(left),
            px(bottom, height).max(top),
        ))
    }
}

impl FromStr for ClipEdge {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if input.eq_ignore_ascii_case("auto") {
            Ok(Self::Auto)
        } else {
            input.parse().map(Self::Length)
        }
    }
}

impl FromStr for Clip {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        const EXPECTED: &str = "auto or rect() with four edges";
        let input = input.trim();
        if input.eq_ignore_ascii_case("auto") {
            return Ok(Self::Auto);
        }
        let open = input
            .find('(')
            .ok_or_else(|| ParseError::expected(EXPECTED))?;
        if !input[..open].eq_ignore_ascii_case("rect") || !input.ends_with(')') {
            return Err(ParseError::expected(EXPECTED));
        }
        // CSS 2.1 separates the edges with commas; user agents also accept
        // the older space-separated form. Parentheses keep math functions whole.
        let mut edges = Vec::with_capacity(4);
        let mut start = None;
        let mut depth = 0_u32;
        let arguments = &input[open + 1..input.len() - 1];
        for (index, ch) in arguments.char_indices() {
            let separator = depth == 0 && (ch == ',' || ch.is_ascii_whitespace());
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth = depth
                        .checked_sub(1)
                        .ok_or_else(|| ParseError::expected(EXPECTED))?
                },
                _ => {},
            }
            if separator {
                if let Some(from) = start.take() {
                    edges.push(arguments[from..index].parse::<ClipEdge>()?);
                }
            } else if start.is_none() {
                start = Some(index);
            }
        }
        if let Some(from) = start {
            edges.push(arguments[from..].parse::<ClipEdge>()?);
        }
        let [top, right, bottom, left] = edges.as_slice() else {
            return Err(ParseError::expected(EXPECTED));
        };
        Ok(Self::Rect {
            top: *top,
            right: *right,
            bottom: *bottom,
            left: *left,
        })
    }
}

impl fmt::Display for ClipEdge {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            // Computed `rect()` edges keep their unit at zero.
            Self::Length(length) => formatter.write_str(&length.to_css_with_unit()),
        }
    }
}

impl fmt::Display for Clip {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::Rect {
                top,
                right,
                bottom,
                left,
            } => write!(formatter, "rect({top}, {right}, {bottom}, {left})"),
        }
    }
}

impl ResolveViewport for Clip {
    const RESOLVES_RELATIVE: bool = true;

    fn resolve_relative_lengths(&self, environment: RelativeLengthEnvironment) -> Self {
        let resolve = |edge: ClipEdge| match edge {
            ClipEdge::Auto => ClipEdge::Auto,
            ClipEdge::Length(length) => ClipEdge::Length(length.resolve_relative(environment)),
        };
        match *self {
            Self::Auto => Self::Auto,
            Self::Rect {
                top,
                right,
                bottom,
                left,
            } => Self::Rect {
                top: resolve(top),
                right: resolve(right),
                bottom: resolve(bottom),
                left: resolve(left),
            },
        }
    }
}

impl Interpolate for Clip {}
