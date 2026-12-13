// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Decode a finite, topologically ordered SVG snapshot. Validate every
//! reference, even in dead branches, before replacing the drawing state.
use super::{Filter, ImageSource, Reader};
use crate::filter::svg::{Node, Op, Region, Svg};
use netrender::vello_backends::surface::graph::*;

impl Reader<'_> {
    fn flag(&mut self) -> Option<bool> {
        match self.u()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
    fn region(&mut self, object: bool) -> Option<Region> {
        let mut lengths = [(0, 0.); 4];
        for pair in &mut lengths {
            *pair = (self.u()?, self.finite()?);
            if pair.0 > 3 {
                return None;
            }
        }
        Some(Region(object, lengths))
    }
    fn vals<const N: usize>(&mut self) -> Option<[f32; N]> {
        let mut v = [0.; N];
        for item in &mut v {
            *item = self.finite()?;
        }
        Some(v)
    }
    pub(super) fn svg(&mut self, images: &dyn ImageSource) -> Option<Filter> {
        let start = self.at - 1;
        let count = self.u()?;
        if count == 0 || count > (self.values.len() - self.at) / 12 {
            return None;
        }
        let units = self.flag()?;
        let object = self.flag()?;
        let region = self.region(units)?;
        let mut nodes = Vec::new();
        for i in 0..count {
            let inputs = [self.u()?, self.u()?];
            if inputs.iter().any(|&id| id >= i + 2) {
                return None;
            }
            let linear = self.flag()?;
            let region = self.region(object)?;
            let op = match self.u()? {
                15 => {
                    let len = self.u()?;
                    if len > self.values.len() - self.at {
                        return None;
                    }
                    let mut list = vec![];
                    for _ in 0..len {
                        let id = self.u()?;
                        if id >= i + 2 {
                            return None;
                        }
                        list.push(id);
                    }
                    Op::Merge(list)
                },
                21 => {
                    let image = images.image(self.u()? as u32)?;
                    let align = self.u()?;
                    if align > 9 {
                        return None;
                    }
                    Op::Bitmap(image, align, self.flag()?)
                },
                22 => Op::Fragment(images.image(self.u()? as u32)?, self.vals()?),
                tag => Op::Effect(self.svg_effect(tag)?),
            };
            nodes.push(Node {
                inputs,
                linear,
                region,
                op,
            });
        }
        Some(Filter::Svg(
            Svg {
                wire: self.values[start..self.at].into(),
                region,
                object,
                nodes,
            }
            .into(),
        ))
    }
    fn svg_effect(&mut self, tag: usize) -> Option<Effect> {
        Some(match tag {
            0..=9 => self.primitive(tag)?.effect()?,
            12 => Effect::Offset(self.vals()?),
            13 => {
                let mode = self.u()?;
                let k = self.vals()?;
                use Composite::*;
                Effect::Composite(*[Over, In, Out, Atop, Xor, Arithmetic(k), Lighter].get(mode)?)
            },
            14 => {
                use Blend::*;
                Effect::Blend(
                    *[
                        Normal, Multiply, Screen, Darken, Lighten, Overlay, ColorDodge, ColorBurn,
                        HardLight, SoftLight, Difference, Exclusion, Hue, Saturation, Color,
                        Luminosity,
                    ]
                    .get(self.u()?)?,
                )
            },
            16 => {
                let dilate = self.flag()?;
                let radius = self.vals()?;
                if radius.iter().any(|&n| n < 0.) {
                    return None;
                }
                Effect::Morphology { dilate, radius }
            },
            17 => {
                let scale = [self.finite()?; 2];
                let channels = [self.u()?, self.u()?];
                if channels.iter().any(|&n| n > 3) {
                    return None;
                }
                Effect::Displace { scale, channels }
            },
            18 => Effect::Tile,
            19 => {
                let specular = self.flag()?;
                let [scale, constant, exponent] = self.vals()?;
                let color = self.vals()?;
                if constant < 0.
                    || !(1. ..=128.).contains(&exponent)
                    || color.iter().any(|v| !(0. ..=1.).contains(v))
                {
                    return None;
                }
                let light = match self.u()? {
                    0 => Light::Distant(self.vals()?),
                    1 => Light::Point(self.vals()?),
                    2 => Light::Spot(self.vals()?),
                    _ => return None,
                };
                Effect::Lighting(Lighting {
                    specular,
                    scale,
                    constant,
                    exponent,
                    color,
                    light,
                })
            },
            20 => {
                let c = self.color()?;
                Effect::Flood([c.r, c.g, c.b, c.a])
            },
            _ => return None,
        })
    }
}
