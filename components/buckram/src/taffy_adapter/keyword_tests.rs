use taffy::prelude::Style;

use super::sample::*;
use super::*;
use crate::{
    BlockDimensions, BoxRatio, GridContainerInput, GridItemInput, GridLength, GridTemplate,
    PerAxis, SelfAlignment, SelfPosition, TemplateEntry, TrackSize,
};
use BlockSizeValue::{FitContent, MaxContent, MinContent};

const CONTENT: (f32, f32) = (50.0, 10.0);

fn within(limit: f32) -> BlockSizeValue {
    BlockSizeValue::FitContentWithin(FlowLength::px(limit))
}

fn limited(width: BlockSizeValue, least: BlockSizeValue, most: BlockSizeValue) -> BlockStyle {
    BlockStyle {
        min_size: BlockDimensions::new(least, AUTO),
        max_size: BlockDimensions::new(most, NONE),
        ..sized(width, AUTO)
    }
}

fn in_a(kind: AlgorithmKind, style: BlockStyle) -> (f32, f32) {
    kind_in_a(kind, AlgorithmKind::Block, style)
}

fn kind_in_a(kind: AlgorithmKind, own: AlgorithmKind, style: BlockStyle) -> (f32, f32) {
    let mut tree = Tree::new();
    let content = block(&mut tree, CONTENT.0, CONTENT.1);
    let item = add(&mut tree, own, style, &[content]);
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
    let container = sized(px(200.0), px(100.0));
    let root = tree.new_with_children_and_block_style(
        kind,
        container,
        Style {
            align_items: taffy::AlignItems::START,
            ..lowered(&container)
        },
        &[item],
        0,
    );
    if kind == AlgorithmKind::Grid {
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
    }
    size_in(&mut tree, root, item)
}

#[test]
fn limits_by_content_hold_in_blocks_flex_rows_and_grids() {
    for kind in [
        AlgorithmKind::Block,
        AlgorithmKind::Flex,
        AlgorithmKind::Grid,
    ] {
        let width = |size, least, most| in_a(kind, limited(size, least, most)).0;
        for keyword in [MinContent, MaxContent, FitContent, within(70.0)] {
            assert_eq!(width(px(20.0), keyword, NONE), 50.0, "{kind:?} {keyword:?}");
            assert_eq!(width(px(80.0), AUTO, keyword), 50.0, "{kind:?} {keyword:?}");
            assert_eq!(width(keyword, AUTO, NONE), 50.0, "{kind:?} {keyword:?}");
            assert_eq!(width(keyword, px(60.0), NONE), 60.0, "{kind:?} {keyword:?}");
            assert_eq!(width(keyword, AUTO, px(30.0)), 30.0, "{kind:?} {keyword:?}");
        }
    }
}

fn with_ratio(style: BlockStyle) -> BlockStyle {
    BlockStyle {
        aspect_ratio: BoxRatio::new(2.0, style.box_sizing),
        ..style
    }
}

#[test]
fn a_keyword_follows_the_ratio_when_the_other_size_is_known() {
    let width = |style| in_a(AlgorithmKind::Block, with_ratio(style)).0;
    let high = |style: BlockStyle| BlockStyle {
        size: BlockDimensions::new(style.size.width, px(60.0)),
        ..style
    };
    for keyword in [MinContent, MaxContent, FitContent, within(70.0)] {
        let sized = limited(keyword, AUTO, NONE);
        assert_eq!(width(high(sized)), 120.0, "{keyword:?}");
        assert_eq!(width(sized), 50.0, "{keyword:?}");
        let least = limited(px(20.0), keyword, NONE);
        assert_eq!(width(high(least)), 120.0, "{keyword:?}");
        let most = limited(px(180.0), AUTO, keyword);
        assert_eq!(width(high(most)), 120.0, "{keyword:?}");
        let low = BlockStyle {
            max_size: BlockDimensions::new(NONE, px(20.0)),
            ..sized
        };
        assert_eq!(width(low), 40.0, "{keyword:?}");
        let tall = BlockStyle {
            min_size: BlockDimensions::new(AUTO, px(40.0)),
            ..sized
        };
        assert_eq!(width(tall), 80.0, "{keyword:?}");
    }
}

#[test]
fn the_content_is_the_least_width_of_a_box_sized_by_its_ratio() {
    let width = |style| in_a(AlgorithmKind::Block, with_ratio(style)).0;
    let low = sized(AUTO, px(10.0));
    assert_eq!(width(low), 50.0);
    let free = BlockStyle {
        min_size: BlockDimensions::new(px(0.0), AUTO),
        ..low
    };
    assert_eq!(width(free), 20.0);
}

#[test]
fn a_least_height_by_content_wins_over_a_smaller_limit() {
    let low = BlockStyle {
        min_size: BlockDimensions::new(AUTO, MinContent),
        max_size: BlockDimensions::new(NONE, px(5.0)),
        ..sized(px(50.0), AUTO)
    };
    for around in [
        AlgorithmKind::Block,
        AlgorithmKind::Flex,
        AlgorithmKind::Grid,
    ] {
        for own in [AlgorithmKind::Block, AlgorithmKind::Flex] {
            assert_eq!(
                kind_in_a(around, own, low),
                (50.0, 10.0),
                "{own:?} in {around:?}"
            );
        }
    }
}
