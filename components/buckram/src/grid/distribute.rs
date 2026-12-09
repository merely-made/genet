// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// Ported from Taffy's grid module (MIT, Copyright (c) 2018 Visly Inc.,
// Copyright (c) 2026 Taffy Authors); see LICENSE-TAFFY.
// SPDX-License-Identifier: MPL-2.0 AND MIT

//! Distributing space across tracks (CSS Grid 2 §11.5.1) and finding the
//! size of an `fr` (§11.7.1).

use super::tracks::GridTrack;

/// Whose contribution is being distributed, which decides where space
/// goes once every affected track reaches its limit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Contribution {
    Minimum,
    Maximum,
}

/// Apply and clear planned base-size increases.
pub(crate) fn flush_base_sizes(tracks: &mut [GridTrack]) {
    for track in tracks {
        track.base_size += track.base_size_planned_increase;
        track.base_size_planned_increase = 0.0;
    }
}

/// Apply and clear planned growth-limit increases; a track that grew is
/// marked infinitely growable when `growable` is set.
pub(crate) fn flush_growth_limits(tracks: &mut [GridTrack], growable: bool) {
    for track in tracks {
        if track.growth_limit_planned_increase > 0.0 {
            track.growth_limit = if track.growth_limit == f32::INFINITY {
                track.base_size + track.growth_limit_planned_increase
            } else {
                track.growth_limit + track.growth_limit_planned_increase
            };
            track.infinitely_growable = growable;
        } else {
            track.infinitely_growable = false;
        }
        track.growth_limit_planned_increase = 0.0;
    }
}

/// The flex factors of the flexible tracks among `tracks`.
pub(crate) fn flex_factor_sum(tracks: &[GridTrack]) -> f32 {
    tracks
        .iter()
        .filter(|track| track.is_flexible())
        .map(GridTrack::flex_factor)
        .sum()
}

/// Distribute an item's `space` to the base sizes of the affected tracks
/// it spans. Across flexible tracks, space follows the flex factors of the
/// affected tracks, or goes equally when they sum to zero.
pub(crate) fn to_base_sizes(
    crosses_flex: bool,
    space: f32,
    tracks: &mut [GridTrack],
    affected: impl Fn(&GridTrack) -> bool,
    limit: impl Fn(&GridTrack) -> f32,
    contribution: Contribution,
) {
    if crosses_flex {
        let flexible = |track: &GridTrack| track.is_flexible() && affected(track);
        let factors: f32 = tracks
            .iter()
            .filter(|track| flexible(track))
            .map(GridTrack::flex_factor)
            .sum();
        if factors > 0.0 {
            base_sizes_in(
                space,
                tracks,
                flexible,
                GridTrack::flex_factor,
                limit,
                contribution,
            );
        } else {
            base_sizes_in(space, tracks, flexible, |_| 1.0, limit, contribution);
        }
    } else {
        base_sizes_in(space, tracks, affected, |_| 1.0, limit, contribution);
    }
}

fn base_sizes_in(
    space: f32,
    tracks: &mut [GridTrack],
    affected: impl Fn(&GridTrack) -> bool,
    share: impl Fn(&GridTrack) -> f32,
    limit: impl Fn(&GridTrack) -> f32,
    contribution: Contribution,
) {
    if space == 0.0 || !tracks.iter().any(&affected) {
        return;
    }
    let base_size = |track: &GridTrack| track.base_size;
    let used: f32 = tracks.iter().map(|track| track.base_size).sum();
    let extra = up_to_limits(
        (space - used).max(0.0),
        tracks,
        &affected,
        &share,
        base_size,
        &limit,
    );

    // Beyond limits: tracks whose max function admits the growth, else all
    // affected tracks; a `fit-content()` argument still caps.
    if extra > 0.000_001 {
        let beyond: fn(&GridTrack) -> bool = match contribution {
            Contribution::Minimum => |track| track.max.is_intrinsic(),
            Contribution::Maximum => |track| track.max.is_max_or_fit_content(),
        };
        let any = tracks.iter().any(|track| affected(track) && beyond(track));
        up_to_limits(
            extra,
            tracks,
            |track| affected(track) && (!any || beyond(track)),
            &share,
            base_size,
            |track| track.fit_content_limit,
        );
    }
    for track in tracks.iter_mut() {
        track.base_size_planned_increase = track
            .base_size_planned_increase
            .max(track.item_incurred_increase);
        track.item_incurred_increase = 0.0;
    }
}

/// Distribute an item's `space` to the growth limits of the affected
/// tracks it spans.
pub(crate) fn to_growth_limits(
    space: f32,
    tracks: &mut [GridTrack],
    affected: impl Fn(&GridTrack) -> bool,
) {
    if space == 0.0 || !tracks.iter().any(&affected) {
        return;
    }
    let limit_or_base = |track: &GridTrack| {
        if track.growth_limit == f32::INFINITY {
            track.base_size
        } else {
            track.growth_limit
        }
    };
    let used: f32 = tracks.iter().map(limit_or_base).sum();
    // Only infinitely growable tracks take space up to their limit; the
    // others are at it already.
    let extra = up_to_limits(
        (space - used).max(0.0),
        tracks,
        |track| {
            affected(track) && (track.infinitely_growable || track.growth_limit == f32::INFINITY)
        },
        |_| 1.0,
        limit_or_base,
        |track| track.fit_content_limit,
    );
    if extra > 0.0 {
        up_to_limits(
            extra,
            tracks,
            &affected,
            |_| 1.0,
            limit_or_base,
            |track| track.fit_content_limit,
        );
    }
    for track in tracks.iter_mut() {
        track.growth_limit_planned_increase = track
            .growth_limit_planned_increase
            .max(track.item_incurred_increase);
        track.item_incurred_increase = 0.0;
    }
}

/// Share `space` among affected tracks in proportion, freezing each at
/// its limit, into their item-incurred increases. Returns what is left.
pub(crate) fn up_to_limits(
    mut space: f32,
    tracks: &mut [GridTrack],
    affected: impl Fn(&GridTrack) -> bool,
    share: impl Fn(&GridTrack) -> f32,
    size: impl Fn(&GridTrack) -> f32,
    limit: impl Fn(&GridTrack) -> f32,
) -> f32 {
    const THRESHOLD: f32 = 0.01;
    let growable = |track: &GridTrack| {
        affected(track) && size(track) + track.item_incurred_increase < limit(track)
    };
    // Each round freezes a track, so this ends within `len + 1` rounds even
    // when non-finite input stalls the arithmetic.
    for _ in 0..=tracks.len() {
        if space <= THRESHOLD {
            break;
        }
        let shares: f32 = tracks
            .iter()
            .filter(|track| growable(track))
            .map(&share)
            .sum();
        if shares == 0.0 {
            break;
        }
        let room = tracks
            .iter()
            .filter(|track| growable(track))
            .map(|track| (limit(track) - size(track) - track.item_incurred_increase) / share(track))
            .min_by(f32::total_cmp)
            .unwrap_or(0.0);
        let step = room.min(space / shares);
        for track in tracks.iter_mut().filter(|track| affected(track)) {
            let increase = step * share(track);
            if increase > 0.0
                && size(track) + track.item_incurred_increase + increase <= limit(track) + THRESHOLD
            {
                track.item_incurred_increase += increase;
                space -= increase;
            }
        }
    }
    space
}

/// The largest `fr` that fills `space` without shrinking a flexible track
/// below its base size (§11.7.1).
pub(crate) fn size_of_fr(tracks: &[GridTrack], space: f32) -> f32 {
    if space == 0.0 {
        return 0.0;
    }
    let mut fr = f32::INFINITY;
    // Each restart makes another track inflexible; non-finite input would
    // break that, so the rounds are bounded.
    for _ in 0..=tracks.len() {
        let mut used = 0.0;
        let mut factors = 0.0;
        for track in tracks {
            let factor = track.flex_factor();
            if track.is_flexible() && factor * fr >= track.base_size {
                factors += factor;
            } else {
                used += track.base_size;
            }
        }
        let previous = fr;
        fr = (space - used) / f32::max(factors, 1.0);
        let valid = tracks
            .iter()
            .filter(|track| track.is_flexible())
            .all(|track| {
                let factor = track.flex_factor();
                factor * fr >= track.base_size || factor * previous < track.base_size
            });
        if valid {
            break;
        }
    }
    fr
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::input::{GridLength, MaxTrackBreadth, MinTrackBreadth, TrackSize};

    fn flexible(factor: f32, base: f32) -> GridTrack {
        let mut track = GridTrack::track(TrackSize {
            min: MinTrackBreadth::Auto,
            max: MaxTrackBreadth::Fraction(factor),
        });
        track.base_size = base;
        track
    }

    #[test]
    fn an_fr_skips_tracks_whose_base_size_exceeds_their_share() {
        // 1fr and 1fr over 100px, one with a 70px base: that one is
        // inflexible, leaving 30px for the other.
        let tracks = [flexible(1.0, 70.0), flexible(1.0, 0.0)];
        assert_eq!(size_of_fr(&tracks, 100.0), 30.0);
        let tracks = [flexible(1.0, 10.0), flexible(3.0, 0.0)];
        assert_eq!(size_of_fr(&tracks, 100.0), 25.0);
    }

    #[test]
    fn space_freezes_tracks_at_their_limits() {
        let mut tracks = [
            GridTrack::track(TrackSize::fixed(GridLength::Px(10.0))),
            GridTrack::track(TrackSize::fixed(GridLength::Px(10.0))),
        ];
        tracks[0].growth_limit = 5.0;
        tracks[1].growth_limit = 100.0;
        let left = up_to_limits(
            40.0,
            &mut tracks,
            |_| true,
            |_| 1.0,
            |track| track.base_size,
            |track| track.growth_limit,
        );
        assert_eq!(left, 0.0);
        assert_eq!(tracks[0].item_incurred_increase, 5.0);
        assert_eq!(tracks[1].item_incurred_increase, 35.0);
    }
}
