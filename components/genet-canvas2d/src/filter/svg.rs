// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Canvas filter regions use the output bitmap as the reference box. Keep
//! subregions separate from intermediate texture sizes (especially for tile).
use super::Filter;
use kurbo::Rect;
use netrender::vello_backends::surface::{SurfacePixmap, graph::*};
use std::sync::Arc;

#[derive(Debug)]
pub struct Svg {
    pub(crate) wire: Box<[f64]>,
    pub(crate) region: Region,
    pub(crate) object: bool,
    pub(crate) nodes: Vec<Node>,
}
impl PartialEq for Svg {
    fn eq(&self, other: &Self) -> bool {
        self.wire == other.wire
            && self
                .nodes
                .iter()
                .zip(&other.nodes)
                .all(|(a, b)| match (&a.op, &b.op) {
                    (Op::Bitmap(a, ..), Op::Bitmap(b, ..))
                    | (Op::Fragment(a, ..), Op::Fragment(b, ..)) => Arc::ptr_eq(a, b),
                    _ => true,
                })
    }
}
#[derive(Debug)]
pub(crate) struct Region(pub bool, pub [(usize, f32); 4]);
#[derive(Debug)]
pub(crate) struct Node {
    pub inputs: [usize; 2],
    pub linear: bool,
    pub region: Region,
    pub op: Op,
}
#[derive(Debug)]
pub(crate) enum Op {
    Effect(Effect),
    Merge(Vec<usize>),
    Bitmap(Arc<SurfacePixmap>, usize, bool),
    Fragment(Arc<SurfacePixmap>, [f32; 2]),
}
impl Region {
    fn resolve(&self, d: [f32; 4], size: [f32; 2]) -> [f32; 4] {
        std::array::from_fn(|i| {
            let (unit, x) = self.1[i];
            match unit {
                0 => d[i],
                2 => x * size[i % 2],
                1 if self.0 => x * size[i % 2],
                _ => x,
            }
        })
    }
}

fn clip([x, y, w, h]: [f32; 4], bounds: Bounds) -> Bounds {
    let edge = |v: f32, i: usize| ((v - 0.5).ceil() as u32).clamp(bounds[i], bounds[i + 2]);
    let a = edge(x, 0);
    let b = edge(y, 1);
    [a, b, edge(x + w, 0).max(a), edge(y + h, 1).max(b)]
}
fn dims(b: Bounds) -> [f32; 4] {
    [b[0], b[1], b[2] - b[0], b[3] - b[1]].map(|v| v as f32)
}
fn placement(image: &SurfacePixmap, [x, y, w, h]: [f32; 4], align: usize, slice: bool) -> [f32; 4] {
    if align == 0 {
        return [x, y, x + w, y + h];
    }
    let (a, b) = (f32::from(image.width()), f32::from(image.height()));
    let scale = if slice {
        (w / a).max(h / b)
    } else {
        (w / a).min(h / b)
    };
    let x = x + (w - a * scale) * ((align - 1) % 3) as f32 * 0.5;
    let y = y + (h - b * scale) * ((align - 1) / 3) as f32 * 0.5;
    [x, y, x + a * scale, y + b * scale]
}

impl Filter {
    pub(crate) fn effect(&self) -> Option<Effect> {
        Some(match self {
            Self::None => Effect::Copy,
            Self::Blur { x, y } => Effect::Blur([*x, *y]),
            Self::DropShadow {
                dx,
                dy,
                deviation,
                color: c,
            } => Effect::DropShadow {
                offset: [*dx, *dy],
                sigma: *deviation,
                color: [c.r, c.g, c.b, c.a],
            },
            Self::Matrix(m) => Effect::Matrix(m.clone()),
            Self::Transfer(t) => Effect::Transfer(t.clone()),
            Self::Noise(n) => Effect::Noise(*n),
            Self::Convolve(k) => Effect::Convolve(k.clone()),
            Self::Chain(_) | Self::Svg(_) => return None,
        })
    }
    pub(crate) fn surface_graph(&self, size: (u32, u32), extent: Rect) -> Option<FilterGraph> {
        if !extent.is_finite()
            || extent.is_zero_area()
            || extent.width() > f64::from(u16::MAX)
            || extent.height() > f64::from(u16::MAX)
            || extent.area() > crate::MAX_PIXELS as f64
        {
            return None;
        }
        let origin = [extent.x0 as i32, extent.y0 as i32];
        let mut g = FilterGraph::at(extent.width() as u32, extent.height() as u32, origin);
        self.append(&mut g, size.0, size.1, origin.map(|v| v as f32))?;
        Some(g)
    }
    pub(super) fn append(
        &self,
        g: &mut FilterGraph,
        w: u32,
        h: u32,
        origin: [f32; 2],
    ) -> Option<()> {
        for step in self.steps() {
            match step {
                Self::None => {},
                Self::Svg(s) => s.append(g, [w as f32, h as f32], origin)?,
                _ => {
                    g.push([g.output(); 2], g.bounds(0)?, false, step.effect()?)?;
                },
            }
        }
        Some(())
    }
}

impl Svg {
    pub(super) fn filter_rect(&self, size: [f32; 2]) -> Rect {
        let [w, h] = size;
        let [x, y, w, h] = self
            .region
            .resolve([-0.1 * w, -0.1 * h, 1.2 * w, 1.2 * h], size);
        Rect::new(x.into(), y.into(), (x + w).into(), (y + h).into())
    }
    fn append(&self, g: &mut FilterGraph, size: [f32; 2], origin: [f32; 2]) -> Option<()> {
        let f = self.filter_rect(size);
        let full = clip(
            [
                f.x0 as f32 - origin[0],
                f.y0 as f32 - origin[1],
                f.width() as f32,
                f.height() as f32,
            ],
            g.bounds(0)?,
        );
        let source = g.output();
        let alpha = g.push([source; 2], g.bounds(0)?, false, Effect::Alpha)?;
        let mut ids = vec![source, alpha];
        for n in &self.nodes {
            let [a, b] = n.inputs.map(|i| ids[i]);
            let bounds = |i: usize| {
                if i < 2 {
                    full
                } else {
                    g.bounds(ids[i]).unwrap()
                }
            };
            let inputs: &[usize] = match &n.op {
                Op::Merge(nodes) => nodes,
                Op::Effect(Effect::Blend(_) | Effect::Composite(_) | Effect::Displace { .. }) => {
                    &n.inputs
                },
                Op::Effect(Effect::Flood(_) | Effect::Noise(_) | Effect::Tile)
                | Op::Bitmap(..)
                | Op::Fragment(..) => &[],
                _ => &n.inputs[..1],
            };
            let union = inputs
                .iter()
                .copied()
                .map(bounds)
                .reduce(|p, q| {
                    [
                        p[0].min(q[0]),
                        p[1].min(q[1]),
                        p[2].max(q[2]),
                        p[3].max(q[3]),
                    ]
                })
                .unwrap_or(full);
            // The filter region is a logical rectangle, not its intersection
            // with the scratch surface. In particular feImage fits its content
            // before cropping, even when only part of the image is needed.
            let defaults = if inputs.is_empty() || inputs.iter().any(|&id| id < 2) {
                [f.x0, f.y0, f.width(), f.height()].map(|v| v as f32)
            } else {
                let mut rect = dims(union);
                rect[0] += origin[0];
                rect[1] += origin[1];
                rect
            };
            let mut rect = n.region.resolve(defaults, size);
            rect[0] -= origin[0];
            rect[1] -= origin[1];
            let region = clip(rect, full);
            let id = match &n.op {
                Op::Effect(op) => {
                    let mut op = op.clone();
                    if self.object {
                        scale_units(&mut op, size);
                    }
                    g.push([a, b], region, n.linear, op)?
                },
                Op::Merge(nodes) => {
                    let mut nodes = nodes.iter().map(|i| ids[*i]);
                    let first = nodes.next();
                    let mut id = match first {
                        None => g.push([0; 2], region, false, Effect::Flood([0.; 4]))?,
                        Some(i) => g.push([i; 2], region, false, Effect::Copy)?,
                    };
                    for top in nodes {
                        id = g.push(
                            [top, id],
                            region,
                            n.linear,
                            Effect::Composite(Composite::Over),
                        )?;
                    }
                    id
                },
                Op::Fragment(img, [x, y]) => g.bitmap(
                    img.clone(),
                    [
                        x - origin[0],
                        y - origin[1],
                        x + f32::from(img.width()) - origin[0],
                        y + f32::from(img.height()) - origin[1],
                    ],
                    region,
                )?,
                Op::Bitmap(img, align, slice) => {
                    if region[2] == region[0] || region[3] == region[1] {
                        g.push([0; 2], region, false, Effect::Flood([0.; 4]))?
                    } else {
                        g.bitmap(img.clone(), placement(img, rect, *align, *slice), region)?
                    }
                },
            };
            ids.push(id);
        }
        Some(())
    }
}
pub(super) fn scale_units(op: &mut Effect, [w, h]: [f32; 2]) {
    let scale = |v: &mut [f32; 2]| {
        v[0] *= w;
        v[1] *= h;
    };
    match op {
        Effect::Offset(v)
        | Effect::Blur(v)
        | Effect::Morphology { radius: v, .. }
        | Effect::Displace { scale: v, .. } => scale(v),
        Effect::DropShadow { offset, sigma, .. } => {
            scale(offset);
            scale(sigma);
        },
        Effect::Noise(n) => {
            n.frequency[0] /= w;
            n.frequency[1] /= h;
        },
        Effect::Lighting(l) => {
            let z = w.hypot(h) / std::f32::consts::SQRT_2;
            l.scale *= z;
            let point = |p: &mut [f32]| {
                p[0] *= w;
                p[1] *= h;
                p[2] *= z;
            };
            match &mut l.light {
                Light::Distant(_) => {},
                Light::Point(p) => point(p),
                Light::Spot(p) => {
                    point(p);
                    point(&mut p[3..]);
                },
            }
        },
        _ => {},
    }
}
