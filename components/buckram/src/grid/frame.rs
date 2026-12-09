// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// Ported from Taffy's grid module (MIT, Copyright (c) 2018 Visly Inc.,
// Copyright (c) 2026 Taffy Authors); see LICENSE-TAFFY.
// SPDX-License-Identifier: MPL-2.0 AND MIT

//! The grid container's own box for one layout request, and the sizes
//! the algorithm derives from it (CSS Grid 2 §11.1 "available grid space").

use css_flow::LogicalAxis;

use super::item::{ItemBox, clamp};
use super::lines::{LinePair, PerAxis};
use super::measure::Available;

/// What the caller knows of the container, in its own axes.
#[derive(Clone, Copy, Debug)]
pub struct ContainerFrame {
    pub boxed: ItemBox,
    /// The containing block's inline size, for padding percentages.
    pub padding_basis: Option<f32>,
    /// The containing block, for size percentages.
    pub parent: PerAxis<Option<f32>>,
    /// Border-box sizes the caller has fixed.
    pub known: PerAxis<Option<f32>>,
    pub available: PerAxis<Available>,
    /// Whether the preferred size applies; off when the caller measures
    /// content size.
    pub use_preferred_size: bool,
    /// Space reserved for scrollbars on each side.
    pub scrollbar: PerAxis<LinePair<f32>>,
    pub size_containment: PerAxis<bool>,
}

/// The derived sizes; border-box unless named inner.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Constants {
    pub border: PerAxis<LinePair<f32>>,
    pub padding_border: PerAxis<f32>,
    /// Padding, border and scrollbar on each side.
    pub inset: PerAxis<LinePair<f32>>,
    pub scrollbar: PerAxis<LinePair<f32>>,
    pub min: PerAxis<Option<f32>>,
    pub max: PerAxis<Option<f32>>,
    /// Known or preferred size, before clamping.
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

    /// Clamp a border-box size by the min, max and padding-border floor.
    pub(crate) fn fit(&self, axis: LogicalAxis, size: f32) -> f32 {
        clamp(size, self.min.copied(axis), self.max.copied(axis))
            .max(self.padding_border.copied(axis))
    }

    /// The border-box size for content of `content` size.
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
    let min = boxed.border_box(boxed.min_size, frame.parent, adjustment);
    let max = boxed.border_box(boxed.max_size, frame.parent, adjustment);
    let preferred = if frame.use_preferred_size {
        boxed.border_box(boxed.size, frame.parent, adjustment)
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
