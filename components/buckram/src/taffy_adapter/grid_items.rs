// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! The grid's view of a layout run: logical and physical conversions,
//! item box models from styles, and items measured through the run.

use css_flow::{Direction, LogicalAxis};
use taffy::{
    AlignItems, AlignItemsKeyword, AlignmentSafety, AvailableSpace, Line, Overflow, Rect,
    RequestedAxis,
};

use super::*;
use crate::BlockDimensions;
use crate::grid::{
    Available, GridItemInput, ItemBox, ItemMeasure, ItemOutput, LinePair, PerAxis, SelfAlignment,
    SelfPosition, SizeQuery,
};

pub(super) fn logical<T>(flow: FlowAxes, width: T, height: T) -> PerAxis<T> {
    if flow.is_horizontal() {
        PerAxis::new(width, height)
    } else {
        PerAxis::new(height, width)
    }
}

pub(super) fn physical<T>(flow: FlowAxes, value: PerAxis<T>) -> taffy::Size<T> {
    let PerAxis { inline, block } = value;
    if flow.is_horizontal() {
        taffy::Size {
            width: inline,
            height: block,
        }
    } else {
        taffy::Size {
            width: block,
            height: inline,
        }
    }
}

pub(super) fn sides<T: Copy>(flow: FlowAxes, physical: PhysicalSides<T>) -> PerAxis<LinePair<T>> {
    let sides = flow.logical_sides(physical);
    PerAxis::new(
        LinePair::new(sides.inline_start, sides.inline_end),
        LinePair::new(sides.block_start, sides.block_end),
    )
}

pub(super) fn rect(sides: PhysicalSides<f32>) -> Rect<f32> {
    Rect {
        left: sides.left,
        right: sides.right,
        top: sides.top,
        bottom: sides.bottom,
    }
}

pub(super) fn available(space: AvailableSpace) -> Available {
    match space {
        AvailableSpace::Definite(size) => Available::Definite(size),
        AvailableSpace::MinContent => Available::MinContent,
        AvailableSpace::MaxContent => Available::MaxContent,
    }
}

pub(super) fn to_taffy(space: Available) -> AvailableSpace {
    match space {
        Available::Definite(size) => AvailableSpace::Definite(size),
        Available::MinContent => AvailableSpace::MinContent,
        Available::MaxContent => AvailableSpace::MaxContent,
    }
}

/// A box's sizing inputs in the grid container's axes.
pub(super) fn item_box(block: &BlockStyle, style: &Style, flow: FlowAxes) -> ItemBox {
    let dimensions =
        |value: BlockDimensions<BlockSizeValue>| logical(flow, value.width, value.height);
    ItemBox {
        size: dimensions(block.size),
        min_size: dimensions(block.min_size),
        max_size: dimensions(block.max_size),
        margin: sides(flow, block.margin),
        padding: sides(flow, block.padding),
        border: sides(flow, block.border),
        box_sizing: block.box_sizing,
        aspect_ratio: style.aspect_ratio.or(block.aspect_ratio).map(|ratio| {
            if flow.is_horizontal() {
                ratio
            } else {
                ratio.recip()
            }
        }),
        replaced: block.replaced || style.item_is_replaced,
        compressible: style.item_is_replaced || style.item_is_compressible_replaced,
        scroll_container: logical(
            flow,
            style.overflow.x.is_scroll_container(),
            style.overflow.y.is_scroll_container(),
        ),
    }
}

/// Space a scroll container keeps for its scrollbars: the vertical bar at
/// the right, or the left in a right-to-left horizontal flow.
pub(super) fn scrollbar_gutters(style: &Style, flow: FlowAxes) -> PerAxis<LinePair<f32>> {
    let bar = |overflow: Overflow| {
        if overflow == Overflow::Scroll {
            style.scrollbar_width
        } else {
            0.0
        }
    };
    let vertical = bar(style.overflow.y);
    let left = flow.is_horizontal() && flow.direction == Direction::Rtl;
    sides(
        flow,
        PhysicalSides {
            top: 0.0,
            right: if left { 0.0 } else { vertical },
            bottom: bar(style.overflow.x),
            left: if left { vertical } else { 0.0 },
        },
    )
}

/// §9.2: a static position aligns as `start`, `center` or `end`.
pub(super) fn static_alignment(alignment: SelfAlignment) -> AlignItems {
    let keyword = match alignment.position {
        SelfPosition::Center => AlignItemsKeyword::Center,
        SelfPosition::End => AlignItemsKeyword::End,
        _ => AlignItemsKeyword::Start,
    };
    let safety = if alignment.safe {
        AlignmentSafety::Safe
    } else {
        AlignmentSafety::Default
    };
    AlignItems { keyword, safety }
}

pub(super) fn logical_rect(area: PerAxis<LinePair<f32>>) -> LogicalRect {
    LogicalRect {
        inline_start: area.inline.start,
        block_start: area.block.start,
        inline_size: (area.inline.end - area.inline.start).max(0.0),
        block_size: (area.block.end - area.block.start).max(0.0),
    }
}

pub(super) fn grid_item(node: &AlgorithmNode) -> GridItemInput {
    node.grid_item.as_deref().cloned().unwrap_or_default()
}

/// The grid's in-flow items, measured through the run.
pub(super) struct Items<'r, 'a> {
    pub(super) run: &'r mut AlgorithmRun<'a>,
    pub(super) flow: FlowAxes,
    pub(super) nodes: Vec<NodeId>,
    pub(super) outputs: Vec<Option<LayoutOutput>>,
}

impl Items<'_, '_> {
    fn input(
        &self,
        item: usize,
        query: SizeQuery,
        run_mode: RunMode,
        axis: RequestedAxis,
    ) -> LayoutInput {
        let node = AlgorithmNodeId::from_taffy(self.nodes[item]);
        let own_flow = self.run.tree.nodes[node.index()].block_style.flow;
        let content_sized = physical(self.flow, query.content_sized);
        LayoutInput {
            run_mode,
            sizing_mode: SizingMode::InherentSize,
            axis,
            known_dimensions: physical(self.flow, query.known),
            // A used inline size is definite for the item's contents however
            // it was found.
            known_dimensions_are_definite: taffy::Size {
                width: own_flow.is_horizontal() || !content_sized.width,
                height: !own_flow.is_horizontal() || !content_sized.height,
            },
            parent_size: physical(self.flow, query.basis),
            available_space: physical(
                self.flow,
                PerAxis::new(
                    to_taffy(query.available.inline),
                    to_taffy(query.available.block),
                ),
            ),
            vertical_margins_are_collapsible: Line::FALSE,
        }
    }
}

impl ItemMeasure for Items<'_, '_> {
    fn measure(&mut self, item: usize, axis: LogicalAxis, query: SizeQuery) -> f32 {
        let horizontal = (axis == LogicalAxis::Inline) == self.flow.is_horizontal();
        let requested = if horizontal {
            RequestedAxis::Horizontal
        } else {
            RequestedAxis::Vertical
        };
        let input = self.input(item, query, RunMode::ComputeSize, requested);
        let size = self.run.compute_child_layout(self.nodes[item], input).size;
        if horizontal { size.width } else { size.height }
    }

    fn layout(&mut self, item: usize, query: SizeQuery) -> ItemOutput {
        let input = self.input(item, query, RunMode::PerformLayout, RequestedAxis::Both);
        let output = self.run.compute_child_layout(self.nodes[item], input);
        let size = logical(self.flow, output.size.width, output.size.height);
        // Taffy reports baselines along y only.
        let baselines = if self.flow.is_horizontal() {
            output.baselines
        } else {
            taffy::Baselines::NONE
        };
        self.outputs[item] = Some(output);
        ItemOutput {
            size,
            first_baseline: baselines.first,
            last_baseline: baselines.last,
        }
    }

    fn calc(&self, slot: crate::grid::CalcSlot, basis: f32) -> f32 {
        self.run
            .tree
            .calc_resolver
            .map_or(0.0, |resolve| resolve(slot.0 as *const (), basis))
    }
}
