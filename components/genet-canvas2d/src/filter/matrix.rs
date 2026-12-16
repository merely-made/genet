// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::Filter;

impl Filter {
    /// Row-major 4 by 5 transforms on straight sRGB (Filter Effects 1).
    pub(crate) fn matrix(name: &str, amount: f32) -> Self {
        let mut m = [0.; 20];
        m[18] = 1.;
        let t = amount.clamp(0., 1.);
        let lum = [0.2126, 0.7152, 0.0722];
        match name {
            "luminanceToAlpha" => {
                m[18] = 0.;
                m[15..18].copy_from_slice(&lum);
            },
            "grayscale" | "saturate" | "sepia" | "hue-rotate" => {
                let mut base = [[0.213, 0.715, 0.072]; 3];
                let mut sin = 0.;
                let keep = match name {
                    "grayscale" => {
                        base = [lum; 3];
                        1. - t
                    },
                    "sepia" => {
                        base = [
                            [0.393, 0.769, 0.189],
                            [0.349, 0.686, 0.168],
                            [0.272, 0.534, 0.131],
                        ];
                        1. - t
                    },
                    "saturate" => amount,
                    _ => {
                        let (s, c) = amount.to_radians().sin_cos();
                        sin = s;
                        c
                    },
                };
                let rotation = [
                    [-0.213, -0.715, 0.928],
                    [0.143, 0.140, -0.283],
                    [-0.787, 0.715, 0.072],
                ];
                for i in 0..3 {
                    for j in 0..3 {
                        m[5 * i + j] = (1. - keep) * base[i][j] + sin * rotation[i][j];
                    }
                    m[6 * i] += keep;
                }
            },
            _ => {
                let (scale, offset) = match name {
                    "brightness" => (amount, 0.),
                    "contrast" => (amount, 0.5 * (1. - amount)),
                    "invert" => (1. - 2. * t, t),
                    "opacity" => {
                        m[18] = t;
                        (1., 0.)
                    },
                    _ => unreachable!(),
                };
                for i in 0..3 {
                    m[6 * i] = scale;
                    m[5 * i + 4] = offset;
                }
            },
        }
        Self::Matrix(m.into())
    }
}
