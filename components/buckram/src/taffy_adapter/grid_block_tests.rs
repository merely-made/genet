// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Block containers as grid items, formatted by Buckram.

use taffy::prelude::{Dimension, Style};

use super::*;
use crate::{
    BlockDimensions, Direction, GridContainerInput, GridItemInput, GridLength, GridPlacement,
    GridTemplate, LinePair, PerAxis, SelfAlignment, SelfPosition, TemplateEntry, TrackSize,
    WritingMode,
};

type Tree = AlgorithmTree<(), u8>;

const LTR: FlowAxes = FlowAxes::HORIZONTAL_LTR;

fn px(value: f32) -> BlockSizeValue {
    BlockSizeValue::Length(FlowLength::px(value))
}

fn percent(value: f32) -> BlockSizeValue {
    BlockSizeValue::Length(FlowLength {
        px: 0.0,
        percentage: value,
    })
}

fn vertical() -> FlowAxes {
    FlowAxes::new(WritingMode::VerticalRl, Direction::Ltr)
}

fn style(
    flow: FlowAxes,
    containing_flow: FlowAxes,
    width: BlockSizeValue,
    height: BlockSizeValue,
) -> BlockStyle {
    BlockStyle {
        flow,
        containing_flow,
        size: BlockDimensions::new(width, height),
        ..BlockStyle::default()
    }
}

fn block(tree: &mut Tree, style: BlockStyle, children: &[AlgorithmNodeId]) -> AlgorithmNodeId {
    tree.new_with_children_and_block_style(
        AlgorithmKind::Block,
        style,
        Style::default(),
        children,
        0,
    )
}

/// A 200 by 100 horizontal grid with the given fixed columns and rows.
fn grid(tree: &mut Tree, columns: &[f32], rows: &[f32], items: &[AlgorithmNodeId]) {
    let template = |sizes: &[f32]| GridTemplate {
        entries: sizes
            .iter()
            .map(|size| TemplateEntry::Track(TrackSize::fixed(GridLength::Px(*size))))
            .collect(),
        line_names: Box::new([]),
    };
    let root = tree.new_with_children_and_block_style(
        AlgorithmKind::Grid,
        style(LTR, LTR, px(200.0), px(100.0)),
        Style {
            size: taffy::Size {
                width: Dimension::length(200.0),
                height: Dimension::length(100.0),
            },
            ..Style::default()
        },
        items,
        0,
    );
    let templates = PerAxis::new(template(columns), template(rows));
    tree.set_grid_container(
        root,
        GridContainerInput {
            templates,
            ..GridContainerInput::default()
        },
    );
    tree.compute_layout_with_measure(
        root,
        AlgorithmSize::new(
            AlgorithmAvailableSpace::Definite(200.0),
            AlgorithmAvailableSpace::Definite(100.0),
        ),
        |_, _, _, _: Option<&mut ()>, _| AlgorithmSize::new(0.0, 0.0),
    );
}

/// Align an item at the start of its area in both axes.
fn start(tree: &mut Tree, item: AlgorithmNodeId) {
    let start = SelfAlignment {
        position: SelfPosition::Start,
        ..SelfAlignment::default()
    };
    tree.set_grid_item(
        item,
        GridItemInput {
            alignment: PerAxis::new(start, start),
            ..GridItemInput::default()
        },
    );
}

fn rect(tree: &Tree, node: AlgorithmNodeId) -> (f32, f32, f32, f32) {
    let layout = tree.layout(node);
    (layout.x, layout.y, layout.width, layout.height)
}

#[track_caller]
fn assert_buckram(tree: &Tree, node: AlgorithmNodeId) {
    assert_eq!(
        (tree.block_algorithm(node), tree.block_deferral(node)),
        (Some(BlockAlgorithm::Buckram), None)
    );
}

#[test]
fn stretched_item_is_a_formatting_context_of_its_area() {
    let mut tree = Tree::new();
    let mut child = style(LTR, LTR, BlockSizeValue::Auto, px(10.0));
    child.margin.top = FlowLengthAuto::Value(FlowLength::px(7.0));
    let child = block(&mut tree, child, &[]);
    let auto = style(LTR, LTR, BlockSizeValue::Auto, BlockSizeValue::Auto);
    let item = block(&mut tree, auto, &[child]);
    grid(&mut tree, &[80.0], &[50.0], &[item]);

    assert_buckram(&tree, item);
    assert_eq!(rect(&tree, item), (0.0, 0.0, 80.0, 50.0));
    // The child's margin stays inside the item.
    assert_eq!(rect(&tree, child), (0.0, 7.0, 80.0, 10.0));
}

#[test]
fn unstretched_item_takes_its_content_inline_size() {
    let mut tree = Tree::new();
    let child = block(&mut tree, style(LTR, LTR, px(30.0), px(10.0)), &[]);
    let mut floated = style(LTR, LTR, BlockSizeValue::Auto, BlockSizeValue::Auto);
    floated.padding.left = FlowLength {
        px: 0.0,
        percentage: 0.1,
    };
    // Neither applies to a grid item.
    floated.float = FloatSide::Right;
    floated.shrink_to_fit = true;
    let item = block(&mut tree, floated, &[child]);
    start(&mut tree, item);
    grid(&mut tree, &[80.0], &[50.0], &[item]);

    assert_buckram(&tree, item);
    assert_eq!(rect(&tree, item), (0.0, 0.0, 38.0, 10.0));
    assert_eq!(rect(&tree, child), (8.0, 0.0, 30.0, 10.0));
}

#[test]
fn vertical_item_sizes_in_its_own_flow() {
    let mut tree = Tree::new();
    let flow = vertical();
    let children = [
        block(&mut tree, style(flow, flow, px(10.0), px(40.0)), &[]),
        block(&mut tree, style(flow, flow, px(20.0), px(25.0)), &[]),
    ];
    let auto = style(flow, LTR, BlockSizeValue::Auto, BlockSizeValue::Auto);
    let item = block(&mut tree, auto, &children);
    start(&mut tree, item);
    grid(&mut tree, &[], &[], &[item]);

    assert_buckram(&tree, item);
    // Blocks stack from the right, and the longest line sets the height.
    assert_eq!(rect(&tree, item), (0.0, 0.0, 30.0, 40.0));
    assert_eq!(rect(&tree, children[0]), (20.0, 0.0, 10.0, 40.0));
    assert_eq!(rect(&tree, children[1]), (0.0, 0.0, 20.0, 25.0));
}

#[test]
fn percentage_heights_need_a_definite_item_height() {
    for (height, expected) in [
        (BlockSizeValue::Auto, 25.0),
        (BlockSizeValue::MinContent, 10.0),
    ] {
        let mut tree = Tree::new();
        let inner = block(
            &mut tree,
            style(LTR, LTR, BlockSizeValue::Auto, px(10.0)),
            &[],
        );
        let half = style(LTR, LTR, BlockSizeValue::Auto, percent(0.5));
        let child = block(&mut tree, half, &[inner]);
        let item = block(
            &mut tree,
            style(LTR, LTR, BlockSizeValue::Auto, height),
            &[child],
        );
        grid(&mut tree, &[80.0], &[50.0], &[item]);

        assert_buckram(&tree, item);
        assert_eq!(rect(&tree, child), (0.0, 0.0, 80.0, expected), "{height:?}");
    }
}

/// Lay `target` out, size it at another width, then repeat the layout.
fn layout_query_layout(tree: &mut Tree, target: AlgorithmNodeId) {
    use taffy::{
        AvailableSpace, LayoutInput, LayoutPartialTree, RequestedAxis, RunMode, SizingMode,
    };

    let mut measure = |_: AlgorithmSize<Option<f32>>,
                       _: AlgorithmSize<AlgorithmAvailableSpace>,
                       _: AlgorithmNodeId,
                       _: Option<&FloatLineConstraints>,
                       _: bool| {
        (
            AlgorithmSize::new(0.0, 0.0),
            crate::ColumnLineMeasure::default(),
        )
    };
    let mut run = AlgorithmRun {
        tree: &mut tree.core,
        measure: &mut measure,
        line_constraints: None,
        nested_float_state: None,
        resolved_shrink_to_fit: None,
        fixed_leaf_intrinsics_enabled: false,
        record_column_lines: false,
        column_block_limit: None,
        column_block_start: 0.0,
    };
    let mut ask = |run_mode, axis, width| {
        run.compute_child_layout(
            target.into_taffy(),
            LayoutInput {
                run_mode,
                sizing_mode: SizingMode::InherentSize,
                axis,
                known_dimensions: taffy::Size {
                    width: Some(width),
                    height: None,
                },
                known_dimensions_are_definite: taffy::Size {
                    width: true,
                    height: true,
                },
                parent_size: taffy::Size {
                    width: Some(200.0),
                    height: None,
                },
                available_space: taffy::Size {
                    width: AvailableSpace::Definite(200.0),
                    height: AvailableSpace::MaxContent,
                },
                vertical_margins_are_collapsible: taffy::Line::FALSE,
            },
        );
    };
    ask(RunMode::PerformLayout, RequestedAxis::Both, 80.0);
    ask(RunMode::ComputeSize, RequestedAxis::Vertical, 50.0);
    ask(RunMode::PerformLayout, RequestedAxis::Both, 80.0);
}

#[test]
fn a_size_query_does_not_leave_its_rectangles_behind() {
    let mut tree = Tree::new();
    let auto = style(LTR, LTR, BlockSizeValue::Auto, BlockSizeValue::Auto);
    let child = block(&mut tree, auto, &[]);
    let item = block(&mut tree, auto, &[child]);
    let inner = tree.new_with_children_and_block_style(
        AlgorithmKind::Grid,
        auto,
        Style::default(),
        &[item],
        0,
    );
    grid(&mut tree, &[], &[], &[inner]);

    // Asked of the item, and of a grid above it whose cached layout would
    // otherwise never reach the item again.
    for target in [item, inner] {
        tree.clear_layout_cache();
        layout_query_layout(&mut tree, target);
        assert_eq!(tree.unrounded_layout(child).width, 80.0);
    }
}

#[test]
fn content_measured_block_size_is_indefinite_in_the_items_own_axis() {
    let mut tree = Tree::new();
    let flow = vertical();
    let inner = block(&mut tree, style(flow, flow, px(10.0), px(5.0)), &[]);
    let half = style(flow, flow, percent(0.5), BlockSizeValue::Auto);
    let child = block(&mut tree, half, &[inner]);
    let item = block(
        &mut tree,
        style(flow, LTR, BlockSizeValue::MinContent, px(40.0)),
        &[child],
    );
    grid(&mut tree, &[80.0], &[50.0], &[item]);

    assert_buckram(&tree, item);
    assert_eq!(tree.layout(item).width, 10.0);
    assert_eq!(tree.layout(child).width, 10.0);
}

#[test]
fn content_sized_item_obeys_its_limits() {
    for (minimum, maximum, expected) in [(50.0, 70.0, 60.0), (0.0, 20.0, 30.0)] {
        let mut tree = Tree::new();
        let child = block(&mut tree, style(LTR, LTR, px(30.0), px(10.0)), &[]);
        let mut limited = style(LTR, LTR, BlockSizeValue::Auto, BlockSizeValue::Auto);
        limited.padding.left = FlowLength::px(10.0);
        limited.min_size.width = px(minimum);
        limited.max_size.width = px(maximum);
        let item = block(&mut tree, limited, &[child]);
        start(&mut tree, item);
        grid(&mut tree, &[80.0], &[50.0], &[item]);

        assert_buckram(&tree, item);
        assert_eq!(tree.layout(item).width, expected);
    }
}

#[test]
fn item_reports_a_scroll_containers_bottom_edge_as_its_baseline() {
    let mut tree = Tree::new();
    let auto = style(LTR, LTR, BlockSizeValue::Auto, BlockSizeValue::Auto);
    let scroller = tree.new_with_children_and_block_style(
        AlgorithmKind::Block,
        BlockStyle {
            establishes_bfc: true,
            ..style(LTR, LTR, BlockSizeValue::Auto, px(10.0))
        },
        Style {
            overflow: taffy::Point {
                x: taffy::Overflow::Hidden,
                y: taffy::Overflow::Hidden,
            },
            ..Style::default()
        },
        &[],
        0,
    );
    let tail = block(
        &mut tree,
        style(LTR, LTR, BlockSizeValue::Auto, px(20.0)),
        &[],
    );
    let items = [
        block(&mut tree, auto, &[scroller, tail]),
        block(
            &mut tree,
            style(LTR, LTR, BlockSizeValue::Auto, px(25.0)),
            &[],
        ),
    ];
    let baseline = SelfAlignment {
        position: SelfPosition::Baseline,
        ..SelfAlignment::default()
    };
    for (column, item) in items.into_iter().enumerate() {
        let line = column as i16 + 1;
        tree.set_grid_item(
            item,
            GridItemInput {
                placement: PerAxis::new(
                    LinePair::new(GridPlacement::Line(line), GridPlacement::Auto),
                    LinePair::new(GridPlacement::Line(1), GridPlacement::Auto),
                ),
                alignment: PerAxis::new(SelfAlignment::default(), baseline),
            },
        );
    }
    grid(&mut tree, &[80.0, 80.0], &[], &items);

    assert_buckram(&tree, items[0]);
    // The second item has no baseline, so its bottom edge, at 25, aligns
    // with the first item's at 10.
    assert_eq!(
        (tree.layout(items[0]).y, tree.layout(items[1]).y),
        (15.0, 0.0)
    );
}

#[test]
fn unadmitted_content_keeps_the_backend_answer() {
    let mut tree = Tree::new();
    let child = block(
        &mut tree,
        BlockStyle {
            aspect_ratio: Some(2.0),
            ..style(LTR, LTR, BlockSizeValue::Auto, BlockSizeValue::Auto)
        },
        &[],
    );
    let auto = style(LTR, LTR, BlockSizeValue::Auto, BlockSizeValue::Auto);
    let item = block(&mut tree, auto, &[child]);
    grid(&mut tree, &[80.0], &[50.0], &[item]);

    assert_eq!(
        (tree.block_algorithm(item), tree.block_deferral(item)),
        (
            Some(BlockAlgorithm::Taffy),
            Some(BlockDeferral::AspectRatio)
        )
    );
}

#[test]
fn intrinsic_column_holds_an_orthogonal_items_lines() {
    let flow = vertical();
    for (height, expected) in [
        (BlockSizeValue::Auto, 10.0),
        (BlockSizeValue::MinContent, 20.0),
    ] {
        let mut tree = Tree::new();
        let mut floated = style(flow, flow, px(10.0), px(20.0));
        floated.float = FloatSide::Left;
        let floats = [
            block(&mut tree, floated, &[]),
            block(&mut tree, floated, &[]),
        ];
        let item = block(
            &mut tree,
            style(flow, LTR, BlockSizeValue::Auto, height),
            &floats,
        );
        start(&mut tree, item);
        // No row yet when the column is sized, so the item's height has no
        // limit and its two floats share a line.
        grid(&mut tree, &[], &[], &[item]);
        assert_buckram(&tree, item);
        assert_eq!(tree.layout(item).width, expected, "{height:?}");
    }
}

#[test]
fn positioned_child_sizes_in_its_own_flow() {
    let mut tree = Tree::new();
    let flow = vertical();
    let child = block(&mut tree, style(flow, flow, px(10.0), px(40.0)), &[]);
    let mut positioned = style(flow, LTR, BlockSizeValue::Auto, BlockSizeValue::Auto);
    positioned.position = crate::BlockPosition::Absolute;
    let item = tree.new_with_children_and_block_style(
        AlgorithmKind::Block,
        positioned,
        Style {
            position: taffy::Position::Absolute,
            ..Style::default()
        },
        &[child],
        0,
    );
    grid(&mut tree, &[80.0], &[50.0], &[item]);

    assert_buckram(&tree, item);
    let layout = tree.layout(item);
    assert_eq!((layout.width, layout.height), (10.0, 40.0));
}
