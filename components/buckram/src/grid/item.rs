use std::ops::Range;

use css_flow::LogicalAxis;

pub use super::item_box::{ItemBox, ItemRatio};
pub(crate) use super::item_box::{ItemArea, clamp, is_sizing_keyword, or_zero};
use super::item_box::{follows_area, resolve_size};
use super::lines::{LinePair, OriginZeroLine, PerAxis, other_axis};
use super::measure::{Available, ItemMeasure, SizeQuery};
use super::tracks::{Calc, GridTrack};
use crate::alignment::{SelfAlignment, SelfPosition};
use crate::block::{BlockSizeValue, FlowLengthAuto};

#[derive(Clone, Debug)]
pub(crate) struct GridItem {
    pub index: usize,
    pub lines: PerAxis<LinePair<OriginZeroLine>>,
    pub line_indices: PerAxis<LinePair<usize>>,
    pub boxed: ItemBox,
    pub alignment: PerAxis<SelfAlignment>,
    pub baseline: Option<f32>,
    pub baseline_shim: f32,
    pub crosses_flexible: PerAxis<bool>,
    pub crosses_intrinsic: PerAxis<bool>,
    pub area_cache: Option<PerAxis<Option<f32>>>,
    known_cache: Option<(PerAxis<Option<f32>>, PerAxis<Option<f32>>)>,
    pub min_content_cache: PerAxis<Option<f32>>,
    pub max_content_cache: PerAxis<Option<f32>>,
    pub minimum_cache: PerAxis<Option<f32>>,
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

    fn has_cyclic_block_size(&self) -> bool {
        follows_area(self.boxed.size.block)
            && (self.crosses_intrinsic.block || self.crosses_flexible.block)
    }

    pub(crate) fn participates_in_baseline_alignment(&self) -> bool {
        self.alignment.block.position == SelfPosition::Baseline
            && !self.has_auto_block_margin()
            && !self.has_cyclic_block_size()
    }

    fn fills(&self, axis: LogicalAxis) -> bool {
        let boxed = &self.boxed;
        let margin = boxed.margin.get(axis);
        if is_sizing_keyword(boxed.size.copied(axis))
            || matches!(margin.start, FlowLengthAuto::Auto)
            || matches!(margin.end, FlowLengthAuto::Auto)
        {
            return false;
        }
        match self.alignment.get(axis).position {
            SelfPosition::Stretch => true,
            SelfPosition::Normal => {
                !boxed.replaced && (axis == LogicalAxis::Inline || boxed.ratio.is_none())
            },
            _ => false,
        }
    }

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

    pub(crate) fn limits(&self, area: ItemArea) -> [PerAxis<Option<f32>>; 2] {
        let boxed = &self.boxed;
        let pb = boxed.padding_border(area.size.inline);
        let adjustment = boxed.sizing_adjustment(area.size.inline);
        let min = boxed.border_box(boxed.min_size, area, adjustment);
        let min = PerAxis::new(
            Some(min.inline.unwrap_or(pb.inline).max(pb.inline)),
            Some(min.block.unwrap_or(pb.block).max(pb.block)),
        );
        [min, boxed.border_box(boxed.max_size, area, adjustment)]
    }

    fn has_keyword_limits(&self, axis: LogicalAxis) -> bool {
        [self.boxed.min_size, self.boxed.max_size]
            .iter()
            .any(|limit| is_sizing_keyword(limit.copied(axis)))
    }

    fn keyword_limits(
        &self,
        measure: &mut impl ItemMeasure,
        axis: LogicalAxis,
        area: ItemArea,
        across: Option<f32>,
    ) -> [Option<f32>; 2] {
        let room = |axis: LogicalAxis| {
            let room = area
                .size
                .copied(axis)
                .map(|size| size - area.margins.copied(axis));
            room.map_or(Available::MinContent, |room| {
                Available::Definite(room.max(0.0))
            })
        };
        let mut known = PerAxis::default();
        *known.get_mut(other_axis(axis)) = across;
        let query = SizeQuery {
            known,
            basis: area.size,
            available: PerAxis::new(room(LogicalAxis::Inline), room(LogicalAxis::Block)),
            content_sized: PerAxis::default(),
        };
        let [min, max] = measure.keyword_limits(self.index, axis, query);
        let is_keyword = |limit: PerAxis<BlockSizeValue>| is_sizing_keyword(limit.copied(axis));
        [
            min.filter(|_| is_keyword(self.boxed.min_size)),
            max.filter(|_| is_keyword(self.boxed.max_size)),
        ]
    }

    fn inline_by_ratio(
        &self,
        measure: &mut impl ItemMeasure,
        area: ItemArea,
        known: PerAxis<Option<f32>>,
    ) -> Option<f32> {
        self.boxed.ratio.and(known.block)?;
        let query = SizeQuery {
            known: PerAxis::new(None, known.block),
            basis: area.size,
            available: PerAxis::new(Available::MaxContent, Available::MaxContent),
            content_sized: PerAxis::default(),
        };
        Some(measure.measure(self.index, LogicalAxis::Inline, query))
    }

    pub(crate) fn known_sizes(
        &self,
        measure: &mut impl ItemMeasure,
        area: ItemArea,
    ) -> (PerAxis<Option<f32>>, [PerAxis<Option<f32>>; 2]) {
        let mut limits = self.limits(area);
        let mut known = self.sizes_within(area, limits);
        let keywords = [LogicalAxis::Inline, LogicalAxis::Block]
            .into_iter()
            .filter(|axis| self.has_keyword_limits(*axis));
        for axis in keywords.clone() {
            if area.size.copied(axis).is_none() {
                continue;
            }
            let across = known
                .copied(other_axis(axis))
                .or_else(|| self.inline_by_ratio(measure, area, known));
            let settled = self.keyword_limits(measure, axis, area, across);
            for (limit, settled) in limits.iter_mut().zip(settled) {
                let limit = limit.get_mut(axis);
                *limit = settled.or(*limit);
            }
            known = self.sizes_within(area, limits);
        }
        for axis in keywords {
            if area.size.copied(axis).is_none() {
                *known.get_mut(axis) = None;
            }
        }
        (known, limits)
    }

    fn sizes_within(
        &self,
        area: ItemArea,
        [min, max]: [PerAxis<Option<f32>>; 2],
    ) -> PerAxis<Option<f32>> {
        let boxed = &self.boxed;
        let padding_border = boxed.padding_border(area.size.inline);
        let adjustment = boxed.sizing_adjustment(area.size.inline);
        let preferred = boxed.border_box(boxed.size, area, adjustment);
        let room = |axis: LogicalAxis| {
            let room = area.size.copied(axis)? - area.margins.copied(axis);
            self.fills(axis).then_some(room.max(0.0))
        };
        let block = (preferred.block)
            .or_else(|| room(LogicalAxis::Block))
            .map(|size| clamp(size, min.block, max.block));
        let by_ratio = |block: f32| boxed.by_ratio(LogicalAxis::Inline, block, padding_border);
        let inline = preferred.inline.or_else(|| {
            let room = room(LogicalAxis::Inline)?;
            if self.alignment.inline.position == SelfPosition::Stretch {
                return Some(room);
            }
            if boxed.ratio.is_some() && block.is_some() {
                return None;
            }
            let limits = [min.block, max.block].map(|limit| limit.and_then(by_ratio));
            Some(clamp(room, limits[0], limits[1]))
        });
        PerAxis::new(
            inline.map(|size| clamp(size, min.inline, max.inline)),
            block,
        )
    }

    fn known_sizes_cached(
        &mut self,
        measure: &mut impl ItemMeasure,
        area: PerAxis<Option<f32>>,
    ) -> PerAxis<Option<f32>> {
        if let Some((cached_area, known)) = self.known_cache
            && cached_area == area
        {
            return known;
        }
        let (known, _) = self.known_sizes(measure, self.item_area(area));
        self.known_cache = Some((area, known));
        known
    }

    fn item_area(&self, size: PerAxis<Option<f32>>) -> ItemArea {
        ItemArea {
            size,
            margins: self.margin_sums(size.inline),
        }
    }

    pub(crate) fn forget_known_sizes(&mut self) {
        self.known_cache = None;
    }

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

    fn keyword_available(
        &self,
        area: PerAxis<Option<f32>>,
        mut available: PerAxis<Available>,
    ) -> PerAxis<Available> {
        for axis in [LogicalAxis::Inline, LogicalAxis::Block] {
            let space = match self.boxed.size.copied(axis) {
                BlockSizeValue::MinContent => Some(Available::MinContent),
                BlockSizeValue::MaxContent => Some(Available::MaxContent),
                BlockSizeValue::FitContentWithin(limit) => limit
                    .definite_px()
                    .or_else(|| area.copied(axis).map(|basis| limit.resolve(basis)))
                    .map(Available::Definite),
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
        let mut known = self.known_sizes_cached(measure, area);
        if let Some(size) = known.copied(axis) {
            return size;
        }
        let offered = self.available_less_margins(area, available);
        let offered = PerAxis::new(
            offered.inline.map_or(indefinite, Available::Definite),
            offered.block.map_or(indefinite, Available::Definite),
        );
        let available = self.keyword_available(area, offered);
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
            let [min, max] = self.limits(self.item_area(area));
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
        let own = self.item_area(area);
        let zeroed = ItemArea {
            size: PerAxis::new(
                Some(area.inline.unwrap_or(0.0)),
                Some(area.block.unwrap_or(0.0)),
            ),
            ..own
        };
        let has_keyword_limits = self.has_keyword_limits(axis);
        let preferred = boxed.border_box(boxed.size, own, adjustment).copied(axis);
        if let Some(size) = preferred.filter(|_| !has_keyword_limits) {
            let max_area = if boxed.replaced { zeroed } else { own };
            let min = boxed.border_box(boxed.min_size, own, adjustment);
            let max = boxed.border_box(boxed.max_size, max_area, adjustment);
            return clamp(size, min.copied(axis), max.copied(axis));
        }
        if preferred.is_some() || is_sizing_keyword(boxed.size.copied(axis)) {
            return self.min_content_cached(measure, axis, area, area);
        }
        if is_sizing_keyword(boxed.min_size.copied(axis)) {
            let across = self.known_sizes_cached(measure, area);
            let across = across.copied(other_axis(axis));
            let [minimum, _] = self.keyword_limits(measure, axis, own, across);
            return minimum.unwrap_or(0.0);
        }
        if let Some(size) = boxed
            .border_box(boxed.min_size, zeroed, adjustment)
            .copied(axis)
        {
            return size;
        }
        if boxed.scroll_container.copied(axis) {
            return 0.0;
        }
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
        let margins = self.margin_sums(area.inline).copied(axis);
        match self.spanned_fixed_track_limit(axis, tracks, basis, &calc) {
            Some(limit) => size.min((limit - margins).max(pb.copied(axis))),
            None => size,
        }
    }
}
