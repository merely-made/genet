use taffy::prelude::Style;
use taffy::{AlignItems, FlexDirection, FlexWrap};

use super::sample::*;
use super::*;
use crate::{
    BlockDimensions, Direction, GridAutoFlow, GridContainerInput, GridLength, GridTemplate,
    PerAxis, RepeatCount, Repetition, TemplateEntry, TrackSize, WritingMode,
};

fn percent(share: f32) -> BlockSizeValue {
    BlockSizeValue::Length(FlowLength::percent(share))
}

fn high(size: BlockSizeValue, least: BlockSizeValue, most: BlockSizeValue) -> BlockStyle {
    BlockStyle {
        min_size: BlockDimensions::new(AUTO, least),
        max_size: BlockDimensions::new(NONE, most),
        float: FloatSide::Left,
        shrink_to_fit: true,
        establishes_bfc: true,
        ..sized(AUTO, size)
    }
}

fn width_in(
    kind: AlgorithmKind,
    style: BlockStyle,
    make: fn(&mut Tree, BlockStyle) -> AlgorithmNodeId,
) -> f32 {
    let mut tree = Tree::new();
    let node = make(&mut tree, style);
    let around = sized(px(400.0), px(100.0));
    let backend = Style {
        align_items: AlignItems::START,
        ..lowered(&around)
    };
    let root = tree.new_with_children_and_block_style(kind, around, backend, &[node], 0);
    size_in(&mut tree, root, node).0
}

fn wrapping_column(tree: &mut Tree, style: BlockStyle) -> AlgorithmNodeId {
    let items = [(); 2].map(|()| block(tree, 50.0, 100.0));
    let backend = Style {
        flex_direction: FlexDirection::Column,
        flex_wrap: FlexWrap::Wrap,
        ..lowered(&style)
    };
    tree.new_with_children_and_block_style(AlgorithmKind::Flex, style, backend, &items, 0)
}

fn repeated_rows(tree: &mut Tree, style: BlockStyle) -> AlgorithmNodeId {
    let items = [(); 5].map(|()| block(tree, 10.0, 20.0));
    let grid = add(tree, AlgorithmKind::Grid, style, &items);
    let row = TrackSize::fixed(GridLength::Px(20.0));
    let rows = GridTemplate {
        entries: [TemplateEntry::Repeat(Repetition {
            count: RepeatCount::AutoFill,
            tracks: [row].into(),
            line_names: Box::new([]),
        })]
        .into(),
        line_names: Box::new([]),
    };
    tree.set_grid_container(
        grid,
        GridContainerInput {
            templates: PerAxis::new(GridTemplate::default(), rows),
            auto_flow: GridAutoFlow::Column,
            ..GridContainerInput::default()
        },
    );
    grid
}

#[test]
fn the_height_of_a_wrapping_column_decides_its_width() {
    for kind in [AlgorithmKind::Block, AlgorithmKind::Flex] {
        for (size, least, most, width) in [
            (AUTO, AUTO, NONE, 50.0),
            (px(100.0), AUTO, NONE, 100.0),
            (px(200.0), AUTO, NONE, 50.0),
            (percent(1.0), AUTO, NONE, 100.0),
            (AUTO, AUTO, px(150.0), 100.0),
            (AUTO, AUTO, percent(1.0), 100.0),
            (AUTO, AUTO, percent(2.0), 50.0),
            (px(300.0), AUTO, percent(1.0), 100.0),
            (px(100.0), px(200.0), NONE, 50.0),
        ] {
            assert_eq!(
                width_in(kind, high(size, least, most), wrapping_column),
                width,
                "{kind:?} {size:?} {least:?} {most:?}"
            );
        }
    }
}

#[test]
fn the_height_of_a_grid_decides_how_often_its_rows_repeat() {
    for kind in [AlgorithmKind::Block, AlgorithmKind::Flex] {
        for (size, most, width) in [
            (AUTO, NONE, 50.0),
            (px(40.0), NONE, 30.0),
            (percent(0.6), NONE, 20.0),
            (AUTO, px(40.0), 30.0),
            (AUTO, percent(0.4), 30.0),
            (px(100.0), percent(0.4), 30.0),
        ] {
            assert_eq!(
                width_in(kind, high(size, AUTO, most), repeated_rows),
                width,
                "{kind:?} {size:?} {most:?}"
            );
        }
    }
}

fn turned_height(around: BlockStyle, scrolls: Option<f32>) -> f32 {
    let mut tree = Tree::new();
    let horizontal = FlowAxes::HORIZONTAL_LTR;
    let vertical = FlowAxes::new(WritingMode::VerticalRl, Direction::Ltr);
    let floats = [(); 9].map(|()| {
        let style = BlockStyle {
            flow: vertical,
            containing_flow: vertical,
            float: FloatSide::Left,
            ..sized(px(10.0), px(100.0))
        };
        add(&mut tree, AlgorithmKind::Block, style, &[])
    });
    let turned = BlockStyle {
        flow: vertical,
        containing_flow: horizontal,
        establishes_bfc: true,
        ..sized(AUTO, AUTO)
    };
    let turned = add(&mut tree, AlgorithmKind::Block, turned, &floats);
    let around = add(&mut tree, AlgorithmKind::Block, around, &[turned]);
    let scroller = BlockStyle {
        establishes_bfc: true,
        ..sized(AUTO, scrolls.map_or(AUTO, px))
    };
    let mut backend = lowered(&scroller);
    if scrolls.is_some() {
        backend.overflow = taffy::Point {
            x: taffy::Overflow::Scroll,
            y: taffy::Overflow::Scroll,
        };
    }
    let kind = AlgorithmKind::Block;
    let root = tree.new_with_children_and_block_style(kind, scroller, backend, &[around], 0);
    size_in(&mut tree, root, turned).1
}

#[test]
fn a_turned_box_is_as_high_as_the_least_room_around_it() {
    let height = |size, most, scrolls| {
        let around = BlockStyle {
            max_size: BlockDimensions::new(NONE, most),
            ..sized(AUTO, size)
        };
        turned_height(around, scrolls)
    };
    assert_eq!(height(AUTO, NONE, None), 600.0);
    assert_eq!(height(px(250.0), NONE, None), 250.0);
    assert_eq!(height(AUTO, px(350.0), None), 350.0);
    assert_eq!(height(px(700.0), NONE, None), 700.0);
    assert_eq!(height(px(250.0), NONE, Some(150.0)), 250.0);
    assert_eq!(height(AUTO, px(350.0), Some(150.0)), 150.0);
    assert_eq!(height(AUTO, px(350.0), Some(400.0)), 350.0);
    assert_eq!(height(AUTO, NONE, Some(150.0)), 150.0);
}
