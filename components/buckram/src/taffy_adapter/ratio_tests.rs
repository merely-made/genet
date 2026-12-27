use taffy::FlexDirection;
use taffy::prelude::Style;

use super::sample::*;
use super::*;
use crate::{
    BlockDimensions, BoxRatio, GridContainerInput, GridItemInput, GridLength, GridTemplate,
    PerAxis, SelfAlignment, SelfPosition, TemplateEntry, TrackSize,
};

fn with_ratio(ratio: f32, style: BlockStyle) -> BlockStyle {
    BlockStyle {
        aspect_ratio: BoxRatio::new(ratio, style.box_sizing),
        ..style
    }
}

fn container_in_a_block(
    kind: AlgorithmKind,
    style: BlockStyle,
    content: Option<f32>,
) -> (f32, f32) {
    let mut tree = Tree::new();
    let children: Vec<_> = content
        .map(|height| block(&mut tree, 10.0, height))
        .into_iter()
        .collect();
    let container = add(
        &mut tree,
        kind,
        BlockStyle {
            establishes_bfc: true,
            ..with_ratio(2.0, style)
        },
        &children,
    );
    let root = add(
        &mut tree,
        AlgorithmKind::Block,
        sized(px(200.0), AUTO),
        &[container],
    );
    size_in(&mut tree, root, container)
}

#[test]
fn flex_boxes_and_grids_take_their_height_from_their_ratio() {
    let auto = sized(AUTO, AUTO);
    let padded = |box_sizing| BlockStyle {
        box_sizing,
        padding: PhysicalSides::splat(FlowLength::px(10.0)),
        ..auto
    };
    let border_box = padded(BlockBoxSizing::BorderBox);
    let content_box = padded(BlockBoxSizing::ContentBox);
    for kind in [AlgorithmKind::Flex, AlgorithmKind::Grid] {
        let size = |style, content| container_in_a_block(kind, style, content);
        assert_eq!(size(auto, None), (200.0, 100.0), "{kind:?}");
        assert_eq!(size(border_box, None), (200.0, 100.0), "{kind:?}");
        assert_eq!(size(content_box, None), (200.0, 110.0), "{kind:?}");
    }
}

#[test]
fn a_container_is_as_high_as_its_content_unless_it_sets_a_minimum() {
    let auto = sized(AUTO, AUTO);
    let shrinkable = BlockStyle {
        min_size: BlockDimensions::new(AUTO, px(0.0)),
        ..auto
    };
    for kind in [AlgorithmKind::Flex, AlgorithmKind::Grid] {
        let size = |style| container_in_a_block(kind, style, Some(120.0));
        assert_eq!(size(auto), (200.0, 120.0), "{kind:?}");
        assert_eq!(size(shrinkable), (200.0, 100.0), "{kind:?}");
    }
}

fn flex_item(
    direction: FlexDirection,
    container: (f32, Option<f32>),
    style: BlockStyle,
    content: Option<(f32, f32)>,
) -> (f32, f32) {
    let mut tree = Tree::new();
    let children: Vec<_> = content
        .map(|(width, height)| block(&mut tree, width, height))
        .into_iter()
        .collect();
    let item = add(
        &mut tree,
        AlgorithmKind::Block,
        with_ratio(2.0, style),
        &children,
    );
    let container = sized(px(container.0), container.1.map_or(AUTO, px));
    let root = tree.new_with_children_and_block_style(
        AlgorithmKind::Flex,
        container,
        Style {
            flex_direction: direction,
            ..lowered(&container)
        },
        &[item],
        0,
    );
    size_in(&mut tree, root, item)
}

#[test]
fn items_of_a_row_take_their_width_from_their_height_and_its_limits() {
    let row = |style, content| {
        let space = (300.0, Some(100.0));
        flex_item(FlexDirection::Row, space, style, content)
    };
    let limited = |style: BlockStyle, width, height| BlockStyle {
        max_size: BlockDimensions::new(width, height),
        ..style
    };
    let auto = sized(AUTO, AUTO);
    let low = sized(AUTO, px(30.0));
    let content = Some((120.0, 90.0));

    assert_eq!(row(auto, None), (200.0, 100.0));
    assert_eq!(row(low, None), (60.0, 30.0));
    assert_eq!(row(limited(auto, NONE, px(20.0)), None), (40.0, 20.0));
    let wide = sized(px(80.0), AUTO);
    assert_eq!(row(limited(wide, NONE, px(20.0)), None), (80.0, 20.0));
    assert_eq!(row(low, content), (120.0, 30.0));
    assert_eq!(row(limited(low, px(80.0), NONE), content), (80.0, 30.0));
}

#[test]
fn stretched_items_of_a_column_take_their_height_from_their_width() {
    let column = |style| flex_item(FlexDirection::Column, (100.0, None), style, None);
    let auto = sized(AUTO, AUTO);
    let narrow = BlockStyle {
        max_size: BlockDimensions::new(px(60.0), NONE),
        ..auto
    };

    assert_eq!(column(auto), (100.0, 50.0));
    assert_eq!(column(narrow), (60.0, 30.0));
}

fn grid_item(style: BlockStyle, inline: SelfPosition, block: SelfPosition) -> (f32, f32) {
    let mut tree = Tree::new();
    let item = add(&mut tree, AlgorithmKind::Block, with_ratio(4.0, style), &[]);
    let aligned = |position| SelfAlignment {
        position,
        ..SelfAlignment::default()
    };
    let alignment = PerAxis::new(aligned(inline), aligned(block));
    tree.set_grid_item(
        item,
        GridItemInput {
            alignment,
            ..GridItemInput::default()
        },
    );
    let root = add(
        &mut tree,
        AlgorithmKind::Grid,
        sized(px(200.0), px(100.0)),
        &[item],
    );
    let track = |size| GridTemplate {
        entries: [TemplateEntry::Track(TrackSize::fixed(GridLength::Px(size)))].into(),
        line_names: Box::new([]),
    };
    tree.set_grid_container(
        root,
        GridContainerInput {
            templates: PerAxis::new(track(200.0), track(100.0)),
            ..GridContainerInput::default()
        },
    );
    size_in(&mut tree, root, item)
}

#[test]
fn a_grid_item_with_a_ratio_fills_its_area_in_one_axis_only() {
    use SelfPosition::{Normal, Start, Stretch};
    let auto = sized(AUTO, AUTO);
    let limited = BlockStyle {
        max_size: BlockDimensions::new(NONE, px(20.0)),
        ..auto
    };

    assert_eq!(grid_item(auto, Normal, Normal), (200.0, 50.0));
    assert_eq!(
        grid_item(sized(AUTO, px(30.0)), Normal, Normal),
        (120.0, 30.0)
    );
    assert_eq!(grid_item(limited, Normal, Normal), (80.0, 20.0));
    assert_eq!(grid_item(auto, Stretch, Stretch), (200.0, 100.0));
    assert_eq!(grid_item(auto, Start, Stretch), (400.0, 100.0));
}
