use css_flow::LogicalAxis;

use super::item::{ItemBox, clamp};
use super::item_box::{add, resolve_size};
use super::lines::{LinePair, PerAxis};
use super::measure::Available;
use crate::block::BlockSizeValue;

#[derive(Clone, Copy, Debug)]
pub struct ContainerFrame {
    pub boxed: ItemBox,
    pub padding_basis: Option<f32>,
    pub parent: PerAxis<Option<f32>>,
    pub known: PerAxis<Option<f32>>,
    pub available: PerAxis<Available>,
    pub use_preferred_size: bool,
    pub limits: PerAxis<LinePair<Option<f32>>>,
    pub scrollbar: PerAxis<LinePair<f32>>,
    pub size_containment: PerAxis<bool>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Constants {
    pub border: PerAxis<LinePair<f32>>,
    pub padding_border: PerAxis<f32>,
    pub inset: PerAxis<LinePair<f32>>,
    pub scrollbar: PerAxis<LinePair<f32>>,
    pub min: PerAxis<Option<f32>>,
    pub max: PerAxis<Option<f32>>,
    pub resolved: PerAxis<Option<f32>>,
    pub outer: PerAxis<Option<f32>>,
    pub inner: PerAxis<Option<f32>>,
    pub inner_min: PerAxis<Option<f32>>,
    pub inner_max: PerAxis<Option<f32>>,
    pub available_grid: PerAxis<Available>,
}

impl Constants {
    pub(crate) fn inset_sum(&self, axis: LogicalAxis) -> f32 {
        let inset = self.inset.get(axis);
        inset.start + inset.end
    }

    pub(crate) fn fit(&self, axis: LogicalAxis, size: f32) -> f32 {
        clamp(size, self.min.copied(axis), self.max.copied(axis))
            .max(self.padding_border.copied(axis))
    }

    pub(crate) fn border_box(&self, axis: LogicalAxis, content: f32) -> f32 {
        let size = self
            .resolved
            .copied(axis)
            .unwrap_or(content + self.inset_sum(axis));
        clamp(size, self.min.copied(axis), self.max.copied(axis))
            .max(self.padding_border.copied(axis))
    }
}

fn map(size: PerAxis<Option<f32>>, f: impl Fn(LogicalAxis, f32) -> f32) -> PerAxis<Option<f32>> {
    PerAxis::new(
        size.inline.map(|value| f(LogicalAxis::Inline, value)),
        size.block.map(|value| f(LogicalAxis::Block, value)),
    )
}

pub(crate) fn constants(frame: &ContainerFrame) -> Constants {
    let boxed = &frame.boxed;
    let side = |axis: LogicalAxis| {
        let padding = boxed.padding.get(axis);
        let border = boxed.border.get(axis);
        let resolve =
            |length: crate::block::FlowLength| super::item::or_zero(length, frame.padding_basis);
        LinePair::new(
            resolve(padding.start) + border.start,
            resolve(padding.end) + border.end,
        )
    };
    let padding_border_sides = PerAxis::new(side(LogicalAxis::Inline), side(LogicalAxis::Block));
    let padding_border = PerAxis::new(
        padding_border_sides.inline.start + padding_border_sides.inline.end,
        padding_border_sides.block.start + padding_border_sides.block.end,
    );
    let adjustment = boxed.sizing_adjustment(frame.padding_basis);
    let border_box = |values: PerAxis<BlockSizeValue>| {
        let along = |axis: LogicalAxis| {
            let size = resolve_size(values.copied(axis), frame.parent.copied(axis));
            add(size, adjustment.copied(axis))
        };
        PerAxis::new(along(LogicalAxis::Inline), along(LogicalAxis::Block))
    };
    let mut min = border_box(boxed.min_size);
    let mut max = border_box(boxed.max_size);
    for axis in [LogicalAxis::Inline, LogicalAxis::Block] {
        let given = frame.limits.get(axis);
        for (limit, given) in [(&mut min, given.start), (&mut max, given.end)] {
            *limit.get_mut(axis) = given.or(limit.copied(axis));
        }
    }
    let preferred = if frame.use_preferred_size {
        border_box(boxed.size)
    } else {
        PerAxis::default()
    };
    let containment = PerAxis::new(
        frame
            .size_containment
            .inline
            .then_some(padding_border.inline),
        frame.size_containment.block.then_some(padding_border.block),
    );
    let resolved = PerAxis::new(
        frame
            .known
            .inline
            .or(preferred.inline)
            .or(containment.inline),
        frame.known.block.or(preferred.block).or(containment.block),
    );
    let inset = PerAxis::new(
        LinePair::new(
            padding_border_sides.inline.start + frame.scrollbar.inline.start,
            padding_border_sides.inline.end + frame.scrollbar.inline.end,
        ),
        LinePair::new(
            padding_border_sides.block.start + frame.scrollbar.block.start,
            padding_border_sides.block.end + frame.scrollbar.block.end,
        ),
    );
    let inset_sum = |axis: LogicalAxis| inset.get(axis).start + inset.get(axis).end;
    let fit = |axis: LogicalAxis, size: f32| {
        clamp(size, min.copied(axis), max.copied(axis)).max(padding_border.copied(axis))
    };
    let available_axis = |axis: LogicalAxis| {
        let available = match resolved.copied(axis) {
            Some(size) => Available::Definite(size),
            None => frame.available.copied(axis),
        };
        match available {
            Available::Definite(size) => Available::Definite(fit(axis, size) - inset_sum(axis)),
            other => other,
        }
    };
    let outer = map(resolved, fit);
    Constants {
        border: boxed.border,
        padding_border,
        inset,
        scrollbar: frame.scrollbar,
        min,
        max,
        resolved,
        outer,
        inner: map(outer, |axis, size| size - inset_sum(axis)),
        inner_min: map(min, |axis, size| size - inset_sum(axis)),
        inner_max: map(max, |axis, size| size - inset_sum(axis)),
        available_grid: PerAxis::new(
            available_axis(LogicalAxis::Inline),
            available_axis(LogicalAxis::Block),
        ),
    }
}
