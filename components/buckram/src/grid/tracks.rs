// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// Ported from Taffy's grid module (MIT, Copyright (c) 2018 Visly Inc.,
// Copyright (c) 2026 Taffy Authors); see LICENSE-TAFFY.
// SPDX-License-Identifier: MPL-2.0 AND MIT

//! Tracks and gutters during sizing, and the questions track sizing asks of
//! a sizing function (CSS Grid 2 §11.1).

use super::input::{CalcSlot, GridLength, MaxTrackBreadth, MinTrackBreadth, TrackSize};

/// Resolves a style-engine calc handle against a basis.
pub(crate) type Calc<'a> = &'a dyn Fn(CalcSlot, f32) -> f32;

impl GridLength {
    /// The value against `basis`, or `None` for a percentage without one.
    pub(crate) fn definite(self, basis: Option<f32>, calc: Calc<'_>) -> Option<f32> {
        match self {
            Self::Px(px) => Some(px),
            Self::Percent(fraction) => basis.map(|basis| fraction * basis),
            Self::Calc(slot) => basis.map(|basis| calc(slot, basis)),
        }
    }

    /// A gutter: percentages against an indefinite size are zero.
    pub(crate) fn or_zero(self, basis: Option<f32>, calc: Calc<'_>) -> f32 {
        self.definite(basis, calc).unwrap_or(0.0)
    }
}

impl MinTrackBreadth {
    pub(crate) fn definite(self, basis: Option<f32>, calc: Calc<'_>) -> Option<f32> {
        match self {
            Self::Length(length) => length.definite(basis, calc),
            _ => None,
        }
    }

    pub(crate) fn is_intrinsic(self) -> bool {
        matches!(self, Self::Auto | Self::MinContent | Self::MaxContent)
    }

    pub(crate) fn uses_percentage(self) -> bool {
        matches!(self, Self::Length(length) if length.uses_percentage())
    }

    /// A fixed length that can resolve against `basis`.
    pub(crate) fn has_definite_value(self, basis: Option<f32>) -> bool {
        matches!(self, Self::Length(length) if !length.uses_percentage() || basis.is_some())
    }

    /// `auto`, or a percentage with no basis yet.
    pub(crate) fn behaves_as_auto(self, basis: Option<f32>) -> bool {
        matches!(self, Self::Auto) || (basis.is_none() && self.uses_percentage())
    }

    pub(crate) fn is_min_or_max_content(self) -> bool {
        matches!(self, Self::MinContent | Self::MaxContent)
    }
}

impl MaxTrackBreadth {
    pub(crate) fn definite(self, basis: Option<f32>, calc: Calc<'_>) -> Option<f32> {
        match self {
            Self::Length(length) => length.definite(basis, calc),
            _ => None,
        }
    }

    pub(crate) fn has_definite_value(self, basis: Option<f32>) -> bool {
        matches!(self, Self::Length(length) if !length.uses_percentage() || basis.is_some())
    }

    /// A fixed size or a `fit-content()` limit.
    pub(crate) fn definite_limit(self, basis: Option<f32>, calc: Calc<'_>) -> Option<f32> {
        match self {
            Self::FitContent(limit) => limit.definite(basis, calc),
            other => other.definite(basis, calc),
        }
    }

    pub(crate) fn fit_content_limit(self, basis: Option<f32>, calc: Calc<'_>) -> Option<f32> {
        match self {
            Self::FitContent(limit) => limit.definite(basis, calc),
            _ => None,
        }
    }

    pub(crate) fn is_intrinsic(self) -> bool {
        matches!(
            self,
            Self::Auto | Self::MinContent | Self::MaxContent | Self::FitContent(_)
        )
    }

    /// `auto`, `max-content` and `fit-content()` act as max-content (§11.3).
    pub(crate) fn is_max_content_alike(self) -> bool {
        matches!(self, Self::Auto | Self::MaxContent | Self::FitContent(_))
    }

    pub(crate) fn is_max_or_fit_content(self) -> bool {
        matches!(self, Self::MaxContent | Self::FitContent(_))
    }

    pub(crate) fn is_fraction(self) -> bool {
        matches!(self, Self::Fraction(_))
    }

    pub(crate) fn uses_percentage(self) -> bool {
        match self {
            Self::Length(length) | Self::FitContent(length) => length.uses_percentage(),
            _ => false,
        }
    }
}

impl TrackSize {
    /// Whether either function is a length (CSS Grid 2 §7.2.3.2, a
    /// `<fixed-size>` for `auto-fill` and `auto-fit`).
    pub(crate) fn has_fixed_component(self) -> bool {
        matches!(self.min, MinTrackBreadth::Length(_))
            || matches!(self.max, MaxTrackBreadth::Length(_))
    }

    /// For auto-repeat counting: the max function if definite, floored by
    /// a definite min, else the min (§7.2.3.2).
    pub(crate) fn repeat_size(self, basis: Option<f32>, calc: Calc<'_>) -> f32 {
        let max = self.max.definite(basis, calc);
        let min = self.min.definite(basis, calc);
        match (max, min) {
            (Some(max), Some(min)) => max.max(min),
            (Some(max), None) => max,
            (None, min) => min.unwrap_or(0.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TrackKind {
    Track,
    Gutter,
}

/// A track or gutter while sizing. Even indices of a track vector are
/// gutters (lines), odd indices tracks.
#[derive(Clone, Debug)]
pub(crate) struct GridTrack {
    pub kind: TrackKind,
    /// A collapsed `auto-fit` track or gutter, and the grid's edge lines.
    pub is_collapsed: bool,
    pub min: MinTrackBreadth,
    pub max: MaxTrackBreadth,
    /// Distance from the grid container's content-box start.
    pub offset: f32,
    pub base_size: f32,
    /// May be infinite while sizing.
    pub growth_limit: f32,
    /// Extra space content alignment adds to an item's area estimate.
    pub content_alignment_adjustment: f32,
    pub item_incurred_increase: f32,
    pub base_size_planned_increase: f32,
    pub growth_limit_planned_increase: f32,
    pub infinitely_growable: bool,
    /// The resolved `fit-content()` limit, or infinity.
    pub fit_content_limit: f32,
}

impl GridTrack {
    fn with_kind(kind: TrackKind, min: MinTrackBreadth, max: MaxTrackBreadth) -> Self {
        Self {
            kind,
            is_collapsed: false,
            min,
            max,
            offset: 0.0,
            base_size: 0.0,
            growth_limit: 0.0,
            content_alignment_adjustment: 0.0,
            item_incurred_increase: 0.0,
            base_size_planned_increase: 0.0,
            growth_limit_planned_increase: 0.0,
            infinitely_growable: false,
            fit_content_limit: f32::INFINITY,
        }
    }

    pub(crate) fn track(size: TrackSize) -> Self {
        Self::with_kind(TrackKind::Track, size.min, size.max)
    }

    pub(crate) fn gutter(size: GridLength) -> Self {
        Self::with_kind(
            TrackKind::Gutter,
            MinTrackBreadth::Length(size),
            MaxTrackBreadth::Length(size),
        )
    }

    /// Treat as absent: both functions become a fixed zero.
    pub(crate) fn collapse(&mut self) {
        self.is_collapsed = true;
        self.min = MinTrackBreadth::Length(GridLength::ZERO);
        self.max = MaxTrackBreadth::Length(GridLength::ZERO);
        self.fit_content_limit = f32::INFINITY;
    }

    pub(crate) fn is_flexible(&self) -> bool {
        self.max.is_fraction()
    }

    pub(crate) fn uses_percentage(&self) -> bool {
        self.min.uses_percentage() || self.max.uses_percentage()
    }

    pub(crate) fn has_intrinsic_sizing_function(&self) -> bool {
        self.min.is_intrinsic() || self.max.is_intrinsic()
    }

    pub(crate) fn resolve_fit_content_limit(&mut self, basis: Option<f32>, calc: Calc<'_>) {
        self.fit_content_limit = self
            .max
            .fit_content_limit(basis, calc)
            .unwrap_or(f32::INFINITY);
    }

    pub(crate) fn fit_content_limited_growth_limit(&self) -> f32 {
        self.growth_limit.min(self.fit_content_limit)
    }

    pub(crate) fn flex_factor(&self) -> f32 {
        match self.max {
            MaxTrackBreadth::Fraction(factor) => factor,
            _ => 0.0,
        }
    }
}
