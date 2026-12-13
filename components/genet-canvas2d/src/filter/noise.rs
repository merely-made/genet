// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Seeded gradient lattice and stitched octaves for feTurbulence.
//! https://www.w3.org/TR/filter-effects-1/#feTurbulenceElement

use super::{Noise, pixels::store};

struct Lattice {
    perm: [usize; 256],
    gradients: [[[f64; 2]; 256]; 4],
}

impl Lattice {
    fn new(seed: i32) -> Self {
        const M: i64 = 2_147_483_647;
        let mut state = i64::from(seed);
        state = if state <= 0 {
            1 - state % (M - 1)
        } else {
            state.min(M - 1)
        };
        let mut random = || {
            state = (16807 * state) % M;
            state as usize
        };
        let gradients = std::array::from_fn(|_| {
            std::array::from_fn(|_| {
                loop {
                    let [x, y] = std::array::from_fn(|_| (random() % 512) as f64 - 256.);
                    let norm = x.hypot(y);
                    if norm > 0. && norm <= 256. {
                        break [x / norm, y / norm];
                    }
                }
            })
        });
        let mut perm = std::array::from_fn(|i| i);
        for i in (1..256).rev() {
            perm.swap(i, random() % 256);
        }
        Self { perm, gradients }
    }

    fn sample(&self, p: [f64; 2], period: [f64; 2], channel: usize) -> f64 {
        let [x, y] = p.map(f64::fract);
        let index = |axis: usize, k: usize| {
            let mut v = p[axis].floor() + k as f64;
            if period[axis] > 0. {
                v %= period[axis];
            }
            (v % 256.) as usize
        };
        let dot = |i, j| {
            let h = self.perm[(self.perm[index(0, i)] + index(1, j)) & 255];
            let [a, b] = self.gradients[channel][h];
            a * (x - i as f64) + b * (y - j as f64)
        };
        let blend = |a: f64, b: f64, t: f64| a + (b - a) * t * t * (3. - 2. * t);
        blend(
            blend(dot(0, 0), dot(1, 0), x),
            blend(dot(0, 1), dot(1, 1), x),
            y,
        )
    }
}

impl Noise {
    pub(super) fn fill(self, pixels: &mut [u8], w: u32, h: u32) {
        let lattice = Lattice::new(self.seed);
        let mut frequency = self.frequency.map(f64::from);
        let mut period = [0.; 2];
        if self.stitch {
            for (i, extent) in [w, h].map(f64::from).into_iter().enumerate() {
                let cycles = frequency[i] * extent;
                if cycles > 0. {
                    period[i] = if cycles / cycles.floor() < cycles.ceil() / cycles {
                        cycles.floor()
                    } else {
                        cycles.ceil()
                    };
                    frequency[i] = period[i] / extent;
                }
            }
        }
        for (n, px) in pixels.chunks_exact_mut(4).enumerate() {
            let x = (n % w as usize) as f64 + 0.5;
            let y = (n / w as usize) as f64 + 0.5;
            let mut p = [x * frequency[0], y * frequency[1]];
            let mut size = period;
            let mut sum = [0.; 4];
            let mut weight = 1.;
            // Subsequent terms are below one f32 unit of precision.
            for _ in 0..self.octaves.min(f32::MANTISSA_DIGITS) {
                for (i, s) in sum.iter_mut().enumerate() {
                    let value = lattice.sample(p, size, i);
                    *s += weight * if self.fractal { value } else { value.abs() };
                }
                weight *= 0.5;
                p = p.map(|v| v * 2.);
                size = size.map(|v| v * 2.);
            }
            store(
                px,
                sum.map(|v| {
                    if self.fractal {
                        (v * 0.5 + 0.5) as f32
                    } else {
                        v as f32
                    }
                }),
            );
        }
    }
}
