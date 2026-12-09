// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! What a grid container and its items tell the grid formatting context,
//! in grid axes: columns are the container's inline axis, rows its block
//! axis (CSS Grid 2 §7). The style engine fills these; Buckram owns them.

use std::sync::Arc;

use crate::LogicalAxis;

use super::lines::{LinePair, PerAxis};

/// A line or area name.
pub type GridName = Arc<str>;

/// A length that may depend on the grid container's size in its axis.
/// `Calc` is a style-engine handle resolved through the tree's calc
/// resolver against a basis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GridLength {
    Px(f32),
    /// A fraction: 0.5 is 50%.
    Percent(f32),
    Calc(CalcSlot),
}

impl GridLength {
    pub const ZERO: Self = Self::Px(0.0);

    pub fn uses_percentage(self) -> bool {
        !matches!(self, Self::Px(_))
    }
}

/// An opaque calc handle owned by the style engine.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct CalcSlot(pub usize);

/// The minimum track sizing function (CSS Grid 2 §7.2.4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MinTrackBreadth {
    Auto,
    MinContent,
    MaxContent,
    Length(GridLength),
}

/// The maximum track sizing function.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MaxTrackBreadth {
    Auto,
    MinContent,
    MaxContent,
    Length(GridLength),
    /// A flexible length in `fr`.
    Fraction(f32),
    /// `fit-content(<length-percentage>)`.
    FitContent(GridLength),
}

/// One track's minimum and maximum sizing functions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackSize {
    pub min: MinTrackBreadth,
    pub max: MaxTrackBreadth,
}

impl TrackSize {
    pub const AUTO: Self = Self {
        min: MinTrackBreadth::Auto,
        max: MaxTrackBreadth::Auto,
    };

    pub const fn fixed(length: GridLength) -> Self {
        Self {
            min: MinTrackBreadth::Length(length),
            max: MaxTrackBreadth::Length(length),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RepeatCount {
    Count(u16),
    AutoFill,
    AutoFit,
}

/// `repeat()`: its tracks and the names around them, one name set per gap,
/// both edges included (`line_names.len() == tracks.len() + 1`).
#[derive(Clone, Debug, PartialEq)]
pub struct Repetition {
    pub count: RepeatCount,
    pub tracks: Box<[TrackSize]>,
    pub line_names: Box<[Box<[GridName]>]>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TemplateEntry {
    Track(TrackSize),
    Repeat(Repetition),
}

/// An explicit track list, `none` when empty, with one name set per gap
/// between entries, both edges included (`line_names.len() ==
/// entries.len() + 1`, or empty when nothing is named).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridTemplate {
    pub entries: Box<[TemplateEntry]>,
    pub line_names: Box<[Box<[GridName]>]>,
}

impl GridTemplate {
    pub fn names_before(&self, entry: usize) -> &[GridName] {
        self.line_names.get(entry).map_or(&[], |names| names)
    }

    pub fn auto_repetition(&self) -> Option<&Repetition> {
        self.entries.iter().find_map(|entry| match entry {
            TemplateEntry::Repeat(repeat)
                if matches!(repeat.count, RepeatCount::AutoFill | RepeatCount::AutoFit) =>
            {
                Some(repeat)
            },
            _ => None,
        })
    }
}

/// A named area of `grid-template-areas`, in CSS line numbers (1-based).
#[derive(Clone, Debug, PartialEq)]
pub struct NamedArea {
    pub name: GridName,
    pub columns: LinePair<u16>,
    pub rows: LinePair<u16>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridAreas {
    pub areas: Box<[NamedArea]>,
    pub column_count: u16,
    pub row_count: u16,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum GridAutoFlow {
    #[default]
    Row,
    Column,
    RowDense,
    ColumnDense,
}

impl GridAutoFlow {
    /// The axis auto-placement advances along first: a row flow fills a
    /// row's columns.
    pub const fn primary_axis(self) -> LogicalAxis {
        match self {
            Self::Row | Self::RowDense => LogicalAxis::Inline,
            Self::Column | Self::ColumnDense => LogicalAxis::Block,
        }
    }

    pub const fn is_dense(self) -> bool {
        matches!(self, Self::RowDense | Self::ColumnDense)
    }
}

/// One of `grid-row-start` and its siblings (CSS Grid 2 §8.3).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum GridPlacement {
    #[default]
    Auto,
    /// A CSS line number; 0 behaves as `auto`.
    Line(i16),
    /// `<integer>? <custom-ident>`; 0 means the first line of that name.
    NamedLine(GridName, i16),
    Span(u16),
    NamedSpan(GridName, u16),
}

impl GridPlacement {
    pub fn is_named(&self) -> bool {
        matches!(self, Self::NamedLine(..) | Self::NamedSpan(..))
    }
}

/// The grid-specific style of a grid container.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridContainerInput {
    /// `grid-template-columns` and `grid-template-rows`.
    pub templates: PerAxis<GridTemplate>,
    /// `grid-auto-columns` and `grid-auto-rows`; empty means `auto`.
    pub auto_tracks: PerAxis<Box<[TrackSize]>>,
    pub areas: Option<GridAreas>,
    pub auto_flow: GridAutoFlow,
    /// `column-gap` and `row-gap`; `normal` is zero.
    pub gaps: PerAxis<GridLength>,
    /// `justify-content` inline, `align-content` block.
    pub content_alignment: PerAxis<ContentAlignment>,
    /// `justify-items` inline, `align-items` block; `Auto` reads as `Normal`.
    pub items_alignment: PerAxis<SelfAlignment>,
}

/// Where `justify-content` or `align-content` puts the grid's tracks, in
/// the container's own axis: start is the inline-start or block-start edge.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ContentPosition {
    #[default]
    Normal,
    Start,
    End,
    Center,
    Stretch,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ContentAlignment {
    pub position: ContentPosition,
    /// `safe`: overflow falls back to start.
    pub safe: bool,
}

/// `justify-self`/`align-self` and the container's `*-items`, in the
/// container's axes. `self-start` and `self-end` arrive already mapped to
/// `Start` or `End` against the item's own writing mode.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SelfPosition {
    /// Defer to the container's `*-items`.
    #[default]
    Auto,
    Normal,
    Start,
    End,
    Center,
    Stretch,
    Baseline,
    LastBaseline,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SelfAlignment {
    pub position: SelfPosition,
    pub safe: bool,
}

impl Default for GridLength {
    fn default() -> Self {
        Self::ZERO
    }
}

/// A grid item's placement: `grid-column-*` inline, `grid-row-*` block.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridItemInput {
    pub placement: PerAxis<LinePair<GridPlacement>>,
    /// `justify-self` inline, `align-self` block.
    pub alignment: PerAxis<SelfAlignment>,
}
