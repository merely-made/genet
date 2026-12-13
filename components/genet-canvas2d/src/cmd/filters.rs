// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::{Filter, Reader};
use crate::filter::{Kernel, Noise, Transfer};

/// SET_FILTER payload shared by the CSS parser and CanvasFilter bindings.
pub fn encode_filter(filter: Filter) -> Vec<f64> {
    match filter {
        Filter::Svg(svg) => svg.wire.to_vec(),
        Filter::None => vec![0.0],
        Filter::Blur { x, y } => vec![1.0, x.into(), y.into()],
        Filter::DropShadow {
            dx,
            dy,
            deviation,
            color,
        } => vec![
            2.0,
            dx.into(),
            dy.into(),
            deviation[0].into(),
            deviation[1].into(),
            color.r.into(),
            color.g.into(),
            color.b.into(),
            color.a.into(),
        ],
        Filter::Matrix(m) => std::iter::once(3.)
            .chain(m.iter().copied().map(f64::from))
            .collect(),
        Filter::Chain(steps) => {
            let mut out = vec![10., steps.len() as f64];
            for step in steps.iter() {
                out.extend(encode_filter(step.clone()));
            }
            out
        },
        Filter::Transfer(transfer) => {
            let mut out = vec![7.];
            for channel in transfer.iter() {
                match channel {
                    Transfer::Identity => out.push(0.),
                    Transfer::Linear(m, b) => out.extend([3., (*m).into(), (*b).into()]),
                    Transfer::Gamma(a, e, b) => {
                        out.extend([4., (*a).into(), (*e).into(), (*b).into()])
                    },
                    Transfer::Table { values, discrete } => {
                        out.extend([if *discrete { 2. } else { 1. }, values.len() as f64]);
                        out.extend(values.iter().copied().map(f64::from));
                    },
                }
            }
            out
        },
        Filter::Noise(n) => vec![
            9.,
            n.frequency[0].into(),
            n.frequency[1].into(),
            n.octaves.into(),
            n.seed.into(),
            u8::from(n.fractal).into(),
            u8::from(n.stitch).into(),
        ],
        Filter::Convolve(k) => {
            let mut out = vec![
                8.,
                k.size[0] as f64,
                k.size[1] as f64,
                k.target[0] as f64,
                k.target[1] as f64,
                k.divisor.into(),
                k.bias.into(),
                k.edge as f64,
                u8::from(k.preserve_alpha).into(),
            ];
            out.extend(k.weights.iter().copied().map(f64::from));
            out
        },
    }
}

impl Reader<'_> {
    pub(super) fn filter(&mut self, images: &dyn super::ImageSource) -> Option<Filter> {
        let tag = self.u()?;
        if tag != 10 {
            return self.step(tag, images);
        }
        let count = self.u()?;
        if count > self.values.len() - self.at {
            return None;
        }
        let mut steps = Vec::new();
        for _ in 0..count {
            let tag = self.u()?;
            steps.push(self.step(tag, images)?);
        }
        Some(Filter::chain(steps))
    }

    fn step(&mut self, tag: usize, images: &dyn super::ImageSource) -> Option<Filter> {
        if tag == 11 {
            self.svg(images)
        } else {
            self.primitive(tag)
        }
    }

    pub(super) fn finite(&mut self) -> Option<f32> {
        let value = self.f()? as f32;
        value.is_finite().then_some(value)
    }

    fn numbers(&mut self, count: usize) -> Option<Vec<f32>> {
        if count > self.values.len() - self.at {
            return None;
        }
        (0..count).map(|_| self.finite()).collect()
    }

    fn transfer(&mut self) -> Option<Transfer> {
        match self.u()? {
            0 => Some(Transfer::Identity),
            tag @ (1 | 2) => {
                let n = self.u()?;
                Some(Transfer::Table {
                    values: self.numbers(n)?,
                    discrete: tag == 2,
                })
            },
            3 => Some(Transfer::Linear(self.finite()?, self.finite()?)),
            4 => Some(Transfer::Gamma(
                self.finite()?,
                self.finite()?,
                self.finite()?,
            )),
            _ => None,
        }
    }

    pub(super) fn primitive(&mut self, tag: usize) -> Option<Filter> {
        let mut number = || {
            let value = self.f()? as f32;
            value.is_finite().then_some(value)
        };
        match tag {
            0 => Some(Filter::None),
            1 => {
                let (x, y) = (number()?, number()?);
                (x >= 0.0 && y >= 0.0).then_some(Filter::Blur { x, y })
            },
            2 => {
                let (dx, dy) = (number()?, number()?);
                let deviation = [number()?, number()?];
                let color = self.color()?;
                deviation
                    .iter()
                    .all(|v| *v >= 0.0)
                    .then_some(Filter::DropShadow {
                        dx,
                        dy,
                        deviation,
                        color,
                    })
            },
            3 => Some(Filter::Matrix(std::sync::Arc::new(
                self.numbers(20)?.try_into().ok()?,
            ))),
            4 => Some(Filter::matrix("hue-rotate", self.finite()?)),
            5 => Some(Filter::matrix("saturate", self.finite()?)),
            6 => Some(Filter::matrix("luminanceToAlpha", 0.)),
            7 => Some(Filter::Transfer(
                [
                    self.transfer()?,
                    self.transfer()?,
                    self.transfer()?,
                    self.transfer()?,
                ]
                .into(),
            )),
            8 => {
                let size = [self.u()?, self.u()?];
                let target = [self.u()?, self.u()?];
                let divisor = self.finite()?;
                let bias = self.finite()?;
                let edge = self.u()?;
                let preserve_alpha = self.u()? != 0;
                let weights = self.numbers(size[0].checked_mul(size[1])?)?;
                if target[0] >= size[0] || target[1] >= size[1] || edge > 2 || divisor == 0. {
                    return None;
                }
                Some(Filter::Convolve(
                    Kernel {
                        size,
                        target,
                        weights,
                        divisor,
                        bias,
                        edge,
                        preserve_alpha,
                    }
                    .into(),
                ))
            },
            9 => {
                let frequency = [self.finite()?, self.finite()?];
                let octaves = self.finite()?;
                if octaves < 0. || frequency.iter().any(|&v| v < 0.) {
                    return None;
                }
                Some(Filter::Noise(Noise {
                    frequency,
                    octaves: octaves as u32,
                    seed: self.finite()? as i32,
                    fractal: self.u()? != 0,
                    stitch: self.u()? != 0,
                }))
            },
            _ => None,
        }
    }
}
