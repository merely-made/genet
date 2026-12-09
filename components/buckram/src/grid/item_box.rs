// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// Ported from Taffy's grid module (MIT, Copyright (c) 2018 Visly Inc.,
// Copyright (c) 2026 Taffy Authors); see LICENSE-TAFFY.
// SPDX-License-Identifier: MPL-2.0 AND MIT

//! A grid item's box model and the size arithmetic on it.

use css_flow::LogicalAxis;

use super::lines::{LinePair, PerAxis};
use crate::block::{BlockBoxSizing, BlockSizeValue, FlowLength, FlowLengthAuto};

/// An item's box model in the grid container's axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemBox {
    pub size: PerAxis<BlockSizeValue>,
    pub min_size: PerAxis<BlockSizeValue>,
    pub max_size: PerAxis<BlockSizeValue>,
    pub margin: PerAxis<LinePair<FlowLengthAuto>>,
    pub padding: PerAxis<LinePair<FlowLength>>,
    pub border: PerAxis<LinePair<f32>>,
    pub box_sizing: BlockBoxSizing,
    /// Inline size over block size.
    pub aspect_ratio: Option<f32>,
    pub replaced: bool,
    /// A replaced element whose content-based minimum may shrink (CSS
    /// Sizing 3 §5.2.2).
    pub compressible: bool,
    pub scroll_container: PerAxis<bool>,
}

impl Default for ItemBox {
    fn default() -> Self {
        let auto = PerAxis::new(BlockSizeValue::Auto, BlockSizeValue::Auto);
        Self {
            size: auto,
            min_size: auto,
            max_size: PerAxis::new(BlockSizeValue::None, BlockSizeValue::None),
            margin: PerAxis::new(
                LinePair::new(FlowLengthAuto::ZERO, FlowLengthAuto::ZERO),
                LinePair::new(FlowLengthAuto::ZERO, FlowLengthAuto::ZERO),
            ),
            padding: PerAxis::default(),
            border: PerAxis::default(),
            box_sizing: BlockBoxSizing::ContentBox,
            aspect_ratio: None,
            replaced: false,
            compressible: false,
            scroll_container: PerAxis::default(),
        }
    }
}

/// A length with its percentage against an optional basis; an indefinite
/// basis drops the percentage.
pub(crate) fn or_zero(length: FlowLength, basis: Option<f32>) -> f32 {
    length.px + basis.map_or(0.0, |basis| length.percentage * basis)
}

pub(crate) fn resolve_size(value: BlockSizeValue, basis: Option<f32>) -> Option<f32> {
    value.resolve_definite(basis)
}

pub(crate) fn is_sizing_keyword(value: BlockSizeValue) -> bool {
    matches!(
        value,
        BlockSizeValue::MinContent | BlockSizeValue::MaxContent | BlockSizeValue::FitContent(_)
    )
}

pub(crate) fn uses_percentage(value: BlockSizeValue) -> bool {
    matches!(value, BlockSizeValue::Length(length) | BlockSizeValue::FitContent(length) if length.percentage != 0.0)
}

/// Fill the missing axis from the other through the ratio.
pub(crate) fn apply_ratio(size: PerAxis<Option<f32>>, ratio: Option<f32>) -> PerAxis<Option<f32>> {
    match (ratio, size.inline, size.block) {
        (Some(ratio), Some(inline), None) => PerAxis::new(Some(inline), Some(inline / ratio)),
        (Some(ratio), None, Some(block)) => PerAxis::new(Some(block * ratio), Some(block)),
        _ => size,
    }
}

/// Clamp by optional limits; the minimum wins.
pub(crate) fn clamp(value: f32, min: Option<f32>, max: Option<f32>) -> f32 {
    let value = max.map_or(value, |max| value.min(max));
    min.map_or(value, |min| value.max(min))
}

pub(crate) fn add(value: Option<f32>, extra: f32) -> Option<f32> {
    value.map(|value| value + extra)
}

impl ItemBox {
    /// Padding plus border in each axis, percentages against `inline_basis`.
    pub(crate) fn padding_border(&self, inline_basis: Option<f32>) -> PerAxis<f32> {
        let sum = |axis: LogicalAxis| {
            let padding = self.padding.get(axis);
            let border = self.border.get(axis);
            or_zero(padding.start, inline_basis)
                + or_zero(padding.end, inline_basis)
                + border.start
                + border.end
        };
        PerAxis::new(sum(LogicalAxis::Inline), sum(LogicalAxis::Block))
    }

    /// What `box-sizing` adds to a specified size to reach the border box.
    pub(crate) fn sizing_adjustment(&self, inline_basis: Option<f32>) -> PerAxis<f32> {
        match self.box_sizing {
            BlockBoxSizing::ContentBox => self.padding_border(inline_basis),
            BlockBoxSizing::BorderBox => PerAxis::default(),
        }
    }

    /// Resolved border-box sizes for one of the size properties.
    pub(crate) fn border_box(
        &self,
        values: PerAxis<BlockSizeValue>,
        basis: PerAxis<Option<f32>>,
        adjustment: PerAxis<f32>,
    ) -> PerAxis<Option<f32>> {
        let resolved = apply_ratio(
            PerAxis::new(
                resolve_size(values.inline, basis.inline),
                resolve_size(values.block, basis.block),
            ),
            self.aspect_ratio,
        );
        PerAxis::new(
            add(resolved.inline, adjustment.inline),
            add(resolved.block, adjustment.block),
        )
    }

    /// Margins, `auto` as `None`, percentages against `inline_basis`.
    pub(crate) fn margins(
        &self,
        axis: LogicalAxis,
        inline_basis: Option<f32>,
    ) -> LinePair<Option<f32>> {
        self.margin.get(axis).map(|margin| match margin {
            FlowLengthAuto::Auto => None,
            FlowLengthAuto::Value(length) => Some(or_zero(length, inline_basis)),
        })
    }
}
