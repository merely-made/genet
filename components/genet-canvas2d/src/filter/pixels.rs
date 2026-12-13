// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Effects not exposed by the surface. Process only the isolated source;
//! neither the backing canvas nor the destination enters this calculation.

use super::{Filter, Kernel, Transfer};

fn straight(px: &[u8]) -> [f32; 4] {
    let a = f32::from(px[3]);
    if a == 0. {
        return [0.; 4];
    }
    [
        f32::from(px[0]) / a,
        f32::from(px[1]) / a,
        f32::from(px[2]) / a,
        a / 255.,
    ]
}

pub(super) fn store(px: &mut [u8], color: [f32; 4]) {
    let a = color[3].clamp(0., 1.) * 255.;
    px[3] = a.round() as u8;
    for i in 0..3 {
        px[i] = (color[i].clamp(0., 1.) * a).round() as u8;
    }
}

impl Transfer {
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

impl Kernel {
    fn edge_index(&self, v: i64, extent: usize) -> Option<usize> {
        let end = extent as i64;
        match self.edge {
            0 => Some(v.clamp(0, end - 1) as usize),
            1 => Some(v.rem_euclid(end) as usize),
            _ => (0..end).contains(&v).then_some(v as usize),
        }
    }

    fn convolve(&self, pixels: &mut [u8], width: usize, height: usize) {
        let src = pixels.to_vec();
        let [kw, kh] = self.size;
        for (pos, dst) in pixels.chunks_exact_mut(4).enumerate() {
            let mut sum = [0.; 4];
            let (x, y) = (
                (pos % width) as i64 - self.target[0] as i64,
                (pos / width) as i64 - self.target[1] as i64,
            );
            for j in 0..kh {
                let Some(row) = self.edge_index(y + j as i64, height) else {
                    continue;
                };
                for i in 0..kw {
                    let Some(col) = self.edge_index(x + i as i64, width) else {
                        continue;
                    };
                    let k = self.weights[self.weights.len() - 1 - (j * kw + i)];
                    let offset = (row * width + col) * 4;
                    let px = &src[offset..offset + 4];
                    if self.preserve_alpha {
                        let color = straight(px);
                        for c in 0..3 {
                            sum[c] += k * color[c];
                        }
                    } else {
                        for c in 0..4 {
                            sum[c] += k * (f32::from(px[c]) / 255.);
                        }
                    }
                }
            }
            if self.preserve_alpha {
                for v in &mut sum[..3] {
                    *v = *v / self.divisor + self.bias;
                }
                sum[3] = f32::from(dst[3]) / 255.;
                store(dst, sum);
            } else {
                let a = (sum[3] / self.divisor + self.bias).clamp(0., 1.);
                dst[3] = (a * 255.).round() as u8;
                for c in 0..3 {
                    let value = sum[c] / self.divisor + self.bias * a;
                    dst[c] = (value.max(0.).min(a) * 255.).round() as u8;
                }
            }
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

pub(crate) fn apply(effect: &Filter, pixels: &mut [u8], (w, h): (u32, u32)) {
    match effect {
        Filter::Matrix(m) => {
            for px in pixels.chunks_exact_mut(4) {
                let input = straight(px);
                let out = transform(m, input);
                store(px, out);
            }
        },
        Filter::Transfer(channels) => {
            for px in pixels.chunks_exact_mut(4) {
                let color = straight(px);
                store(px, std::array::from_fn(|i| channels[i].eval(color[i])));
            }
        },
        Filter::Convolve(kernel) => kernel.convolve(pixels, w as usize, h as usize),
        Filter::Noise(noise) => noise.fill(pixels, w, h),
        _ => unreachable!("native filters are lowered by the surface"),
    }
}
