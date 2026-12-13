// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Resolved canvas filters. The JS state retains the original text or
//! CanvasFilter identity. Only the effective operation travels with draws.

use crate::color::Rgba;
use crate::font::{FontBase, length_px};
use cssparser::{Parser, Token};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Filter {
    #[default]
    None,
    Blur {
        x: f32,
        y: f32,
    },
    DropShadow {
        dx: f32,
        dy: f32,
        deviation: [f32; 2],
        color: Rgba,
    },
}

impl Filter {
    /// Invalid CSS leaves the old value intact. Validate even unsupported
    /// lists in full, but never render just a prefix of a filter graph.
    pub fn parse(text: &str, font: FontBase) -> Option<Self> {
        let mut input = Parser::new(text);
        if input.try_parse(|p| p.expect_ident_matching("none")).is_ok() {
            input.expect_exhausted().ok()?;
            return Some(Self::None);
        }
        let mut result = None;
        while !input.is_exhausted() {
            let filter = if input.try_parse(Parser::expect_url).is_ok() {
                Self::None
            } else {
                let Token::Function(name) = input.next().ok()?.clone() else {
                    return None;
                };
                input
                    .parse_nested_block(|p| {
                        function(&name.to_ascii_lowercase(), p, font)
                            .ok_or_else(|| p.new_error_for_next_token::<()>())
                    })
                    .ok()?
            };
            result = Some(if result.is_none() { filter } else { Self::None });
        }
        result
    }
}

fn function(name: &str, input: &mut Parser<'_>, font: FontBase) -> Option<Filter> {
    match name {
        "blur" => {
            let sigma = if input.is_exhausted() {
                0.0
            } else {
                length(input, font)?
            };
            (sigma >= 0.0).then_some(Filter::Blur { x: sigma, y: sigma })
        },
        "drop-shadow" => {
            let first = input.try_parse(|p| color(p).ok_or(())).ok();
            let dx = length(input, font)?;
            let dy = length(input, font)?;
            let deviation = input
                .try_parse(|p| length(p, font).ok_or(()))
                .unwrap_or(0.0);
            let color = if let Some(color) = first {
                color
            } else if input.is_exhausted() {
                Rgba::BLACK
            } else {
                color(input)?
            };
            (deviation >= 0.0).then_some(Filter::DropShadow {
                dx,
                dy,
                deviation: [deviation; 2],
                color,
            })
        },
        "hue-rotate" => {
            if !input.is_exhausted() {
                match input.next().ok()? {
                    Token::Number { value: 0.0, .. } => {},
                    Token::Dimension { value, unit, .. }
                        if value.is_finite()
                            && matches!(
                                &*unit.to_ascii_lowercase(),
                                "deg" | "grad" | "rad" | "turn"
                            ) => {},
                    _ => return None,
                }
            }
            Some(Filter::None)
        },
        "brightness" | "contrast" | "grayscale" | "invert" | "opacity" | "saturate" | "sepia" => {
            if !input.is_exhausted() {
                match input.next().ok()? {
                    Token::Number { value, .. }
                    | Token::Percentage {
                        unit_value: value, ..
                    } if value.is_finite() && *value >= 0.0 => {},
                    _ => return None,
                }
            }
            Some(Filter::None)
        },
        _ => None,
    }
}

fn length(input: &mut Parser<'_>, font: FontBase) -> Option<f32> {
    let px = match input.next().ok()? {
        Token::Number { value: 0.0, .. } => 0.0,
        Token::Dimension { value, unit, .. } => length_px(*value, unit, font)? as f32,
        _ => return None,
    };
    px.is_finite().then_some(px)
}

// Take one whole colour (including a possible nested function), keeping
// CSS colour syntax in Livery, just as for fillStyle and shadowColor.
fn color(input: &mut Parser<'_>) -> Option<Rgba> {
    input.skip_whitespace();
    let start = input.position();
    if matches!(input.next().ok()?, Token::Function(_)) {
        input
            .parse_nested_block(|p| {
                while p.next().is_ok() {}
                Ok::<_, cssparser::ParseError<()>>(())
            })
            .ok()?;
    }
    Rgba::parse(input.slice_from(start), Rgba::BLACK)
}
