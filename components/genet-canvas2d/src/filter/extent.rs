// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Work backwards from visible pixels through the live filter edges.
//! Geometry and regions remain in output coordinates until rasterization.
use super::Filter;
use super::svg::{Op, Svg, scale_units};
use crate::state::DrawingState;
use kurbo::{Rect, Vec2};
use netrender::vello_backends::surface::graph::Effect;

fn outset(r: Rect, [x, y]: [f32; 2]) -> Rect {
    r.inflate(f64::from(x.ceil()), f64::from(y.ceil()))
}
fn blur(r: Rect, sigma: [f32; 2]) -> Rect {
    outset(r, sigma.map(|x| 3. * x))
}
fn offset(r: Rect, [x, y]: [f32; 2]) -> Rect {
    (r - Vec2::new(x.into(), y.into())).expand()
}
fn input(r: Rect, effect: &Effect) -> Rect {
    match effect {
        Effect::Offset(v) => offset(r, *v),
        Effect::Blur(s) => blur(r, *s),
        Effect::DropShadow {
            offset: v, sigma, ..
        } => r.union(blur(offset(r, *v), *sigma)),
        Effect::Morphology { radius, .. } => outset(r, *radius),
        Effect::Displace { scale, .. } => outset(r, scale.map(|v| v.abs() / 2.)),
        Effect::Lighting(_) => r.inflate(1., 1.),
        Effect::Convolve(k) => Rect::new(
            r.x0 - k.target[0] as f64,
            r.y0 - k.target[1] as f64,
            r.x1 + k.size[0].saturating_sub(k.target[0].saturating_add(1)) as f64,
            r.y1 + k.size[1].saturating_sub(k.target[1].saturating_add(1)) as f64,
        ),
        _ => r,
    }
}
impl Svg {
    fn include(&self, output: Rect, size: [f32; 2]) -> Rect {
        let region = self.filter_rect(size);
        // Earlier results may be used by several branches. Accumulate their
        // requests before descending; unrelated and dead nodes cost nothing.
        let mut needs = vec![None; self.nodes.len() + 2];
        *needs.last_mut().unwrap() = Some(output);
        let mut extent = output;
        for (index, node) in self.nodes.iter().enumerate().rev() {
            let Some(request) = needs[index + 2] else {
                continue;
            };
            let r = request.intersect(region);
            if r.is_zero_area() {
                continue;
            }
            let mut require = |id: usize, area: Rect| {
                let area = if id < 2 { area } else { area.intersect(region) };
                if !area.is_zero_area() {
                    extent = extent.union(area);
                    needs[id] = Some(needs[id].map_or(area, |prev| prev.union(area)));
                }
            };
            let [a, b] = node.inputs;
            match &node.op {
                Op::Effect(Effect::Flood(_) | Effect::Noise(_))
                | Op::Bitmap(..)
                | Op::Fragment(..) => {},
                Op::Merge(list) => {
                    for &id in list {
                        require(id, r);
                    }
                },
                Op::Effect(Effect::Tile) => require(a, region),
                Op::Effect(op) => {
                    let mut op = op.clone();
                    if self.object {
                        scale_units(&mut op, size);
                    }
                    require(a, input(r, &op));
                    if matches!(
                        op,
                        Effect::Blend(_) | Effect::Composite(_) | Effect::Displace { .. }
                    ) {
                        require(b, r);
                    }
                },
            }
        }
        extent
    }
}
impl Filter {
    pub(crate) fn extent(&self, output: Rect, size: (u32, u32)) -> Rect {
        self.steps()
            .iter()
            .rev()
            .fold(output, |r, step| match step {
                Self::Svg(svg) => svg.include(r, [size.0 as f32, size.1 as f32]),
                _ => step.effect().map_or(r, |op| r.union(input(r, &op))),
            })
            .expand()
    }
}
pub(crate) fn before_shadow(state: &DrawingState, output: Rect) -> Rect {
    let s = state.shadow;
    if !s.is_drawn() {
        return output;
    }
    let moved = output - Vec2::new(s.offset_x, s.offset_y);
    output
        .union(moved.inflate(1.5 * s.blur, 1.5 * s.blur))
        .expand()
}
