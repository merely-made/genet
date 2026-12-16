// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! What the grid asks of its items' own formatting, in the container's
//! axes. The caller owns the items and maps each question to the item's
//! writing mode and its layout engine.

use css_flow::LogicalAxis;

use super::input::CalcSlot;
use super::lines::PerAxis;

/// The space offered to an item in one axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Available {
    Definite(f32),
    MinContent,
    MaxContent,
}

impl Available {
    pub fn definite(self) -> Option<f32> {
        match self {
            Self::Definite(size) => Some(size),
            _ => None,
        }
    }
}

/// One sizing question about an item's border box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SizeQuery {
    /// Sizes already fixed.
    pub known: PerAxis<Option<f32>>,
    /// The containing block (the grid area), for percentages.
    pub basis: PerAxis<Option<f32>>,
    pub available: PerAxis<Available>,
    /// Known sizes measured from content. Percentages inside the item do
    /// not resolve against such a size in the item's own block axis.
    pub content_sized: PerAxis<bool>,
}

/// An item laid out at its final size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ItemOutput {
    /// The border-box size.
    pub size: PerAxis<f32>,
    /// The first and last baselines in the block axis, from the border
    /// box's block-start edge.
    pub first_baseline: Option<f32>,
    pub last_baseline: Option<f32>,
}

/// The item side of grid layout. `item` indexes the caller's item list.
pub trait ItemMeasure {
    /// The item's border-box size in `axis`.
    fn measure(&mut self, item: usize, axis: LogicalAxis, query: SizeQuery) -> f32;

    /// Lay the item out, recording the result for the caller to place.
    fn layout(&mut self, item: usize, query: SizeQuery) -> ItemOutput;

    /// Resolve a style-engine calc handle against `basis`.
    fn calc(&self, slot: CalcSlot, basis: f32) -> f32;
}
