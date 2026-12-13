// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Color-only fast path for operations that commute with geometric coverage.
use super::{Filter, Transfer};

trait Evaluate {
    fn eval(&self, x: f32) -> f32;
}
impl Evaluate for Transfer {
    fn eval(&self, x: f32) -> f32 {
        match self {
            Self::Identity => x,
            Self::Linear(m, b) => m * x + b,
            Self::Gamma(a, e, b) => a * x.powf(*e) + b,
            Self::Table { values, discrete } => {
                let n = values.len();
                if n == 0 {
                    return x;
                }
                if *discrete {
                    return values[((x * n as f32) as usize).min(n - 1)];
                }
                let at = x * (n - 1) as f32;
                let i = (at as usize).min(n - 1);
                let j = (i + 1).min(n - 1);
                values[i] + (values[j] - values[i]) * (at - i as f32)
            },
        }
    }
}

fn transform(m: &[f32; 20], input: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| {
        let row = &m[i * 5..i * 5 + 5];
        row[..4]
            .iter()
            .zip(input)
            .fold(row[4], |acc, (coef, v)| acc + coef * v)
            .clamp(0., 1.)
    })
}

impl Filter {
    /// If an effect commutes with multiplying by coverage, shade a solid
    /// once instead of rasterizing an entire surface for every path.
    pub(crate) fn solid(&self, mut ink: [f32; 4]) -> Option<[f32; 4]> {
        for step in self.steps() {
            ink = match step {
                Filter::Matrix(m)
                    if m[3] == 0.
                        && m[8] == 0.
                        && m[13] == 0.
                        && m[15..18] == [0.; 3]
                        && m[19] == 0.
                        && (0.0..=1.0).contains(&m[18]) =>
                {
                    transform(m, ink)
                },
                Filter::Transfer(channels) if matches!(channels[3], Transfer::Identity) => {
                    std::array::from_fn(|i| channels[i].eval(ink[i]).clamp(0., 1.))
                },
                _ => return None,
            }
        }
        Some(ink)
    }

    pub(crate) fn steps(&self) -> &[Self] {
        match self {
            Self::Chain(steps) => steps,
            _ => std::slice::from_ref(self),
        }
    }
}
