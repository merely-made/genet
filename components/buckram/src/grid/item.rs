// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// Ported from Taffy's grid module (MIT, Copyright (c) 2018 Visly Inc.,
// Copyright (c) 2026 Taffy Authors); see LICENSE-TAFFY.
// SPDX-License-Identifier: MPL-2.0 AND MIT

//! A placed grid item and its size contributions (CSS Grid 2 §6.6, §11.5).

use std::ops::Range;

use css_flow::LogicalAxis;

use super::input::{SelfAlignment, SelfPosition};
pub use super::item_box::ItemBox;
use super::item_box::{add, resolve_size, uses_percentage};
pub(crate) use super::item_box::{apply_ratio, clamp, is_sizing_keyword, or_zero};
use super::lines::{LinePair, OriginZeroLine, PerAxis, other_axis};
use super::measure::{Available, ItemMeasure, SizeQuery};
use super::tracks::{Calc, GridTrack};
use crate::block::{BlockSizeValue, FlowLengthAuto};

/// A grid item from placement through final layout.
#[derive(Clone, Debug)]
pub(crate) struct GridItem {
    /// Index into the caller's item list.
    pub index: usize,
    pub lines: PerAxis<LinePair<OriginZeroLine>>,
    /// Track-vector indices of the bounding lines.
    pub line_indices: PerAxis<LinePair<usize>>,
    pub boxed: ItemBox,
    /// Self-alignment with `auto` resolved through the container.
    pub alignment: PerAxis<SelfAlignment>,
    pub baseline: Option<f32>,
    /// Extra block-start margin that aligns this item's baseline.
    pub baseline_shim: f32,
    pub crosses_flexible: PerAxis<bool>,
    pub crosses_intrinsic: PerAxis<bool>,
    pub area_cache: Option<PerAxis<Option<f32>>>,
    known_cache: Option<(PerAxis<Option<f32>>, PerAxis<Option<f32>>)>,
    pub min_content_cache: PerAxis<Option<f32>>,
    pub max_content_cache: PerAxis<Option<f32>>,
    pub minimum_cache: PerAxis<Option<f32>>,
    /// Final block offset and size, for the container's baseline.
    pub block_offset: f32,
    pub block_size: f32,
}

impl GridItem {
    pub(crate) fn new(
        index: usize,
        lines: PerAxis<LinePair<OriginZeroLine>>,
        boxed: ItemBox,
        alignment: PerAxis<SelfAlignment>,
    ) -> Self {
        Self {
            index,
            lines,
            line_indices: PerAxis::default(),
            boxed,
            alignment,
            baseline: None,
            baseline_shim: 0.0,
            crosses_flexible: PerAxis::default(),
            crosses_intrinsic: PerAxis::default(),
            area_cache: None,
            known_cache: None,
            min_content_cache: PerAxis::default(),
            max_content_cache: PerAxis::default(),
            minimum_cache: PerAxis::default(),
            block_offset: 0.0,
            block_size: 0.0,
        }
    }

    pub(crate) fn span(&self, axis: LogicalAxis) -> u16 {
        self.lines.get(axis).span()
    }

    /// The tracks and inner gutters spanned, without the bounding lines.
    pub(crate) fn track_range(&self, axis: LogicalAxis) -> Range<usize> {
        let lines = self.line_indices.get(axis);
        lines.start + 1..lines.end
    }

    pub(crate) fn spans_track_matching(
        &self,
        axis: LogicalAxis,
        tracks: &[GridTrack],
        predicate: impl Fn(&GridTrack) -> bool,
    ) -> bool {
        tracks[self.track_range(axis)].iter().any(predicate)
    }

    pub(crate) fn has_auto_block_margin(&self) -> bool {
        let margin = self.boxed.margin.block;
        matches!(margin.start, FlowLengthAuto::Auto) || matches!(margin.end, FlowLengthAuto::Auto)
    }

    /// A percentage block size inside tracks that size from content.
    fn has_cyclic_block_size(&self) -> bool {
        uses_percentage(self.boxed.size.block)
            && (self.crosses_intrinsic.block || self.crosses_flexible.block)
    }

    pub(crate) fn participates_in_baseline_alignment(&self) -> bool {
        self.alignment.block.position == SelfPosition::Baseline
            && !self.has_auto_block_margin()
            && !self.has_cyclic_block_size()
    }

    fn is_stretched(&self, axis: LogicalAxis) -> bool {
        match self.alignment.get(axis).position {
            SelfPosition::Stretch => true,
            SelfPosition::Normal => !self.boxed.replaced,
            _ => false,
        }
    }

    /// The sum of the item's fixed and `fit-content()` max functions over
    /// the spanned tracks, when every one has one.
    pub(crate) fn spanned_track_limit(
        &self,
        axis: LogicalAxis,
        tracks: &[GridTrack],
        basis: Option<f32>,
        calc: Calc<'_>,
    ) -> Option<f32> {
        tracks[self.track_range(axis)]
            .iter()
            .map(|track| track.max.definite_limit(basis, calc))
            .sum()
    }

    /// As [`Self::spanned_track_limit`], without `fit-content()` arguments.
    pub(crate) fn spanned_fixed_track_limit(
        &self,
        axis: LogicalAxis,
        tracks: &[GridTrack],
        basis: Option<f32>,
        calc: Calc<'_>,
    ) -> Option<f32> {
        tracks[self.track_range(axis)]
            .iter()
            .map(|track| track.max.definite(basis, calc))
            .sum()
    }

    /// Margin sums for contributions: inline percentages are zero, block
    /// percentages resolve against the area's inline size; the baseline
    /// shim joins the block-start margin.
    pub(crate) fn margin_sums(&self, inline_basis: Option<f32>) -> PerAxis<f32> {
        let sum = |axis: LogicalAxis, basis: Option<f32>| {
            let margins = self.boxed.margins(axis, basis);
            margins.start.unwrap_or(0.0) + margins.end.unwrap_or(0.0)
        };
        PerAxis::new(
            sum(LogicalAxis::Inline, Some(0.0)),
            sum(LogicalAxis::Block, inline_basis) + self.baseline_shim,
        )
    }

    /// The border-box min and max sizes, the min no less than padding
    /// and border.
    fn limits(&self, area: PerAxis<Option<f32>>) -> [PerAxis<Option<f32>>; 2] {
        let boxed = &self.boxed;
        let pb = boxed.padding_border(area.inline);
        let adjustment = boxed.sizing_adjustment(area.inline);
        let min = boxed.border_box(boxed.min_size, area, adjustment);
        let min = PerAxis::new(
            Some(min.inline.unwrap_or(pb.inline).max(pb.inline)),
            Some(min.block.unwrap_or(pb.block).max(pb.block)),
        );
        [min, boxed.border_box(boxed.max_size, area, adjustment)]
    }

    /// Sizes fixed before measuring: definite sizes, and stretch.
    fn known_sizes(&self, area: PerAxis<Option<f32>>) -> PerAxis<Option<f32>> {
        let boxed = &self.boxed;
        let margins = self.margin_sums(area.inline);
        let adjustment = boxed.sizing_adjustment(area.inline);
        let inherent = boxed.border_box(boxed.size, area, adjustment);
        let [min, max] = self.limits(area);
        let room = |axis: LogicalAxis| {
            area.copied(axis)
                .map(|size| (size - margins.copied(axis)).max(0.0))
        };
        let stretch = |axis: LogicalAxis| {
            let size = boxed.size.copied(axis);
            let margin = boxed.margin.get(axis);
            (!is_sizing_keyword(size)
                && !matches!(margin.start, FlowLengthAuto::Auto)
                && !matches!(margin.end, FlowLengthAuto::Auto)
                && self.is_stretched(axis))
            .then(|| room(axis))
            .flatten()
        };
        let inline = inherent.inline.or_else(|| stretch(LogicalAxis::Inline));
        let size = apply_ratio(PerAxis::new(inline, inherent.block), boxed.aspect_ratio);
        let block = size.block.or_else(|| stretch(LogicalAxis::Block));
        let size = apply_ratio(PerAxis::new(size.inline, block), boxed.aspect_ratio);
        PerAxis::new(
            size.inline.map(|size| clamp(size, min.inline, max.inline)),
            size.block.map(|size| clamp(size, min.block, max.block)),
        )
    }

    fn known_sizes_cached(&mut self, area: PerAxis<Option<f32>>) -> PerAxis<Option<f32>> {
        if let Some((cached_area, known)) = self.known_cache
            && cached_area == area
        {
            return known;
        }
        let known = self.known_sizes(area);
        self.known_cache = Some((area, known));
        known
    }

    pub(crate) fn forget_known_sizes(&mut self) {
        self.known_cache = None;
    }

    /// The grid area in both axes: the sized axis only where every spanned
    /// track is fixed, the other from `estimate`.
    pub(crate) fn area_size(
        &self,
        axis: LogicalAxis,
        axis_tracks: &[GridTrack],
        other_tracks: &[GridTrack],
        inner: PerAxis<Option<f32>>,
        estimate: impl Fn(&GridTrack, Option<f32>) -> Option<f32>,
        calc: Calc<'_>,
    ) -> PerAxis<Option<f32>> {
        let basis = inner.copied(axis);
        let sized = axis_tracks[self.track_range(axis)]
            .iter()
            .map(|track| {
                let min = track.min.definite(basis, calc)?;
                let max = track.max.definite(basis, calc)?;
                (min == max).then_some(track.base_size)
            })
            .sum();
        let other = other_axis(axis);
        let other_basis = inner.copied(other);
        let estimated = other_tracks[self.track_range(other)]
            .iter()
            .map(|track| {
                estimate(track, other_basis).map(|size| size + track.content_alignment_adjustment)
            })
            .sum();
        let mut area = PerAxis::default();
        *area.get_mut(axis) = sized;
        *area.get_mut(other) = estimated;
        area
    }

    /// The space offered to the item's margin box, less its margins.
    fn available_less_margins(
        &self,
        area: PerAxis<Option<f32>>,
        available: PerAxis<Option<f32>>,
    ) -> PerAxis<Option<f32>> {
        if available.inline.is_none() && available.block.is_none() {
            return available;
        }
        let sum = |axis: LogicalAxis| {
            let margins = self.boxed.margins(axis, area.inline);
            margins.start.unwrap_or(0.0) + margins.end.unwrap_or(0.0)
        };
        PerAxis::new(
            available
                .inline
                .map(|size| (size - sum(LogicalAxis::Inline)).max(0.0)),
            available
                .block
                .map(|size| (size - sum(LogicalAxis::Block) - self.baseline_shim).max(0.0)),
        )
    }

    /// Replace the offered space where the item's size is a sizing keyword.
    fn keyword_available(
        &self,
        area: PerAxis<Option<f32>>,
        mut available: PerAxis<Available>,
    ) -> PerAxis<Available> {
        for axis in [LogicalAxis::Inline, LogicalAxis::Block] {
            let space = match self.boxed.size.copied(axis) {
                BlockSizeValue::MinContent => Some(Available::MinContent),
                BlockSizeValue::MaxContent => Some(Available::MaxContent),
                BlockSizeValue::FitContent(limit) if limit.percentage == 0.0 => {
                    Some(Available::Definite(limit.px))
                },
                BlockSizeValue::FitContent(limit) => area
                    .copied(axis)
                    .map(|basis| Available::Definite(limit.resolve(basis))),
                _ => None,
            };
            if let Some(space) = space {
                *available.get_mut(axis) = space;
            }
        }
        available
    }

    fn contribution(
        &mut self,
        measure: &mut impl ItemMeasure,
        axis: LogicalAxis,
        area: PerAxis<Option<f32>>,
        available: PerAxis<Option<f32>>,
        indefinite: Available,
    ) -> f32 {
        let mut known = self.known_sizes_cached(area);
        if let Some(size) = known.copied(axis) {
            return size;
        }
        let offered = self.available_less_margins(area, available);
        let offered = PerAxis::new(
            offered.inline.map_or(indefinite, Available::Definite),
            offered.block.map_or(indefinite, Available::Definite),
        );
        let available = self.keyword_available(area, offered);
        // A keyword inline size is used, so clamped, before the block size
        // is measured at it.
        if axis == LogicalAxis::Block
            && known.inline.is_none()
            && is_sizing_keyword(self.boxed.size.inline)
        {
            let query = SizeQuery {
                known,
                basis: area,
                available,
                content_sized: PerAxis::default(),
            };
            let inline = measure.measure(self.index, LogicalAxis::Inline, query);
            let [min, max] = self.limits(area);
            known.inline = Some(clamp(inline, min.inline, max.inline));
        }
        let query = SizeQuery {
            known,
            basis: area,
            available,
            content_sized: PerAxis::default(),
        };
        measure.measure(self.index, axis, query)
    }

    pub(crate) fn min_content(
        &mut self,
        measure: &mut impl ItemMeasure,
        axis: LogicalAxis,
        area: PerAxis<Option<f32>>,
        available: PerAxis<Option<f32>>,
    ) -> f32 {
        self.contribution(measure, axis, area, available, Available::MinContent)
    }

    pub(crate) fn min_content_cached(
        &mut self,
        measure: &mut impl ItemMeasure,
        axis: LogicalAxis,
        area: PerAxis<Option<f32>>,
        available: PerAxis<Option<f32>>,
    ) -> f32 {
        if let Some(size) = self.min_content_cache.copied(axis) {
            return size;
        }
        let size = self.min_content(measure, axis, area, available);
        *self.min_content_cache.get_mut(axis) = Some(size);
        size
    }

    pub(crate) fn max_content_cached(
        &mut self,
        measure: &mut impl ItemMeasure,
        axis: LogicalAxis,
        area: PerAxis<Option<f32>>,
        available: PerAxis<Option<f32>>,
    ) -> f32 {
        if let Some(size) = self.max_content_cache.copied(axis) {
            return size;
        }
        let size = self.contribution(measure, axis, area, available, Available::MaxContent);
        *self.max_content_cache.get_mut(axis) = Some(size);
        size
    }

    /// The smallest outer size the item can take (§6.6): its preferred size
    /// if it has one, else its minimum size, else the automatic minimum.
    pub(crate) fn minimum_cached(
        &mut self,
        measure: &mut impl ItemMeasure,
        axis: LogicalAxis,
        tracks: &[GridTrack],
        area: PerAxis<Option<f32>>,
        inner: PerAxis<Option<f32>>,
    ) -> f32 {
        if let Some(size) = self.minimum_cache.copied(axis) {
            return size;
        }
        let size = self.minimum(measure, axis, tracks, area, inner);
        *self.minimum_cache.get_mut(axis) = Some(size);
        size
    }

    fn minimum(
        &mut self,
        measure: &mut impl ItemMeasure,
        axis: LogicalAxis,
        tracks: &[GridTrack],
        area: PerAxis<Option<f32>>,
        inner: PerAxis<Option<f32>>,
    ) -> f32 {
        let boxed = self.boxed;
        let pb = boxed.padding_border(area.inline);
        let adjustment = boxed.sizing_adjustment(area.inline);
        if let Some(size) = boxed.border_box(boxed.size, area, adjustment).copied(axis) {
            let min = boxed.min_size.copied(axis);
            let max = boxed.max_size.copied(axis);
            if matches!(min, BlockSizeValue::Auto) && matches!(max, BlockSizeValue::None) {
                return size;
            }
            // An indefinite percentage maximum on a replaced element
            // resolves against zero.
            let basis = area.copied(axis);
            let max_basis = if boxed.replaced {
                basis.or(Some(0.0))
            } else {
                basis
            };
            let extra = adjustment.copied(axis);
            return clamp(
                size,
                add(resolve_size(min, basis), extra),
                add(resolve_size(max, max_basis), extra),
            );
        }
        if is_sizing_keyword(boxed.size.copied(axis)) {
            return self.min_content_cached(measure, axis, area, area);
        }
        let zeroed = PerAxis::new(
            Some(area.inline.unwrap_or(0.0)),
            Some(area.block.unwrap_or(0.0)),
        );
        if let Some(size) = boxed
            .border_box(boxed.min_size, zeroed, adjustment)
            .copied(axis)
        {
            return size;
        }
        if boxed.scroll_container.copied(axis) {
            return 0.0;
        }
        // The automatic minimum is content-based only for an item spanning
        // an `auto`-minimum track, and no flexible track if it spans several.
        let basis = inner.copied(axis);
        let spanned = &tracks[self.track_range(axis)];
        let spans_auto = spanned.iter().any(|track| track.min.behaves_as_auto(basis));
        let content_based =
            spans_auto && (spanned.len() == 1 || !spanned.iter().any(GridTrack::is_flexible));
        if !content_based {
            return 0.0;
        }
        let mut size = self.min_content_cached(measure, axis, area, area);
        if boxed.compressible {
            let zero = Some(0.0);
            if let Some(cap) = resolve_size(boxed.size.copied(axis), zero) {
                size = size.min(cap);
            }
            if let Some(cap) = resolve_size(boxed.max_size.copied(axis), zero) {
                size = size.min(cap);
            }
        }
        let calc = |slot, basis| measure.calc(slot, basis);
        // The clamp stretch-fits the margin box, baseline shim included.
        let margins = self.margin_sums(area.inline).copied(axis);
        match self.spanned_fixed_track_limit(axis, tracks, basis, &calc) {
            Some(limit) => size.min((limit - margins).max(pb.copied(axis))),
            None => size,
        }
    }
}
