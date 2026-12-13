// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Resolved canvas filters. The JS state retains the original text or
//! CanvasFilter identity. Only the effective operation travels with draws.

use std::sync::Arc;

mod matrix;
mod noise;
mod pixels;
#[cfg(test)]
mod tests;
pub(crate) use pixels::apply;

use crate::color::Rgba;
use crate::font::{FontBase, length_px};
use cssparser::{Parser, Token};

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Filter {
    #[default]
    None,
    Matrix(Arc<[f32; 20]>),
    Transfer(Arc<[Transfer; 4]>),
    Convolve(Arc<Kernel>),
    Noise(Noise),
    Chain(Arc<[Filter]>),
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

#[derive(Debug, Clone, PartialEq)]
pub enum Transfer {
    Identity,
    Table { values: Vec<f32>, discrete: bool },
    Linear(f32, f32),
    Gamma(f32, f32, f32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Kernel {
    pub(crate) size: [usize; 2],
    pub(crate) target: [usize; 2],
    pub(crate) weights: Vec<f32>,
    pub(crate) divisor: f32,
    pub(crate) bias: f32,
    pub(crate) edge: usize,
    pub(crate) preserve_alpha: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Noise {
    pub(crate) frequency: [f32; 2],
    pub(crate) octaves: u32,
    pub(crate) seed: i32,
    pub(crate) fractal: bool,
    pub(crate) stitch: bool,
}

/// CSS syntax stays ordered until document references have resolved.
pub enum CssStep {
    Effect(Filter),
    Reference(String),
}

impl Filter {
    pub(crate) fn chain(mut effects: Vec<Self>) -> Self {
        effects.retain(|f| !matches!(f, Self::None));
        match effects.len() {
            0 => Self::None,
            1 => effects.pop().unwrap(),
            _ => Self::Chain(effects.into()),
        }
    }

    pub(crate) fn native(&self) -> bool {
        matches!(
            self,
            Self::None | Self::Blur { .. } | Self::DropShadow { .. }
        )
    }

    /// Invalid CSS leaves the old value intact. Validate even unsupported
    /// lists in full, but never render just a prefix of a filter graph.
    pub fn parse(text: &str, font: FontBase) -> Option<Self> {
        let mut effects = vec![];
        for step in Self::css_steps(text, font, None)? {
            match step {
                CssStep::Effect(effect) => effects.push(effect),
                CssStep::Reference(_) => return Some(Self::None),
            }
        }
        Some(Self::chain(effects))
    }

    /// The DOM binding resolves references. Offscreen workers without a
    /// document cannot resolve them; never apply a prefix of a broken list.
    pub fn css_steps(
        text: &str,
        font: FontBase,
        viewport: Option<[f32; 2]>,
    ) -> Option<Vec<CssStep>> {
        let mut input = Parser::new(text);
        if input.try_parse(|p| p.expect_ident_matching("none")).is_ok() {
            input.expect_exhausted().ok()?;
            return Some(vec![]);
        }
        if input.is_exhausted() {
            return None;
        }
        let mut result = Vec::new();
        while !input.is_exhausted() {
            let filter = if let Ok(url) = input.try_parse(Parser::expect_url) {
                CssStep::Reference(url.to_string())
            } else {
                let Token::Function(name) = input.next().ok()?.clone() else {
                    return None;
                };
                input
                    .parse_nested_block(|p| {
                        function(&name.to_ascii_lowercase(), p, font, viewport)
                            .map(CssStep::Effect)
                            .ok_or_else(|| p.new_error_for_next_token::<()>())
                    })
                    .ok()?
            };
            result.push(filter);
        }
        Some(result)
    }
}

fn function(
    name: &str,
    input: &mut Parser<'_>,
    font: FontBase,
    viewport: Option<[f32; 2]>,
) -> Option<Filter> {
    match name {
        "blur" => {
            let sigma = if input.is_exhausted() {
                0.0
            } else {
                length(input, font, viewport)?
            };
            (sigma >= 0.0).then_some(Filter::Blur { x: sigma, y: sigma })
        },
        "drop-shadow" => {
            let first = input.try_parse(|p| color(p).ok_or(())).ok();
            let dx = length(input, font, viewport)?;
            let dy = length(input, font, viewport)?;
            let deviation = input
                .try_parse(|p| length(p, font, viewport).ok_or(()))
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
            let degrees = if input.is_exhausted() {
                0.0
            } else {
                match input.next().ok()? {
                    Token::Number { value: 0.0, .. } => 0.0,
                    Token::Dimension { value, unit, .. } => {
                        match unit.to_ascii_lowercase().as_str() {
                            "deg" => *value,
                            "turn" => *value * 360.0,
                            "grad" => *value * 0.9,
                            "rad" => value.to_degrees(),
                            _ => return None,
                        }
                    },
                    _ => return None,
                }
            };
            degrees.is_finite().then(|| Filter::matrix(name, degrees))
        },
        "brightness" | "contrast" | "grayscale" | "invert" | "opacity" | "saturate" | "sepia" => {
            let value = if input.is_exhausted() {
                1.0
            } else {
                match input.next().ok()? {
                    Token::Number { value, .. }
                    | Token::Percentage {
                        unit_value: value, ..
                    } if value.is_finite() && *value >= 0.0 => *value,
                    _ => return None,
                }
            };
            Some(Filter::matrix(name, value))
        },
        _ => None,
    }
}

fn length(input: &mut Parser<'_>, font: FontBase, viewport: Option<[f32; 2]>) -> Option<f32> {
    use livery::values::LengthPercentage;
    input.skip_whitespace();
    let start = input.position();
    match input.next().ok()? {
        Token::Number { value: 0., .. } => return Some(0.),
        Token::Dimension { value, unit, .. } => {
            if let Some(px) = length_px(*value, unit, font) {
                let px = px as f32;
                return px.is_finite().then_some(px);
            }
        },
        Token::Function(_) => {
            input
                .parse_nested_block(|p| {
                    while p.next().is_ok() {}
                    Ok::<_, cssparser::ParseError<()>>(())
                })
                .ok()?;
        },
        _ => return None,
    }
    let mut len: LengthPercentage = input.slice_from(start).parse().ok()?;
    if len.has_percentage() {
        return None;
    }
    if let Some([w, h]) = viewport {
        len = len.resolve_viewport(w, h);
    }
    match len.resolve_font_relative(font.size as f32, font.root_size as f32) {
        LengthPercentage::Length(v) if !v.unit.is_relative() && v.value.is_finite() => {
            Some(v.value)
        },
        LengthPercentage::Zero => Some(0.),
        _ => None,
    }
}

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
