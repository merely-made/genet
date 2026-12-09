// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// Ported from Taffy's grid module (MIT, Copyright (c) 2018 Visly Inc.,
// Copyright (c) 2026 Taffy Authors); see LICENSE-TAFFY.
// SPDX-License-Identifier: MPL-2.0 AND MIT

//! The explicit grid's track count and the track vector of each axis
//! (CSS Grid 2 §7.2.3, §7.6).

use super::input::{GridLength, GridTemplate, RepeatCount, TemplateEntry, TrackSize};
use super::lines::{MAX_GRID_TRACKS, TrackCounts};
use super::tracks::{Calc, GridTrack, TrackKind};

/// How the auto-repeat count meets the container's size.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RepeatFit {
    /// A definite size or max size: the most repetitions that fit.
    MostThatFit,
    /// Only a definite min size: the fewest that reach it.
    FewestThatFill,
}

/// The explicit template's auto repetitions and track count in one axis.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ExplicitSize {
    pub repetitions: u16,
    pub tracks: u16,
}

/// Count the explicit tracks of `template`. An invalid template, two
/// auto repeats or an auto repeat beside a track without a fixed size,
/// gives none.
pub(crate) fn explicit_size(
    template: &GridTemplate,
    gap: GridLength,
    available: Option<(f32, RepeatFit)>,
    calc: Calc<'_>,
) -> ExplicitSize {
    let entries = &template.entries;
    if entries.is_empty()
        || entries
            .iter()
            .any(|entry| matches!(entry, TemplateEntry::Repeat(repeat) if repeat.tracks.is_empty()))
    {
        return ExplicitSize::default();
    }
    let fixed_tracks = entries
        .iter()
        .fold(0_u32, |count, entry| {
            count.saturating_add(match entry {
                TemplateEntry::Track(_) => 1,
                TemplateEntry::Repeat(repeat) => match repeat.count {
                    RepeatCount::Count(times) => u32::from(times) * repeat.tracks.len() as u32,
                    RepeatCount::AutoFill | RepeatCount::AutoFit => 0,
                },
            })
        })
        .min(u32::from(MAX_GRID_TRACKS)) as u16;
    let auto_repeats = entries
        .iter()
        .filter(|entry| matches!(entry, TemplateEntry::Repeat(repeat) if !matches!(repeat.count, RepeatCount::Count(_))))
        .count();
    if auto_repeats == 0 {
        return ExplicitSize {
            repetitions: 0,
            tracks: fixed_tracks,
        };
    }
    let all_fixed = entries.iter().all(|entry| match entry {
        TemplateEntry::Track(size) => size.has_fixed_component(),
        TemplateEntry::Repeat(repeat) => {
            repeat.tracks.iter().all(|size| size.has_fixed_component())
        },
    });
    if auto_repeats > 1 || !all_fixed {
        return ExplicitSize::default();
    }

    let mut insertion_point = 0_u32;
    let mut repeated: &[TrackSize] = &[];
    for entry in entries.iter() {
        match entry {
            TemplateEntry::Track(_) => insertion_point = insertion_point.saturating_add(1),
            TemplateEntry::Repeat(repeat) => match repeat.count {
                RepeatCount::Count(times) => {
                    insertion_point = insertion_point
                        .saturating_add(u32::from(times) * repeat.tracks.len() as u32);
                },
                RepeatCount::AutoFill | RepeatCount::AutoFit => {
                    repeated = &repeat.tracks;
                    break;
                },
            },
        }
    }
    let repeated_tracks = repeated.len().min(u16::MAX.into()) as u16;
    let repetitions = match available {
        None => 1,
        Some((size, fit)) => repetitions_in(template, repeated, fixed_tracks, gap, size, fit, calc),
    };
    // Tracks before the repeat survive an overlarge grid; those after it
    // are cut (§7.6 overlarge grids).
    let remaining = u32::from(MAX_GRID_TRACKS).saturating_sub(insertion_point);
    let repetitions = if remaining == 0 {
        0
    } else {
        let most = remaining.div_ceil(u32::from(repeated_tracks));
        repetitions.clamp(1, most) as u16
    };
    let tracks = (u32::from(fixed_tracks) + u32::from(repeated_tracks) * u32::from(repetitions))
        .min(u32::from(MAX_GRID_TRACKS)) as u16;
    ExplicitSize {
        repetitions,
        tracks,
    }
}

fn repetitions_in(
    template: &GridTemplate,
    repeated: &[TrackSize],
    fixed_tracks: u16,
    gap: GridLength,
    size: f32,
    fit: RepeatFit,
    calc: Calc<'_>,
) -> u32 {
    let basis = Some(size);
    let fixed_space: f32 = template
        .entries
        .iter()
        .map(|entry| match entry {
            TemplateEntry::Track(track) => track.repeat_size(basis, calc),
            TemplateEntry::Repeat(repeat) => match repeat.count {
                RepeatCount::Count(times) => {
                    let one: f32 = repeat
                        .tracks
                        .iter()
                        .map(|track| track.repeat_size(basis, calc))
                        .sum();
                    one * f32::from(times)
                },
                RepeatCount::AutoFill | RepeatCount::AutoFit => 0.0,
            },
        })
        .sum();
    let gap = gap.or_zero(basis, calc);
    let repeated_space: f32 = repeated
        .iter()
        .map(|track| track.repeat_size(basis, calc))
        .sum();
    let repeated_tracks = repeated.len() as u32;
    let first = fixed_space
        + repeated_space
        + (u32::from(fixed_tracks) + repeated_tracks).saturating_sub(1) as f32 * gap;
    if first > size {
        return 1;
    }
    let per_repetition = repeated_space + repeated_tracks as f32 * gap;
    let more = (size - first) / per_repetition;
    // `as` saturates, so zero-sized tracks give u32::MAX, clamped later.
    match fit {
        RepeatFit::MostThatFit => (more.floor() as u32).saturating_add(1),
        RepeatFit::FewestThatFill => (more.ceil() as u32).saturating_add(1),
    }
}

/// Build one axis's track vector: a gutter, then each track followed by a
/// gutter. `occupied` says whether occupancy track `index` holds an item,
/// for collapsing empty `auto-fit` tracks.
pub(crate) fn initialize_tracks(
    counts: TrackCounts,
    template: &GridTemplate,
    auto_tracks: &[TrackSize],
    gap: GridLength,
    repetitions: u16,
    occupied: impl Fn(usize) -> bool,
) -> Vec<GridTrack> {
    let mut tracks = Vec::with_capacity(counts.len() * 2 + 1);
    tracks.push(GridTrack::gutter(gap));
    let auto = |index: usize| {
        if auto_tracks.is_empty() {
            TrackSize::AUTO
        } else {
            auto_tracks[index % auto_tracks.len()]
        }
    };
    let push = |tracks: &mut Vec<GridTrack>, size: TrackSize| {
        tracks.push(GridTrack::track(size));
        tracks.push(GridTrack::gutter(gap));
    };

    // Implicit tracks before the explicit grid end the auto pattern at it.
    let before = counts.negative_implicit as usize;
    if before > 0 {
        let offset = if auto_tracks.is_empty() {
            0
        } else {
            auto_tracks.len() - before % auto_tracks.len()
        };
        for index in 0..before {
            push(&mut tracks, auto(offset + index));
        }
    }

    let mut current = before;
    let limit = before + counts.explicit as usize;
    if counts.explicit > 0 {
        for entry in template.entries.iter() {
            match entry {
                TemplateEntry::Track(size) => {
                    if current < limit {
                        push(&mut tracks, *size);
                        current += 1;
                    }
                },
                TemplateEntry::Repeat(repeat) => {
                    let times = match repeat.count {
                        RepeatCount::Count(times) => times,
                        RepeatCount::AutoFill | RepeatCount::AutoFit => repetitions,
                    };
                    let count = (repeat.tracks.len() * times as usize).min(limit - current);
                    let auto_fit = repeat.count == RepeatCount::AutoFit;
                    for size in repeat.tracks.iter().cycle().take(count) {
                        let mut track = GridTrack::track(*size);
                        let mut gutter = GridTrack::gutter(gap);
                        if auto_fit && !occupied(current) {
                            track.collapse();
                            gutter.collapse();
                        }
                        tracks.push(track);
                        tracks.push(gutter);
                        current += 1;
                    }
                    // A trailing auto-fit repeat also collapses the gutter
                    // after the last track left standing.
                    if auto_fit && current == counts.len() {
                        for previous in tracks.iter_mut().rev() {
                            if previous.kind == TrackKind::Track && !previous.is_collapsed {
                                break;
                            }
                            previous.collapse();
                        }
                    }
                },
            }
        }
    }

    // Explicit tracks the areas imply beyond the template, then the
    // implicit tracks after the explicit grid, continue the auto pattern.
    let after = counts.positive_implicit as usize + (limit - current);
    for index in 0..after {
        push(&mut tracks, auto(index));
    }
    tracks.first_mut().expect("a leading gutter").collapse();
    tracks.last_mut().expect("a trailing gutter").collapse();
    tracks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::input::{MaxTrackBreadth, Repetition};

    fn no_calc(_: crate::grid::input::CalcSlot, _: f32) -> f32 {
        0.0
    }

    fn px(value: f32) -> TrackSize {
        TrackSize::fixed(GridLength::Px(value))
    }

    fn template(entries: Vec<TemplateEntry>) -> GridTemplate {
        GridTemplate {
            entries: entries.into(),
            line_names: Box::new([]),
        }
    }

    fn auto_fill(tracks: Vec<TrackSize>, count: RepeatCount) -> TemplateEntry {
        TemplateEntry::Repeat(Repetition {
            count,
            tracks: tracks.into(),
            line_names: Box::new([]),
        })
    }

    #[test]
    fn auto_fill_counts_repetitions_with_gaps() {
        // 94px holds 10px + three 20px+gap repetitions: 10 + 3 + (20+3)*3.
        let grid = template(vec![
            TemplateEntry::Track(px(10.0)),
            auto_fill(vec![px(20.0)], RepeatCount::AutoFill),
        ]);
        let size = explicit_size(
            &grid,
            GridLength::Px(3.0),
            Some((94.0, RepeatFit::MostThatFit)),
            &no_calc,
        );
        assert_eq!(
            size,
            ExplicitSize {
                repetitions: 3,
                tracks: 4
            }
        );
        let size = explicit_size(
            &grid,
            GridLength::Px(3.0),
            Some((94.0, RepeatFit::FewestThatFill)),
            &no_calc,
        );
        assert_eq!(size.repetitions, 4);
        let size = explicit_size(&grid, GridLength::Px(3.0), None, &no_calc);
        assert_eq!(size.repetitions, 1);
    }

    #[test]
    fn an_auto_repeat_beside_an_intrinsic_track_invalidates_the_template() {
        let auto = TrackSize {
            max: MaxTrackBreadth::Auto,
            ..TrackSize::AUTO
        };
        let grid = template(vec![
            TemplateEntry::Track(auto),
            auto_fill(vec![px(20.0)], RepeatCount::AutoFill),
        ]);
        assert_eq!(
            explicit_size(
                &grid,
                GridLength::ZERO,
                Some((100.0, RepeatFit::MostThatFit)),
                &no_calc
            ),
            ExplicitSize::default()
        );
    }

    #[test]
    fn empty_auto_fit_tracks_collapse_with_their_gutters() {
        let grid = template(vec![auto_fill(vec![px(20.0)], RepeatCount::AutoFit)]);
        let tracks = initialize_tracks(
            TrackCounts::new(0, 3, 0),
            &grid,
            &[],
            GridLength::Px(5.0),
            3,
            |index| index == 0,
        );
        let collapsed: Vec<bool> = tracks.iter().map(|track| track.is_collapsed).collect();
        assert_eq!(collapsed, vec![true, false, true, true, true, true, true]);
    }

    #[test]
    fn implicit_tracks_cycle_the_auto_pattern_from_the_explicit_edge() {
        let auto = [px(1.0), px(2.0)];
        let tracks = initialize_tracks(
            TrackCounts::new(3, 1, 2),
            &template(vec![TemplateEntry::Track(px(9.0))]),
            &auto,
            GridLength::ZERO,
            0,
            |_| true,
        );
        let sizes: Vec<f32> = tracks
            .iter()
            .filter(|track| track.kind == TrackKind::Track)
            .map(|track| match track.max {
                MaxTrackBreadth::Length(GridLength::Px(px)) => px,
                _ => -1.0,
            })
            .collect();
        assert_eq!(sizes, vec![2.0, 1.0, 2.0, 9.0, 1.0, 2.0]);
    }
}
