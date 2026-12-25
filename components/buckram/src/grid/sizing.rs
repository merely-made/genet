use css_flow::LogicalAxis;

use crate::alignment::ContentPosition;

use super::distribute::{size_of_fr, up_to_limits};
use super::input::CalcSlot;
use super::intrinsic::{Contributions, resolve_baselines, resolve_intrinsic_sizes};
use super::item::GridItem;
use super::lines::{PerAxis, other_axis};
use super::measure::{Available, ItemMeasure};
use super::tracks::{Calc, GridTrack};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Estimate {
    MaxFunction,
    BaseSize,
}

impl Estimate {
    pub(crate) fn size(self, track: &GridTrack, basis: Option<f32>, calc: Calc<'_>) -> Option<f32> {
        match self {
            Self::MaxFunction => track.max.definite(basis, calc),
            Self::BaseSize => Some(track.base_size),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AxisInput {
    pub axis: LogicalAxis,
    pub min_size: Option<f32>,
    pub max_size: Option<f32>,
    pub alignment: ContentPosition,
    pub other_alignment: ContentPosition,
    pub available: PerAxis<Available>,
    pub inner: PerAxis<Option<f32>>,
    pub estimate: Estimate,
    pub baselines: bool,
}

pub(crate) fn free_space(available: Available, used: f32) -> f32 {
    match available {
        Available::Definite(size) => size - used,
        Available::MinContent => 0.0,
        Available::MaxContent => f32::INFINITY,
    }
}

pub(crate) fn size_tracks(
    measure: &mut impl ItemMeasure,
    input: &AxisInput,
    tracks: &mut [GridTrack],
    other_tracks: &mut [GridTrack],
    items: &mut [GridItem],
) {
    let axis = input.axis;
    let basis = input.inner.copied(axis).or(input.min_size);
    {
        let calc = |slot: CalcSlot, basis| measure.calc(slot, basis);
        initialize(tracks, basis, &calc);
        let inner = input.inner.copied(axis);
        for track in tracks.iter_mut() {
            track.resolve_fit_content_limit(inner, &calc);
        }
    }
    if input.baselines && axis == LogicalAxis::Block {
        resolve_baselines(measure, items, other_tracks, input.inner);
    }

    let settled = {
        let calc = |slot: CalcSlot, basis| measure.calc(slot, basis);
        tracks.iter().all(|track| {
            track.base_size == track.growth_limit && track.min.definite(basis, &calc).is_some()
        })
    };
    if settled {
        return;
    }

    let gutter = {
        let calc = |slot: CalcSlot, basis| measure.calc(slot, basis);
        gutter_adjustment(
            input.other_alignment,
            input.inner.copied(other_axis(axis)),
            |track, basis| input.estimate.size(track, basis, &calc),
            other_tracks,
        )
    };
    if other_tracks.len() > 3 {
        let len = other_tracks.len();
        for track in other_tracks[2..len].iter_mut().step_by(2) {
            track.content_alignment_adjustment = gutter;
        }
    }

    let available = input.available.copied(axis);
    let mut contributions =
        Contributions::new(measure, other_tracks, axis, input.inner, input.estimate);
    resolve_intrinsic_sizes(&mut contributions, tracks, items, available);
    maximise(tracks, available);

    let expansion = match input.inner.copied(axis) {
        Some(size) => Available::Definite(size),
        None => match available {
            Available::MinContent if axis == LogicalAxis::Inline => Available::MinContent,
            _ => Available::MaxContent,
        },
    };
    expand_flexible(&mut contributions, input, tracks, items, expansion);
    if input.alignment == ContentPosition::Stretch {
        stretch_auto(tracks, input.min_size, expansion);
    }
}

fn initialize(tracks: &mut [GridTrack], basis: Option<f32>, calc: Calc<'_>) {
    for track in tracks {
        track.base_size = track.min.definite(basis, calc).unwrap_or(0.0);
        track.growth_limit = track
            .max
            .definite(basis, calc)
            .unwrap_or(f32::INFINITY)
            .max(track.base_size);
    }
}

fn gutter_adjustment(
    alignment: ContentPosition,
    inner: Option<f32>,
    estimate: impl Fn(&GridTrack, Option<f32>) -> Option<f32>,
    tracks: &[GridTrack],
) -> f32 {
    if tracks.len() <= 1 {
        return 0.0;
    }
    let (outer, between) = match alignment {
        ContentPosition::SpaceBetween => (0, 1),
        ContentPosition::SpaceAround => (1, 2),
        ContentPosition::SpaceEvenly => (1, 1),
        _ => return 0.0,
    };
    let Some(inner) = inner else {
        return 0.0;
    };
    let free = tracks
        .iter()
        .map(|track| estimate(track, Some(inner)))
        .sum::<Option<f32>>()
        .map_or(0.0, |used| (inner - used).max(0.0));
    let weighted = (tracks.len() - 3) / 2 * between + 2 * outer;
    free / weighted as f32 * between as f32
}

fn maximise(tracks: &mut [GridTrack], available: Available) {
    let used: f32 = tracks.iter().map(|track| track.base_size).sum();
    let free = free_space(available, used);
    if free == f32::INFINITY {
        for track in tracks.iter_mut() {
            track.base_size = track.growth_limit;
        }
    } else if free > 0.0 {
        up_to_limits(
            free,
            tracks,
            |_| true,
            |_| 1.0,
            |track| track.base_size,
            GridTrack::fit_content_limited_growth_limit,
        );
        for track in tracks.iter_mut() {
            track.base_size += track.item_incurred_increase;
            track.item_incurred_increase = 0.0;
        }
    }
}

fn expand_flexible<M: ItemMeasure>(
    contributions: &mut Contributions<'_, M>,
    input: &AxisInput,
    tracks: &mut [GridTrack],
    items: &mut [GridItem],
    expansion: Available,
) {
    let axis = input.axis;
    let fraction = match expansion {
        Available::Definite(space) => {
            let used: f32 = tracks.iter().map(|track| track.base_size).sum();
            if space - used <= 0.0 {
                0.0
            } else {
                size_of_fr(tracks, space)
            }
        },
        Available::MinContent => 0.0,
        Available::MaxContent => {
            let from_tracks = tracks
                .iter()
                .filter(|track| track.is_flexible())
                .map(|track| {
                    let factor = track.flex_factor();
                    if factor > 1.0 {
                        track.base_size / factor
                    } else {
                        track.base_size
                    }
                })
                .fold(0.0, f32::max);
            let from_items = items
                .iter_mut()
                .filter(|item| item.crosses_flexible.copied(axis))
                .map(|item| {
                    let space = contributions.max_content(item, tracks);
                    size_of_fr(&tracks[item.track_range(axis)], space)
                })
                .fold(0.0, f32::max);
            let fraction = f32::max(from_tracks, from_items);
            let size: f32 = tracks
                .iter()
                .map(|track| {
                    if track.is_flexible() {
                        track.base_size.max(track.flex_factor() * fraction)
                    } else {
                        track.base_size
                    }
                })
                .sum();
            let min = input.min_size.unwrap_or(0.0);
            let max = input.max_size.unwrap_or(f32::INFINITY);
            if size < min {
                size_of_fr(tracks, min)
            } else if size > max {
                size_of_fr(tracks, max)
            } else {
                fraction
            }
        },
    };
    for track in tracks.iter_mut().filter(|track| track.is_flexible()) {
        track.base_size = track.base_size.max(track.flex_factor() * fraction);
    }
}

fn stretch_auto(tracks: &mut [GridTrack], min_size: Option<f32>, expansion: Available) {
    let auto = |track: &GridTrack| matches!(track.max, super::input::MaxTrackBreadth::Auto);
    let count = tracks.iter().filter(|track| auto(track)).count();
    if count == 0 {
        return;
    }
    let used: f32 = tracks.iter().map(|track| track.base_size).sum();
    let free = match expansion {
        Available::Definite(_) => free_space(expansion, used),
        _ => min_size.map_or(0.0, |size| size - used),
    };
    if free > 0.0 {
        let share = free / count as f32;
        for track in tracks.iter_mut().filter(|track| auto(track)) {
            track.base_size += share;
        }
    }
}
