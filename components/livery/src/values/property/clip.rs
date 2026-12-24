use std::{fmt, str::FromStr};

use super::super::{
    Interpolate, Length, ParseError, RelativeLengthEnvironment, ResolveViewport,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClipEdge {
    Auto,
    Length(Length),
}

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
            Self::Length(length) => formatter.write_str(&length.to_string()),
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

impl Interpolate for ClipEdge {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        match (self, to) {
            (Self::Auto, Self::Auto) => Some(Self::Auto),
            (Self::Length(from), Self::Length(to)) => from.between(to, progress).map(Self::Length),
            _ => None,
        }
    }
}

impl Interpolate for Clip {
    fn between(&self, to: &Self, progress: f64) -> Option<Self> {
        let edges = |clip: &Self| match *clip {
            Self::Auto => None,
            Self::Rect {
                top,
                right,
                bottom,
                left,
            } => Some([top, right, bottom, left]),
        };
        let (from, to) = edges(self).zip(edges(to))?;
        let edge = |index: usize| from[index].between(&to[index], progress);
        Some(Self::Rect {
            top: edge(0)?,
            right: edge(1)?,
            bottom: edge(2)?,
            left: edge(3)?,
        })
    }
}
