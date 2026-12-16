// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// Ported from Taffy's grid module (MIT, Copyright (c) 2018 Visly Inc.,
// Copyright (c) 2026 Taffy Authors); see LICENSE-TAFFY.
// SPDX-License-Identifier: MPL-2.0 AND MIT

//! Resolving intrinsic track sizes (CSS Grid 2 §11.5) and the baseline
//! shims that precede it.

use css_flow::LogicalAxis;

use super::distribute::{
    Contribution, flex_factor_sum, flush_base_sizes, flush_growth_limits, to_base_sizes,
    to_growth_limits,
};
use super::input::{CalcSlot, MaxTrackBreadth, MinTrackBreadth};
use super::item::GridItem;
use super::lines::PerAxis;
use super::measure::{Available, ItemMeasure, SizeQuery};
use super::sizing::Estimate;
use super::tracks::GridTrack;

/// Measures items' contributions to one axis, with their margins.
pub(crate) struct Contributions<'a, M> {
    measure: &'a mut M,
    other_tracks: &'a [GridTrack],
    axis: LogicalAxis,
    inner: PerAxis<Option<f32>>,
    estimate: Estimate,
}

impl<'a, M: ItemMeasure> Contributions<'a, M> {
    pub(crate) fn new(
        measure: &'a mut M,
        other_tracks: &'a [GridTrack],
        axis: LogicalAxis,
        inner: PerAxis<Option<f32>>,
        estimate: Estimate,
    ) -> Self {
        Self {
            measure,
            other_tracks,
            axis,
            inner,
            estimate,
        }
    }

    pub(crate) fn calc(&self, slot: CalcSlot, basis: f32) -> f32 {
        self.measure.calc(slot, basis)
    }

    fn area(&self, item: &mut GridItem, tracks: &[GridTrack]) -> PerAxis<Option<f32>> {
        if let Some(area) = item.area_cache {
            return area;
        }
        let calc = |slot: CalcSlot, basis| self.measure.calc(slot, basis);
        let estimate = self.estimate;
        let area = item.area_size(
            self.axis,
            tracks,
            self.other_tracks,
            self.inner,
            |track, basis| estimate.size(track, basis, &calc),
            &calc,
        );
        item.area_cache = Some(area);
        area
    }

    /// The area with this axis left open, and the item's margins in it.
    fn open_area(
        &self,
        item: &mut GridItem,
        tracks: &[GridTrack],
    ) -> (PerAxis<Option<f32>>, PerAxis<Option<f32>>, f32) {
        let area = self.area(item, tracks);
        let mut available = area;
        *available.get_mut(self.axis) = None;
        let margin = item.margin_sums(available.inline).copied(self.axis);
        (area, available, margin)
    }

    pub(crate) fn min_content(&mut self, item: &mut GridItem, tracks: &[GridTrack]) -> f32 {
        let (area, available, margin) = self.open_area(item, tracks);
        item.min_content_cached(self.measure, self.axis, area, available) + margin
    }

    pub(crate) fn max_content(&mut self, item: &mut GridItem, tracks: &[GridTrack]) -> f32 {
        let (area, available, margin) = self.open_area(item, tracks);
        item.max_content_cached(self.measure, self.axis, area, available) + margin
    }

    pub(crate) fn minimum(&mut self, item: &mut GridItem, tracks: &[GridTrack]) -> f32 {
        let (area, _, margin) = self.open_area(item, tracks);
        item.minimum_cached(self.measure, self.axis, tracks, area, self.inner) + margin
    }

    /// The limited min-content contribution, floored by the minimum
    /// contribution, when sizing under a content constraint.
    fn limited_min_content(
        &mut self,
        item: &mut GridItem,
        tracks: &[GridTrack],
        limit: Option<f32>,
    ) -> f32 {
        let minimum = self.minimum(item, tracks);
        let min_content = self.min_content(item, tracks);
        limit
            .map_or(min_content, |limit| min_content.min(limit))
            .max(minimum)
    }
}

/// Item order for §11.5: items crossing no flexible track by ascending
/// span, then every item that crosses one.
fn batch_order(items: &[GridItem], axis: LogicalAxis) -> Vec<usize> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by_key(|&index| {
        let item = &items[index];
        (item.crosses_flexible.copied(axis), item.span(axis))
    });
    order
}

/// §11.5 steps 2 to 5.
pub(crate) fn resolve_intrinsic_sizes<M: ItemMeasure>(
    sizer: &mut Contributions<'_, M>,
    tracks: &mut [GridTrack],
    items: &mut [GridItem],
    available: Available,
) {
    let axis = sizer.axis;
    let order = batch_order(items, axis);
    let mut start = 0;
    while start < order.len() {
        let first = &items[order[start]];
        let flex = first.crosses_flexible.copied(axis);
        let span = first.span(axis);
        let end = if flex {
            order.len()
        } else {
            order[start..]
                .iter()
                .position(|&index| {
                    items[index].crosses_flexible.copied(axis) || items[index].span(axis) > span
                })
                .map_or(order.len(), |offset| start + offset)
        };
        let batch = &order[start..end];
        if !flex && span == 1 {
            size_single_span(sizer, tracks, items, batch, available);
        } else {
            size_spanning(sizer, tracks, items, batch, flex, available);
        }
        start = end;
    }
    // Step 5: an infinite growth limit becomes the base size, which keeps
    // maximising off flexible and empty tracks.
    for track in tracks
        .iter_mut()
        .filter(|track| track.growth_limit == f32::INFINITY)
    {
        track.growth_limit = track.base_size;
    }
}

/// Step 2: size tracks to fit items spanning only them.
fn size_single_span<M: ItemMeasure>(
    sizer: &mut Contributions<'_, M>,
    tracks: &mut [GridTrack],
    items: &mut [GridItem],
    batch: &[usize],
    available: Available,
) {
    let axis = sizer.axis;
    let inner = sizer.inner.copied(axis);
    for &index in batch {
        let item = &mut items[index];
        let at = item.line_indices.get(axis).start + 1;
        let track = tracks[at].clone();
        let base = match track.min {
            MinTrackBreadth::MinContent => track.base_size.max(sizer.min_content(item, tracks)),
            MinTrackBreadth::MaxContent => track.base_size.max(sizer.max_content(item, tracks)),
            min if min.behaves_as_auto(inner) => {
                // Browsers keep a scroll container's zero automatic minimum
                // under a content constraint, against the spec's wording.
                let space = match available {
                    Available::MinContent | Available::MaxContent
                        if !item.boxed.scroll_container.copied(axis) =>
                    {
                        let calc = |slot: CalcSlot, basis| sizer.calc(slot, basis);
                        let limit = track.max.definite_limit(inner, &calc);
                        sizer.limited_min_content(item, tracks, limit)
                    },
                    _ => sizer.minimum(item, tracks),
                };
                track.base_size.max(space)
            },
            _ => track.base_size,
        };
        tracks[at].base_size = base;

        // The min-content contribution of every item in an intrinsic track
        // is measured, since the rerun check compares against it.
        let min_content = track
            .has_intrinsic_sizing_function()
            .then(|| sizer.min_content(item, tracks));
        let increase = if matches!(track.max, MaxTrackBreadth::FitContent(_)) {
            let max_content = sizer.max_content(item, tracks).min(track.fit_content_limit);
            match min_content {
                Some(min_content) if !item.boxed.scroll_container.copied(axis) => {
                    Some(min_content.max(max_content))
                },
                _ => Some(max_content),
            }
        } else if track.max.is_max_content_alike()
            || (track.max.uses_percentage() && inner.is_none())
        {
            Some(sizer.max_content(item, tracks))
        } else if track.max.is_intrinsic() {
            min_content
        } else {
            None
        };
        if let Some(increase) = increase {
            let track = &mut tracks[at];
            track.growth_limit_planned_increase = track.growth_limit_planned_increase.max(increase);
        }
    }
    for track in tracks.iter_mut() {
        if track.growth_limit_planned_increase > 0.0 {
            track.growth_limit = if track.growth_limit == f32::INFINITY {
                track.growth_limit_planned_increase
            } else {
                track.growth_limit.max(track.growth_limit_planned_increase)
            };
        }
        track.infinitely_growable = false;
        track.growth_limit_planned_increase = 0.0;
        track.growth_limit = track.growth_limit.max(track.base_size);
    }
}

/// Space past the spanned inflexible tracks, scaled by the crossed flex
/// factor sum clamped at one (§12.5), so a `0fr` track can stay empty.
fn scaled_flex_space(tracks: &[GridTrack], space: f32) -> f32 {
    let inflexible: f32 = tracks
        .iter()
        .filter(|track| !track.is_flexible())
        .map(|track| track.base_size)
        .sum();
    let scale = flex_factor_sum(tracks).min(1.0);
    inflexible + (space - inflexible).max(0.0) * scale
}

/// Steps 3 and 4: items spanning several tracks, or any flexible track.
fn size_spanning<M: ItemMeasure>(
    sizer: &mut Contributions<'_, M>,
    tracks: &mut [GridTrack],
    items: &mut [GridItem],
    batch: &[usize],
    flex: bool,
    available: Available,
) {
    let axis = sizer.axis;
    let inner = sizer.inner.copied(axis);
    let growth_limit = |track: &GridTrack| track.growth_limit;
    let fit_content_limited = GridTrack::fit_content_limited_growth_limit;

    // 1. Intrinsic minimums from minimum contributions.
    for &index in batch {
        let item = &mut items[index];
        if !item.crosses_intrinsic.copied(axis) {
            continue;
        }
        let scroll = item.boxed.scroll_container.copied(axis);
        let space = match available {
            Available::MinContent | Available::MaxContent if !scroll => {
                let limit = {
                    let calc = |slot: CalcSlot, basis| sizer.calc(slot, basis);
                    item.spanned_track_limit(axis, tracks, inner, &calc)
                };
                let limited = sizer.limited_min_content(item, tracks, limit);
                if flex {
                    let minimum = sizer.minimum(item, tracks);
                    scaled_flex_space(&tracks[item.track_range(axis)], limited).max(minimum)
                } else {
                    limited
                }
            },
            _ => sizer.minimum(item, tracks),
        };
        if space > 0.0 {
            let intrinsic_min = |track: &GridTrack| !track.min.has_definite_value(inner);
            let range = item.track_range(axis);
            if scroll {
                to_base_sizes(
                    flex,
                    space,
                    &mut tracks[range],
                    intrinsic_min,
                    fit_content_limited,
                    Contribution::Minimum,
                );
            } else {
                to_base_sizes(
                    flex,
                    space,
                    &mut tracks[range],
                    intrinsic_min,
                    growth_limit,
                    Contribution::Minimum,
                );
            }
        }
    }
    flush_base_sizes(tracks);

    // 2. Content-based minimums from min-content contributions.
    let content_min = |track: &GridTrack| track.min.is_min_or_max_content();
    for &index in batch {
        let item = &mut items[index];
        if !item.spans_track_matching(axis, tracks, content_min) {
            continue;
        }
        let space = sizer.min_content(item, tracks);
        if space > 0.0 {
            let range = item.track_range(axis);
            if item.boxed.scroll_container.copied(axis) {
                to_base_sizes(
                    flex,
                    space,
                    &mut tracks[range],
                    content_min,
                    fit_content_limited,
                    Contribution::Minimum,
                );
            } else {
                to_base_sizes(
                    flex,
                    space,
                    &mut tracks[range],
                    content_min,
                    growth_limit,
                    Contribution::Minimum,
                );
            }
        }
    }
    flush_base_sizes(tracks);

    // 3. Under a max-content constraint, `auto` and `max-content` minimums
    // from limited max-content contributions. A `max-content` minimum takes
    // priority over `auto`, as Chrome and Firefox do. An `auto` minimum
    // under a `min-content` maximum is left alone, matching Chrome.
    let max_content_min = |track: &GridTrack| track.min == MinTrackBreadth::MaxContent;
    if available == Available::MaxContent {
        let auto_min = |track: &GridTrack| {
            track.min == MinTrackBreadth::Auto && track.max != MaxTrackBreadth::MinContent
        };
        for &index in batch {
            let item = &mut items[index];
            if !item.spans_track_matching(axis, tracks, |track| {
                auto_min(track) || max_content_min(track)
            }) {
                continue;
            }
            let limit = {
                let calc = |slot: CalcSlot, basis| sizer.calc(slot, basis);
                item.spanned_track_limit(axis, tracks, inner, &calc)
            };
            let max_content = sizer.max_content(item, tracks);
            let mut space = limit.map_or(max_content, |limit| max_content.min(limit));
            if flex {
                space = scaled_flex_space(&tracks[item.track_range(axis)], space);
            }
            if space > 0.0 {
                let spanned = &mut tracks[item.track_range(axis)];
                if spanned.iter().any(max_content_min) {
                    to_base_sizes(
                        flex,
                        space,
                        spanned,
                        max_content_min,
                        |_| f32::INFINITY,
                        Contribution::Maximum,
                    );
                } else {
                    to_base_sizes(
                        flex,
                        space,
                        spanned,
                        auto_min,
                        fit_content_limited,
                        Contribution::Maximum,
                    );
                }
            }
        }
        flush_base_sizes(tracks);
    }

    // 4. In all cases, `max-content` minimums from max-content
    // contributions.
    for &index in batch {
        let item = &mut items[index];
        if !item.spans_track_matching(axis, tracks, max_content_min) {
            continue;
        }
        let space = sizer.max_content(item, tracks);
        if space > 0.0 {
            let range = item.track_range(axis);
            to_base_sizes(
                flex,
                space,
                &mut tracks[range],
                max_content_min,
                growth_limit,
                Contribution::Maximum,
            );
        }
    }
    flush_base_sizes(tracks);

    for track in tracks.iter_mut() {
        track.growth_limit = track.growth_limit.max(track.base_size);
    }
    // A flexible track has no intrinsic maximum, so 5 and 6 do not apply.
    if flex {
        return;
    }

    // 5. Intrinsic maximums from min-content contributions.
    let intrinsic_max = |track: &GridTrack| !track.max.has_definite_value(inner);
    for &index in batch {
        let item = &mut items[index];
        if !item.spans_track_matching(axis, tracks, intrinsic_max) {
            continue;
        }
        let space = sizer.min_content(item, tracks);
        if space > 0.0 {
            let range = item.track_range(axis);
            to_growth_limits(space, &mut tracks[range], intrinsic_max);
        }
    }
    flush_growth_limits(tracks, true);

    // 6. `max-content` maximums from max-content contributions, held to
    // any `fit-content()` argument.
    let max_content_max = |track: &GridTrack| {
        track.max.is_max_content_alike() || (track.max.uses_percentage() && inner.is_none())
    };
    for &index in batch {
        let item = &mut items[index];
        if !item.spans_track_matching(axis, tracks, max_content_max) {
            continue;
        }
        let space = sizer.max_content(item, tracks);
        if space > 0.0 {
            let range = item.track_range(axis);
            to_growth_limits(space, &mut tracks[range], max_content_max);
        }
    }
    flush_growth_limits(tracks, false);
}

/// §11.5 step 1 for rows: shim items aligned to their first baseline in
/// the block axis so the baselines of items starting in the same row meet.
/// Each is laid out at its columns' size, which is known by now.
pub(crate) fn resolve_baselines(
    measure: &mut impl ItemMeasure,
    items: &mut [GridItem],
    columns: &[GridTrack],
    inner: PerAxis<Option<f32>>,
) {
    let block = LogicalAxis::Block;
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by_key(|&index| items[index].lines.block.start);
    let mut start = 0;
    while start < order.len() {
        let row = items[order[start]].lines.block.start;
        let end = order[start..]
            .iter()
            .position(|&index| items[index].lines.block.start != row)
            .map_or(order.len(), |offset| start + offset);
        let group = &order[start..end];
        start = end;
        let sharing = group
            .iter()
            .filter(|&&index| items[index].participates_in_baseline_alignment())
            .count();
        if sharing <= 1 {
            continue;
        }
        let start_margin =
            |item: &GridItem| item.boxed.margins(block, inner.inline).start.unwrap_or(0.0);
        let mut highest = f32::NEG_INFINITY;
        for &index in group {
            let item = &mut items[index];
            if !item.participates_in_baseline_alignment() {
                continue;
            }
            let inline: Option<f32> = columns[item.track_range(LogicalAxis::Inline)]
                .iter()
                .map(|track| Some(track.base_size))
                .sum();
            let output = measure.layout(
                item.index,
                SizeQuery {
                    known: PerAxis::default(),
                    basis: PerAxis::new(inline, inner.block),
                    available: PerAxis::new(
                        inline.map_or(Available::MaxContent, Available::Definite),
                        Available::MaxContent,
                    ),
                    content_sized: PerAxis::default(),
                },
            );
            let size = output.size.block;
            let baseline = match output.first_baseline {
                Some(baseline) if item.boxed.scroll_container.block => baseline.clamp(0.0, size),
                Some(baseline) => baseline,
                None => size,
            };
            item.baseline = Some(baseline);
            highest = highest.max(baseline + start_margin(item));
        }
        for &index in group {
            let item = &mut items[index];
            if item.participates_in_baseline_alignment() {
                item.baseline_shim = highest - (item.baseline.unwrap_or(0.0) + start_margin(item));
                item.forget_known_sizes();
            }
        }
    }
}
