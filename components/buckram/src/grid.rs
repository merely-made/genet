// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Buckram's grid formatting context (CSS Grid 2).
//!
//! The algorithm began as a port of Taffy's grid module (MIT; see
//! `LICENSE-TAFFY`), re-typed into the container's inline and block axes:
//! columns are always the inline axis, rows the block axis, and physical
//! directions appear only where a caller maps the result to fragments.

mod align;
mod distribute;
mod explicit;
mod frame;
mod input;
mod intrinsic;
mod item;
mod item_box;
mod layout;
mod lines;
mod measure;
mod names;
mod occupancy;
mod placement;
mod positioned;
mod sizing;
#[cfg(test)]
mod tests;
mod tracks;

pub use align::PlacedItem;
pub use frame::ContainerFrame;
pub use input::{
    CalcSlot, ContentAlignment, ContentPosition, GridAreas, GridAutoFlow, GridContainerInput,
    GridItemInput, GridLength, GridName, GridPlacement, GridTemplate, MaxTrackBreadth,
    MinTrackBreadth, NamedArea, RepeatCount, Repetition, SelfAlignment, SelfPosition,
    TemplateEntry, TrackSize,
};
pub use item::ItemBox;
pub(crate) use layout::resolve_self;
pub use layout::{GridAxis, GridChild, GridLayout, GridOutcome, GridRequest, layout_grid};
pub use lines::{LinePair, MAX_GRID_TRACKS, PerAxis};
pub use measure::{Available, ItemMeasure, ItemOutput, SizeQuery};
pub use positioned::PositionedArea;
