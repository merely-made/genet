// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Buckram's grid formatting context inside a layout run: items measure
//! through the run, and the logical result maps to physical layouts and
//! out-of-flow candidates through the container's flow.

use std::slice;

use css_flow::LogicalAxis;
use taffy::{
    AvailableSpace, AxisStaticPosition, CoreStyle, Display, Line, OofCandidate, OofCandidates,
    OofPositioningArea, Overflow, Point, Position, RequestedAxis, compute_oof_layout_for_area,
};

use super::grid_items::*;
use super::*;
use crate::PhysicalSide;
use crate::grid::{
    ContainerFrame, GridChild, GridItemInput, GridLayout, GridOutcome, GridRequest, LinePair,
    PerAxis, layout_grid, resolve_self,
};

impl AlgorithmCore {
    /// The physical grid area of `child` in the grid `container`, from the
    /// container's border-box origin (CSS Grid 2 §9.1).
    fn grid_area_rect(&self, container: usize, child: AlgorithmNodeId) -> Option<PhysicalRect> {
        let node = &self.nodes[container];
        let layout = node.grid_layout.as_deref()?;
        let area = layout.positioned_area(&grid_item(&self.nodes[child.index()]).placement);
        let flow = node.block_style.flow;
        let size = physical(flow, layout.size);
        Some(flow.physical_rect(
            logical_rect(area.area),
            PhysicalSize {
                width: size.width,
                height: size.height,
            },
        ))
    }
}

impl<Context, Source> AlgorithmTree<Context, Source> {
    /// Give a grid container node its grid properties.
    pub fn set_grid_container(&mut self, id: AlgorithmNodeId, input: crate::GridContainerInput) {
        self.nodes[id.index()].grid_container = Some(Box::new(input));
    }

    /// Give a node its grid-item properties: placement and self-alignment.
    pub fn set_grid_item(&mut self, id: AlgorithmNodeId, input: GridItemInput) {
        self.nodes[id.index()].grid_item = Some(Box::new(input));
    }

    /// A grid container's result after layout.
    pub fn grid_layout(&self, id: AlgorithmNodeId) -> Option<&GridLayout> {
        self.nodes[id.index()].grid_layout.as_deref()
    }

    /// The grid area of this direct absolutely positioned child, before its
    /// insets and self-alignment apply, as a physical rectangle from the
    /// grid container's border-box origin.
    pub fn grid_positioned_area(&self, id: AlgorithmNodeId) -> Option<PhysicalRect> {
        let parent = self.nodes[id.index()].parent?;
        if self.nodes[parent.index()].kind != AlgorithmKind::Grid
            || self.nodes[id.index()].style.position != Position::Absolute
        {
            return None;
        }
        self.core.grid_area_rect(parent.index(), id)
    }
}

impl AlgorithmRun<'_> {
    pub(in crate::taffy_adapter) fn compute_owned_grid_layout(
        &mut self,
        node_id: NodeId,
        inputs: LayoutInput,
    ) -> LayoutOutput {
        let index = AlgorithmNodeId::from_taffy(node_id).index();
        let container = self.tree.nodes[index]
            .grid_container
            .take()
            .unwrap_or_default();
        let output = self.inside_grid(|run| run.grid_with_input(node_id, &container, inputs));
        self.tree.nodes[index].grid_container = Some(container);
        output
    }

    fn grid_with_input(
        &mut self,
        node_id: NodeId,
        container: &crate::GridContainerInput,
        inputs: LayoutInput,
    ) -> LayoutOutput {
        let index = AlgorithmNodeId::from_taffy(node_id).index();
        let node = &self.tree.nodes[index];
        let flow = node.block_style.flow;
        let frame = ContainerFrame {
            boxed: item_box(&node.block_style, &node.style, flow),
            // Padding percentages resolve against the containing block's
            // inline size, in its own writing mode.
            padding_basis: if node.block_style.containing_flow.is_horizontal() {
                inputs.parent_size.width
            } else {
                inputs.parent_size.height
            },
            parent: logical(flow, inputs.parent_size.width, inputs.parent_size.height),
            known: logical(
                flow,
                inputs.known_dimensions.width,
                inputs.known_dimensions.height,
            ),
            available: logical(
                flow,
                available(inputs.available_space.width),
                available(inputs.available_space.height),
            ),
            use_preferred_size: inputs.sizing_mode == SizingMode::InherentSize,
            scrollbar: scrollbar_gutters(&node.style, flow),
            size_containment: logical(
                flow,
                node.block_style.size_containment.width,
                node.block_style.size_containment.height,
            ),
        };
        let children = node.children.clone();
        let is_hidden = |node: &AlgorithmNode| {
            node.kind == AlgorithmKind::Hidden || node.style.display == Display::None
        };
        // Order-modified document order (CSS Display 3 §3.1).
        let mut in_flow: Vec<AlgorithmNodeId> = children
            .iter()
            .copied()
            .filter(|child| {
                let node = &self.tree.nodes[child.index()];
                !is_hidden(node) && node.style.position != Position::Absolute
            })
            .collect();
        in_flow.sort_by_key(|child| self.tree.nodes[child.index()].style.order);
        let inputs_by_item: Vec<GridItemInput> = in_flow
            .iter()
            .map(|child| grid_item(&self.tree.nodes[child.index()]))
            .collect();
        let grid_children: Vec<GridChild<'_>> = in_flow
            .iter()
            .zip(&inputs_by_item)
            .map(|(child, input)| {
                let node = &self.tree.nodes[child.index()];
                GridChild {
                    input,
                    boxed: item_box(&node.block_style, &node.style, flow),
                }
            })
            .collect();
        let request = match inputs.run_mode {
            RunMode::ComputeSize => GridRequest::Size {
                inline_only: matches!(
                    (inputs.axis, flow.is_horizontal()),
                    (RequestedAxis::Horizontal, true) | (RequestedAxis::Vertical, false)
                ),
            },
            _ => GridRequest::Layout,
        };
        let mut items = Items {
            run: self,
            flow,
            nodes: in_flow.iter().map(|child| child.into_taffy()).collect(),
            outputs: in_flow.iter().map(|_| None).collect(),
        };
        let outcome = layout_grid(container, &frame, &grid_children, &mut items, request);
        let outputs = items.outputs;
        match outcome {
            GridOutcome::Size(size) => LayoutOutput::from_outer_size(physical(flow, size)),
            GridOutcome::Layout(layout) => {
                self.finish_grid(node_id, container, layout, &children, &in_flow, outputs)
            },
        }
    }

    /// Write each child's layout and collect out-of-flow candidates in
    /// document order.
    fn finish_grid(
        &mut self,
        node_id: NodeId,
        container: &crate::GridContainerInput,
        layout: GridLayout,
        children: &[AlgorithmNodeId],
        in_flow: &[AlgorithmNodeId],
        mut outputs: Vec<Option<LayoutOutput>>,
    ) -> LayoutOutput {
        let index = AlgorithmNodeId::from_taffy(node_id).index();
        let flow = self.tree.nodes[index].block_style.flow;
        let size = physical(flow, layout.size);
        let container_size = PhysicalSize {
            width: size.width,
            height: size.height,
        };
        let mut bubbled: Vec<OofCandidates> =
            in_flow.iter().map(|_| OofCandidates::new()).collect();
        for placed in &layout.items {
            let child = in_flow[placed.index];
            let mut output = outputs[placed.index].take().unwrap_or(LayoutOutput::HIDDEN);
            let place = |offset: PerAxis<f32>| {
                flow.physical_rect(
                    logical_rect(PerAxis::new(
                        LinePair::new(offset.inline, offset.inline + placed.size.inline),
                        LinePair::new(offset.block, offset.block + placed.size.block),
                    )),
                    container_size,
                )
            };
            let border_box = place(placed.offset);
            let node = &self.tree.nodes[child.index()];
            let basis = placed.area.inline.end - placed.area.inline.start;
            let padding = node
                .block_style
                .padding
                .map(|length| length.px + length.percentage * basis);
            let margin = flow.physical_sides(LogicalSides {
                inline_start: placed.margin.inline.start,
                inline_end: placed.margin.inline.end,
                block_start: placed.margin.block.start,
                block_end: placed.margin.block.end,
            });
            let bar = |overflow: Overflow| {
                if overflow == Overflow::Scroll {
                    node.style.scrollbar_width
                } else {
                    0.0
                }
            };
            let item_layout = Layout {
                order: placed.index as u32,
                location: Point {
                    x: border_box.x,
                    y: border_box.y,
                },
                static_location: Point {
                    x: border_box.x,
                    y: border_box.y,
                },
                size: taffy::Size {
                    width: border_box.width,
                    height: border_box.height,
                },
                scrollbar_size: taffy::Size {
                    width: bar(node.style.overflow.y),
                    height: bar(node.style.overflow.x),
                },
                border: rect(node.block_style.border),
                padding: rect(padding),
                margin: rect(margin),
                ..Layout::new()
            };
            self.set_unrounded_layout(child.into_taffy(), &item_layout);
            let mut candidates = output.oof_candidates.take();
            candidates.translate(item_layout.location);
            bubbled[placed.index] = candidates;
        }

        let mut candidates = OofCandidates::new();
        let mut order = in_flow.len() as u32;
        for &child in children {
            if let Some(item) = in_flow.iter().position(|placed| *placed == child) {
                candidates.append(&mut bubbled[item]);
                continue;
            }
            let node = &self.tree.nodes[child.index()];
            if node.kind == AlgorithmKind::Hidden || node.style.display == Display::None {
                self.set_unrounded_layout(child.into_taffy(), &Layout::with_order(order));
                self.compute_child_layout(
                    child.into_taffy(),
                    LayoutInput {
                        run_mode: RunMode::PerformLayout,
                        sizing_mode: SizingMode::InherentSize,
                        axis: RequestedAxis::Both,
                        known_dimensions: taffy::Size::NONE,
                        known_dimensions_are_definite: taffy::Size {
                            width: true,
                            height: true,
                        },
                        parent_size: taffy::Size::NONE,
                        available_space: taffy::Size {
                            width: AvailableSpace::MaxContent,
                            height: AvailableSpace::MaxContent,
                        },
                        vertical_margins_are_collapsible: Line::FALSE,
                    },
                );
                order += 1;
                continue;
            }
            candidates.push(self.static_candidate(
                child,
                order,
                container,
                &layout,
                flow,
                container_size,
            ));
            order += 1;
        }

        let mut output = LayoutOutput::from_outer_size(size);
        if flow.is_horizontal() {
            output.baselines.first = layout.first_baseline;
        }
        output.oof_candidates = candidates;
        let padding_box = flow.physical_rect(logical_rect(layout.padding_box), container_size);
        output.oof_positioning_area = Some(OofPositioningArea {
            size: taffy::Size {
                width: padding_box.width,
                height: padding_box.height,
            },
            offset: Point {
                x: padding_box.x,
                y: padding_box.y,
            },
        });
        self.tree.nodes[index].grid_layout = Some(Box::new(layout));
        output
    }

    /// CSS Grid 2 §9.2: the static position aligns the box in the grid's
    /// content box, or in its grid area when the grid also generates its
    /// containing block.
    fn static_candidate(
        &self,
        child: AlgorithmNodeId,
        order: u32,
        container: &crate::GridContainerInput,
        layout: &GridLayout,
        flow: FlowAxes,
        container_size: PhysicalSize,
    ) -> OofCandidate {
        let node = &self.tree.nodes[child.index()];
        let input = grid_item(node);
        let area = if node.grid_static_position_uses_grid_area {
            layout.positioned_area(&input.placement).area
        } else {
            layout.content_box
        };
        let alignment = PerAxis::new(
            resolve_self(input.alignment.inline, container.items_alignment.inline),
            resolve_self(input.alignment.block, container.items_alignment.block),
        );
        let area = flow.physical_rect(logical_rect(area), container_size);
        let (x_axis, y_axis) = if flow.is_horizontal() {
            (LogicalAxis::Inline, LogicalAxis::Block)
        } else {
            (LogicalAxis::Block, LogicalAxis::Inline)
        };
        let start_side = |axis: LogicalAxis| match axis {
            LogicalAxis::Inline => flow.inline_start(),
            LogicalAxis::Block => flow.block_start(),
        };
        OofCandidate {
            node: child.into_taffy(),
            order,
            position: node.style.position,
            static_position: Point {
                x: AxisStaticPosition::from_alignment(
                    static_alignment(alignment.copied(x_axis)),
                    Line {
                        start: area.x,
                        end: area.x + area.width,
                    },
                    start_side(x_axis) == PhysicalSide::Right,
                ),
                y: AxisStaticPosition::from_alignment(
                    static_alignment(alignment.copied(y_axis)),
                    Line {
                        start: area.y,
                        end: area.y + area.height,
                    },
                    start_side(y_axis) == PhysicalSide::Bottom,
                ),
            },
        }
    }

    /// The out-of-flow pass for a grid container: each claimed box resolves
    /// its insets against its own grid area (§9.1).
    pub(in crate::taffy_adapter) fn compute_grid_oof_layout(
        &mut self,
        node_id: NodeId,
        output: &mut LayoutOutput,
    ) {
        let Some(fallback) = output.oof_positioning_area else {
            return;
        };
        if output.oof_candidates.is_empty() {
            self.clear_hoisted_children(node_id);
            return;
        }
        let index = AlgorithmNodeId::from_taffy(node_id).index();
        let style = self.get_core_container_style(node_id);
        let direction = style.direction();
        let claims = style.is_containing_block();
        let candidates = output.oof_candidates.take();
        let mut hoisted = Vec::new();
        let mut unclaimed = OofCandidates::new();
        for candidate in &candidates {
            let area = self
                .tree
                .grid_area_rect(index, AlgorithmNodeId::from_taffy(candidate.node))
                .map_or(fallback, |area| OofPositioningArea {
                    size: taffy::Size {
                        width: area.width,
                        height: area.height,
                    },
                    offset: Point {
                        x: area.x,
                        y: area.y,
                    },
                });
            let mut result = self.inside_grid(|run| {
                compute_oof_layout_for_area(
                    run,
                    node_id,
                    slice::from_ref(candidate),
                    area,
                    direction,
                    claims,
                )
            });
            hoisted.append(&mut result.hoisted);
            unclaimed.append(&mut result.unclaimed);
        }
        self.clear_hoisted_children(node_id);
        self.add_hoisted_children(node_id, &hoisted);
        output.oof_candidates = unclaimed;
    }
}
