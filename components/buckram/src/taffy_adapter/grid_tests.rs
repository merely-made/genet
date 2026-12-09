// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Buckram's grid inside an algorithm tree: dispatch, item placement,
//! static positions and grid areas of absolutely positioned children.

use taffy::geometry::Rect;
use taffy::prelude::{Dimension, Position, Style, length};

use super::*;
use crate::{
    BlockDimensions, BlockPosition, GridContainerInput, GridItemInput, GridLength, GridPlacement,
    GridTemplate, LinePair, MaxTrackBreadth, MinTrackBreadth, PerAxis, SelfAlignment, SelfPosition,
    TemplateEntry, TrackSize,
};

fn available(width: f32, height: f32) -> AlgorithmSize<AlgorithmAvailableSpace> {
    AlgorithmSize::new(
        AlgorithmAvailableSpace::Definite(width),
        AlgorithmAvailableSpace::Definite(height),
    )
}

fn zero_measure(
    _known: AlgorithmSize<Option<f32>>,
    _available: AlgorithmSize<AlgorithmAvailableSpace>,
    _node: AlgorithmNodeId,
    _context: Option<&mut ()>,
    _line_constraints: Option<&FloatLineConstraints>,
) -> AlgorithmSize<f32> {
    AlgorithmSize::new(0.0, 0.0)
}

fn px(value: f32) -> BlockSizeValue {
    BlockSizeValue::Length(FlowLength::px(value))
}

fn template(tracks: &[TrackSize]) -> GridTemplate {
    GridTemplate {
        entries: tracks.iter().copied().map(TemplateEntry::Track).collect(),
        line_names: Box::new([]),
    }
}

fn fixed(sizes: &[f32]) -> GridTemplate {
    let tracks: Vec<_> = sizes
        .iter()
        .map(|size| TrackSize::fixed(GridLength::Px(*size)))
        .collect();
    template(&tracks)
}

fn grid(columns: GridTemplate, rows: GridTemplate) -> GridContainerInput {
    GridContainerInput {
        templates: PerAxis::new(columns, rows),
        ..GridContainerInput::default()
    }
}

/// An item in column `column` and row `row`, each one track wide.
fn at(column: i16, row: i16) -> GridItemInput {
    GridItemInput {
        placement: PerAxis::new(
            LinePair::new(GridPlacement::Line(column), GridPlacement::Line(column + 1)),
            LinePair::new(GridPlacement::Line(row), GridPlacement::Line(row + 1)),
        ),
        ..GridItemInput::default()
    }
}

fn sized(width: f32, height: f32) -> BlockStyle {
    BlockStyle {
        size: BlockDimensions::new(px(width), px(height)),
        ..BlockStyle::default()
    }
}

fn taffy_sized(width: f32, height: f32) -> Style {
    Style {
        size: taffy::Size {
            width: Dimension::length(width),
            height: Dimension::length(height),
        },
        ..Style::default()
    }
}

/// A border-box grid container of `width` by `height` with `padding` (top,
/// right, bottom, left) in `flow`. Like every node Genet-Livery builds, it
/// is relatively positioned, so it claims its absolute children.
fn container(
    tree: &mut AlgorithmTree<(), u8>,
    flow: FlowAxes,
    (width, height): (f32, f32),
    padding: [f32; 4],
    children: &[AlgorithmNodeId],
) -> AlgorithmNodeId {
    let [top, right, bottom, left] = padding;
    tree.new_with_children_and_block_style(
        AlgorithmKind::Grid,
        BlockStyle {
            flow,
            containing_flow: flow,
            padding: PhysicalSides {
                top: FlowLength::px(top),
                right: FlowLength::px(right),
                bottom: FlowLength::px(bottom),
                left: FlowLength::px(left),
            },
            box_sizing: BlockBoxSizing::BorderBox,
            establishes_bfc: true,
            ..sized(width, height)
        },
        Style {
            position: Position::Relative,
            padding: Rect {
                left: length(left),
                right: length(right),
                top: length(top),
                bottom: length(bottom),
            },
            ..taffy_sized(width, height)
        },
        children,
        0,
    )
}

fn absolute(tree: &mut AlgorithmTree<(), u8>, style: Style) -> AlgorithmNodeId {
    tree.new_with_children_and_block_style(
        AlgorithmKind::Leaf,
        BlockStyle {
            position: BlockPosition::Absolute,
            ..BlockStyle::default()
        },
        style,
        &[],
        1,
    )
}

#[test]
fn static_layout_uses_content_box_before_insets() {
    let mut tree = AlgorithmTree::<(), u8>::new();
    let positioned = absolute(
        &mut tree,
        Style {
            inset: Rect {
                left: length(18.0_f32),
                top: length(9.0_f32),
                ..Rect::auto()
            },
            ..taffy_sized(30.0, 20.0)
        },
    );
    tree.set_grid_item(positioned, at(2, 2));
    let root = container(
        &mut tree,
        FlowAxes::HORIZONTAL_LTR,
        (200.0, 100.0),
        [0.0; 4],
        &[positioned],
    );
    tree.set_grid_container(root, grid(fixed(&[80.0, 120.0]), fixed(&[40.0, 60.0])));
    tree.enable_flex_grid_static_position_provider(positioned);

    tree.compute_layout_with_measure(root, available(200.0, 100.0), zero_measure);

    assert_eq!(
        (tree.layout(positioned).x, tree.layout(positioned).y),
        (98.0, 49.0)
    );
    assert_eq!(
        (
            tree.static_layout(positioned).x,
            tree.static_layout(positioned).y
        ),
        (0.0, 0.0)
    );
    assert_eq!(
        tree.grid_positioned_area(positioned),
        Some(PhysicalRect {
            x: 80.0,
            y: 40.0,
            width: 120.0,
            height: 60.0
        }),
        "the grid area remains available to the positioned containing-block route"
    );
}

#[test]
fn static_layout_uses_the_grid_area_when_the_grid_is_the_containing_block() {
    let mut tree = AlgorithmTree::<(), u8>::new();
    let positioned = absolute(&mut tree, taffy_sized(30.0, 20.0));
    tree.set_grid_item(positioned, at(2, 2));
    let root = container(
        &mut tree,
        FlowAxes::HORIZONTAL_LTR,
        (200.0, 100.0),
        [5.0, 30.0, 25.0, 10.0],
        &[positioned],
    );
    tree.set_grid_container(root, grid(fixed(&[80.0, 80.0]), fixed(&[40.0, 30.0])));
    tree.enable_flex_grid_static_position_provider(positioned);
    tree.use_grid_area_for_static_position(positioned);

    tree.compute_layout_with_measure(root, available(200.0, 100.0), zero_measure);

    // Column 2 starts at padding 10 + 80 and row 2 at padding 5 + 40.
    assert_eq!(
        (
            tree.static_layout(positioned).x,
            tree.static_layout(positioned).y
        ),
        (90.0, 45.0)
    );
    assert_eq!(
        tree.grid_positioned_area(positioned),
        Some(PhysicalRect {
            x: 90.0,
            y: 45.0,
            width: 80.0,
            height: 30.0
        })
    );
}

#[test]
fn static_layout_auto_lines_align_in_the_padding_box_when_selected() {
    let mut tree = AlgorithmTree::<(), u8>::new();
    let positioned = absolute(&mut tree, taffy_sized(30.0, 20.0));
    let center = SelfAlignment {
        position: SelfPosition::Center,
        safe: false,
    };
    tree.set_grid_item(
        positioned,
        GridItemInput {
            alignment: PerAxis::new(center, center),
            ..GridItemInput::default()
        },
    );
    let root = container(
        &mut tree,
        FlowAxes::HORIZONTAL_LTR,
        (200.0, 100.0),
        [5.0, 30.0, 25.0, 10.0],
        &[positioned],
    );
    tree.enable_flex_grid_static_position_provider(positioned);
    tree.use_grid_area_for_static_position(positioned);

    tree.compute_layout_with_measure(root, available(200.0, 100.0), zero_measure);

    // `auto` lines bound the area at the padding edges, so centering uses
    // the 200 x 100 padding box, not the 160 x 70 content box.
    assert_eq!(
        (
            tree.static_layout(positioned).x,
            tree.static_layout(positioned).y
        ),
        (85.0, 40.0)
    );
}

#[test]
fn fractional_grid_area_uses_the_resolved_container_size() {
    let mut tree = AlgorithmTree::<(), u8>::new();
    let item = tree.new_with_children_and_block_style(
        AlgorithmKind::Leaf,
        sized(200.0, 200.0),
        taffy_sized(200.0, 200.0),
        &[],
        1,
    );
    let positioned = absolute(
        &mut tree,
        Style {
            position: Position::Absolute,
            ..Style::default()
        },
    );
    tree.set_grid_item(positioned, at(1, 1));
    let root = tree.new_with_children_and_block_style(
        AlgorithmKind::Grid,
        BlockStyle {
            establishes_bfc: true,
            ..BlockStyle::default()
        },
        Style::default(),
        &[item, positioned],
        0,
    );
    let half = TrackSize {
        min: MinTrackBreadth::Length(GridLength::ZERO),
        max: MaxTrackBreadth::Fraction(0.5),
    };
    tree.set_grid_container(root, grid(template(&[half]), template(&[half])));
    tree.enable_flex_grid_static_position_provider(positioned);
    tree.compute_layout_with_measure(
        root,
        AlgorithmSize::new(
            AlgorithmAvailableSpace::MaxContent,
            AlgorithmAvailableSpace::MaxContent,
        ),
        zero_measure,
    );
    let grid = tree.layout(root);
    let area = tree.grid_positioned_area(positioned).expect("grid area");
    assert_eq!(
        (grid.width, grid.height, area.width, area.height),
        (100.0, 100.0, 50.0, 50.0)
    );
}

#[test]
fn positioned_area_keeps_the_final_explicit_track_rectangle() {
    let mut tree = AlgorithmTree::<(), u8>::new();
    let positioned = absolute(
        &mut tree,
        Style {
            position: Position::Absolute,
            ..Style::default()
        },
    );
    tree.set_grid_item(positioned, at(2, 2));
    let root = container(
        &mut tree,
        FlowAxes::HORIZONTAL_LTR,
        (500.0, 250.0),
        [0.0; 4],
        &[positioned],
    );
    tree.set_grid_container(root, grid(fixed(&[200.0, 300.0]), fixed(&[150.0, 100.0])));
    tree.enable_flex_grid_static_position_provider(positioned);

    tree.compute_layout_with_measure(root, available(500.0, 250.0), zero_measure);

    assert_eq!(
        tree.grid_positioned_area(positioned),
        Some(PhysicalRect {
            x: 200.0,
            y: 150.0,
            width: 300.0,
            height: 100.0
        })
    );
}

#[test]
fn positioned_area_projects_track_axes_through_container_flow() {
    use crate::{Direction, WritingMode};

    for (flow, (x, y)) in [
        (
            FlowAxes::new(WritingMode::VerticalRl, Direction::Ltr),
            (0.0, 20.0),
        ),
        (
            FlowAxes::new(WritingMode::VerticalLr, Direction::Ltr),
            (30.0, 20.0),
        ),
        (
            FlowAxes::new(WritingMode::VerticalRl, Direction::Rtl),
            (0.0, 0.0),
        ),
        (
            FlowAxes::new(WritingMode::VerticalLr, Direction::Rtl),
            (30.0, 0.0),
        ),
    ] {
        let mut tree = AlgorithmTree::<(), u8>::new();
        let positioned = absolute(
            &mut tree,
            Style {
                position: Position::Absolute,
                ..Style::default()
            },
        );
        tree.set_grid_item(positioned, at(2, 2));
        let root = container(&mut tree, flow, (100.0, 80.0), [0.0; 4], &[positioned]);
        tree.set_grid_container(root, grid(fixed(&[20.0, 60.0]), fixed(&[30.0, 70.0])));
        tree.enable_flex_grid_static_position_provider(positioned);
        tree.compute_layout_with_measure(root, available(100.0, 80.0), zero_measure);

        assert_eq!(
            tree.grid_positioned_area(positioned),
            Some(PhysicalRect {
                x,
                y,
                width: 70.0,
                height: 60.0
            }),
            "{flow:?}: track coordinates project through the grid flow"
        );
    }
}

#[test]
fn dispatch_preserves_exact_track_geometry() {
    let mut tree = AlgorithmTree::<(), u8>::new();
    let children = (0..4)
        .map(|source| tree.new_with_children(AlgorithmKind::Leaf, Style::default(), &[], source))
        .collect::<Vec<_>>();
    let root = container(
        &mut tree,
        FlowAxes::HORIZONTAL_LTR,
        (200.0, 100.0),
        [0.0; 4],
        &children,
    );
    let flexible = TrackSize {
        min: MinTrackBreadth::Auto,
        max: MaxTrackBreadth::Fraction(1.0),
    };
    tree.set_grid_container(
        root,
        grid(
            template(&[TrackSize::fixed(GridLength::Px(100.0)), flexible]),
            fixed(&[50.0, 50.0]),
        ),
    );

    tree.compute_layout_with_measure(root, available(200.0, 100.0), zero_measure);

    let origins: Vec<_> = children
        .iter()
        .map(|child| (tree.layout(*child).x, tree.layout(*child).y))
        .collect();
    assert_eq!(
        origins,
        vec![(0.0, 0.0), (100.0, 0.0), (0.0, 50.0), (100.0, 50.0)]
    );
    let geometry = tree.grid_geometry(root).expect("grid geometry");
    assert_eq!(
        (&*geometry.columns.sizes, &*geometry.rows.sizes),
        (&[100.0, 100.0][..], &[50.0, 50.0][..])
    );
}

#[test]
fn vertical_grid_maps_columns_to_the_vertical_axis() {
    use crate::{Direction, WritingMode};

    let mut tree = AlgorithmTree::<(), u8>::new();
    let children = (0..2)
        .map(|source| tree.new_with_children(AlgorithmKind::Leaf, Style::default(), &[], source))
        .collect::<Vec<_>>();
    let flow = FlowAxes::new(WritingMode::VerticalRl, Direction::Ltr);
    let root = container(&mut tree, flow, (100.0, 80.0), [0.0; 4], &children);
    tree.set_grid_container(root, grid(fixed(&[20.0, 60.0]), fixed(&[30.0, 70.0])));

    tree.compute_layout_with_measure(root, available(100.0, 80.0), zero_measure);

    // Columns run top to bottom; the first row is at the right edge.
    let first = tree.layout(children[0]);
    let second = tree.layout(children[1]);
    assert_eq!(
        (first.x, first.y, first.width, first.height),
        (70.0, 0.0, 30.0, 20.0)
    );
    assert_eq!(
        (second.x, second.y, second.width, second.height),
        (70.0, 20.0, 30.0, 60.0)
    );
}
