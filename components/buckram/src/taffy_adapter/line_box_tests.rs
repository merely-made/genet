use std::cell::Cell;

use taffy::prelude::{Dimension, Display, Style};
use taffy::{LengthPercentage, LengthPercentageAuto};

use super::*;
use crate::{BlockDimensions, BoxRatio, Direction, WritingMode};

const LTR: FlowAxes = FlowAxes::HORIZONTAL_LTR;
const LINE_HEIGHT: f32 = 10.0;
const ASCENT: f32 = 8.0;

thread_local! {
    static MEASURED: Cell<usize> = const { Cell::new(0) };
}

#[derive(Clone, Copy)]
enum Item {
    Word(f32),
    Box,
}
use Item::{Box as Atomic, Word};

#[derive(Default)]
struct Line {
    items: Vec<Item>,
    boxes: Vec<LineBox>,
    vertical: bool,
}

impl Line {
    fn broken(&self, space: AlgorithmAvailableSpace) -> (f32, Vec<f32>) {
        let mut boxes = self.boxes.iter();
        let mut widest = 0.0_f32;
        let mut lines = vec![LINE_HEIGHT];
        let mut used = 0.0;
        for item in &self.items {
            let (inline, block) = match item {
                Word(width) => (*width, LINE_HEIGHT),
                Atomic => {
                    let line_box = boxes.next().expect("one line box per atomic item");
                    let size = if self.vertical {
                        AlgorithmSize::new(line_box.size.height, line_box.size.width)
                    } else {
                        line_box.size
                    };
                    let inline = match (space, line_box.contribution) {
                        (AlgorithmAvailableSpace::MinContent, Some(sizes)) => sizes.min_content,
                        (AlgorithmAvailableSpace::MaxContent, Some(sizes)) => sizes.max_content,
                        (AlgorithmAvailableSpace::Definite(_), None) => size.width,
                        pair => panic!("contributions belong to intrinsic sizes: {pair:?}"),
                    };
                    (inline, size.height)
                },
            };
            let breaks = match space {
                AlgorithmAvailableSpace::Definite(width) => used + inline > width + 0.01,
                AlgorithmAvailableSpace::MinContent => true,
                AlgorithmAvailableSpace::MaxContent => false,
            };
            if breaks && used > 0.0 {
                lines.push(LINE_HEIGHT);
                used = 0.0;
            }
            used += inline;
            widest = widest.max(used);
            let line = lines.last_mut().expect("a line");
            *line = line.max(block);
        }
        (widest, lines)
    }
}

impl InlineContent for Line {
    fn swap_line_boxes(&mut self, boxes: Vec<LineBox>) -> Vec<LineBox> {
        std::mem::replace(&mut self.boxes, boxes)
    }

    fn baselines(&self, size: AlgorithmSize<f32>) -> Baselines {
        let (_, lines) = self.broken(AlgorithmAvailableSpace::Definite(size.width));
        let above_last = lines[..lines.len() - 1].iter().sum::<f32>();
        Baselines {
            first: Some(ASCENT),
            last: Some(above_last + ASCENT),
        }
    }
}

type Tree = AlgorithmTree<Line, &'static str>;

fn measure(
    known: AlgorithmSize<Option<f32>>,
    available: AlgorithmSize<AlgorithmAvailableSpace>,
    _node: AlgorithmNodeId,
    context: Option<&mut Line>,
    _constraints: Option<&FloatLineConstraints>,
) -> AlgorithmSize<f32> {
    MEASURED.set(MEASURED.get() + 1);
    let Some(line) = context else {
        return AlgorithmSize::new(0.0, 0.0);
    };
    if line.vertical {
        let (inline, lines) = line.broken(available.height);
        return AlgorithmSize::new(lines.iter().sum(), inline);
    }
    let (inline, lines) = line.broken(available.width);
    AlgorithmSize::new(
        known.width.unwrap_or(inline),
        known.height.unwrap_or(lines.iter().sum()),
    )
}

fn px(value: f32) -> BlockSizeValue {
    BlockSizeValue::Length(FlowLength::px(value))
}

fn share(percentage: f32) -> BlockSizeValue {
    BlockSizeValue::Length(FlowLength::percent(percentage))
}

fn dimension(value: BlockSizeValue) -> LengthPercentageAuto {
    match value {
        BlockSizeValue::Length(length) if length.percentage != 0.0 => {
            LengthPercentageAuto::percent(length.percentage)
        },
        BlockSizeValue::Length(length) => LengthPercentageAuto::length(length.px),
        _ => LengthPercentageAuto::auto(),
    }
}

fn lowered(style: BlockStyle) -> Style {
    let size = |size: BlockDimensions<BlockSizeValue>| taffy::Size {
        width: dimension(size.width),
        height: dimension(size.height),
    };
    Style {
        display: Display::Block,
        size: size(style.size).map(Dimension::from),
        min_size: size(style.min_size),
        max_size: size(style.max_size),
        item_is_replaced: style.replaced,
        ..Style::default()
    }
}

fn sized(width: BlockSizeValue, height: BlockSizeValue) -> BlockStyle {
    BlockStyle {
        size: BlockDimensions::new(width, height),
        ..BlockStyle::default()
    }
}

const AUTO: BlockSizeValue = BlockSizeValue::Auto;

fn text(tree: &mut Tree, items: &[Item], boxes: &[AlgorithmNodeId]) -> AlgorithmNodeId {
    text_in(tree, LTR, items, boxes)
}

fn text_in(
    tree: &mut Tree,
    flow: FlowAxes,
    items: &[Item],
    boxes: &[AlgorithmNodeId],
) -> AlgorithmNodeId {
    let line = Line {
        items: items.to_vec(),
        vertical: !flow.is_horizontal(),
        ..Line::default()
    };
    let style = Style {
        display: Display::Block,
        ..Style::default()
    };
    let node = tree.new_leaf_with_line_boxes(
        BlockStyle::anonymous(flow, flow),
        style,
        line,
        boxes,
        "text",
    );
    if !flow.is_horizontal() {
        tree.enable_vertical_leaf_intrinsics(node);
    }
    node
}

fn block(tree: &mut Tree, style: BlockStyle, children: &[AlgorithmNodeId]) -> AlgorithmNodeId {
    tree.new_with_children_and_block_style(
        AlgorithmKind::Block,
        style,
        lowered(style),
        children,
        "block",
    )
}

fn inline_block(
    tree: &mut Tree,
    mut style: BlockStyle,
    children: &[AlgorithmNodeId],
) -> AlgorithmNodeId {
    style.shrink_to_fit = style.size.width == AUTO;
    block(tree, style, children)
}

fn words(tree: &mut Tree, style: BlockStyle, items: &[f32]) -> AlgorithmNodeId {
    let items = items.iter().copied().map(Word).collect::<Vec<_>>();
    let line = text(tree, &items, &[]);
    inline_block(tree, style, &[line])
}

fn lay_out(tree: &mut Tree, root: AlgorithmNodeId, width: f32) {
    MEASURED.set(0);
    tree.compute_layout_with_measure(
        root,
        AlgorithmSize::new(
            AlgorithmAvailableSpace::Definite(width),
            AlgorithmAvailableSpace::Definite(1000.0),
        ),
        measure,
    );
}

fn page(tree: &mut Tree, width: f32, children: &[AlgorithmNodeId]) {
    let root = block(tree, sized(px(width), AUTO), children);
    lay_out(tree, root, width);
}

fn size(tree: &Tree, node: AlgorithmNodeId) -> (f32, f32) {
    let layout = tree.layout(node);
    (layout.width, layout.height)
}

#[test]
fn a_box_is_as_wide_as_its_own_line_and_shares_the_line_outside() {
    let mut tree = Tree::with_lines();
    let inner = words(&mut tree, BlockStyle::default(), &[30.0, 10.0, 40.0]);
    let line = text(&mut tree, &[Word(20.0), Atomic, Word(20.0)], &[inner]);
    page(&mut tree, 200.0, &[line]);

    assert_eq!(size(&tree, inner), (80.0, 10.0));
    assert_eq!(size(&tree, line), (200.0, 10.0));
}

#[test]
fn a_box_without_room_wraps_its_own_line() {
    let mut tree = Tree::with_lines();
    let inner = words(&mut tree, BlockStyle::default(), &[30.0, 40.0]);
    let line = text(&mut tree, &[Atomic], &[inner]);
    page(&mut tree, 60.0, &[line]);

    assert_eq!(size(&tree, inner), (60.0, 20.0));
    assert_eq!(size(&tree, line), (60.0, 20.0));
}

#[test]
fn percentages_resolve_against_the_line_that_holds_the_box() {
    let mut tree = Tree::with_lines();
    let innermost = words(&mut tree, sized(share(0.5), AUTO), &[10.0]);
    let inner_line = text(&mut tree, &[Atomic], &[innermost]);
    let inner = inline_block(&mut tree, sized(share(0.5), AUTO), &[inner_line]);
    let line = text(&mut tree, &[Atomic], &[inner]);
    page(&mut tree, 200.0, &[line]);

    assert_eq!(size(&tree, inner), (100.0, 10.0));
    assert_eq!(size(&tree, innermost), (50.0, 10.0));
}

#[test]
fn percentage_heights_look_through_the_anonymous_block_around_the_line() {
    let mut tree = Tree::with_lines();
    let inner = words(&mut tree, sized(px(20.0), share(0.5)), &[10.0]);
    let line = text(&mut tree, &[Atomic], &[inner]);
    let anonymous = block(&mut tree, BlockStyle::anonymous(LTR, LTR), &[line]);
    let parent = block(&mut tree, sized(AUTO, px(80.0)), &[anonymous]);
    page(&mut tree, 200.0, &[parent]);

    assert_eq!(size(&tree, inner), (20.0, 40.0));
}

#[test]
fn a_percentage_contributes_its_content_and_then_resolves() {
    let mut tree = Tree::with_lines();
    let inner = words(&mut tree, sized(share(0.5), AUTO), &[50.0, 30.0]);
    let line = text(&mut tree, &[Atomic], &[inner]);
    let outer = inline_block(&mut tree, BlockStyle::default(), &[line]);
    let outside = text(&mut tree, &[Atomic], &[outer]);
    page(&mut tree, 300.0, &[outside]);

    assert_eq!(size(&tree, outer).0, 80.0);
    assert_eq!(size(&tree, inner), (40.0, 20.0));
}

#[test]
fn a_float_shrinks_to_the_boxes_on_its_line() {
    let mut tree = Tree::with_lines();
    let inner = words(&mut tree, BlockStyle::default(), &[30.0, 20.0]);
    let line = text(&mut tree, &[Word(10.0), Atomic], &[inner]);
    let style = BlockStyle {
        float: FloatSide::Left,
        shrink_to_fit: true,
        establishes_bfc: true,
        ..BlockStyle::default()
    };
    let float = block(&mut tree, style, &[line]);
    page(&mut tree, 300.0, &[float]);
    assert_eq!(size(&tree, float), (60.0, 10.0));
    assert_eq!(size(&tree, inner), (50.0, 10.0));
}

#[test]
fn limits_apply_in_the_order_maximum_then_minimum() {
    let mut tree = Tree::with_lines();
    let limited = |tree: &mut Tree, minimum: f32, maximum: BlockSizeValue| {
        let style = BlockStyle {
            min_size: BlockDimensions::new(px(minimum), AUTO),
            max_size: BlockDimensions::new(maximum, BlockSizeValue::None),
            ..BlockStyle::default()
        };
        words(tree, style, &[50.0, 50.0])
    };
    let by_maximum = limited(&mut tree, 0.0, share(0.25));
    let by_minimum = limited(&mut tree, 80.0, px(60.0));
    let line = text(&mut tree, &[Atomic, Atomic], &[by_maximum, by_minimum]);
    page(&mut tree, 200.0, &[line]);

    assert_eq!(size(&tree, by_maximum), (50.0, 20.0));
    assert_eq!(size(&tree, by_minimum), (80.0, 20.0));
}

#[test]
fn keywords_size_a_box_by_its_content() {
    let mut tree = Tree::with_lines();
    let boxes = [
        (BlockSizeValue::MinContent, 50.0),
        (BlockSizeValue::MaxContent, 120.0),
        (BlockSizeValue::FitContentWithin(FlowLength::px(60.0)), 60.0),
        (BlockSizeValue::FitContentWithin(FlowLength::px(20.0)), 50.0),
    ]
    .map(|(width, used)| {
        (
            words(&mut tree, sized(width, AUTO), &[50.0, 40.0, 30.0]),
            used,
        )
    });
    let line = text(&mut tree, &[Atomic; 4], &boxes.map(|(node, _)| node));
    page(&mut tree, 100.0, &[line]);

    for (node, used) in boxes {
        assert_eq!(size(&tree, node).0, used);
    }
}

#[test]
fn a_ratio_gives_the_height_but_not_less_than_the_content() {
    let mut tree = Tree::with_lines();
    let ratio = |tree: &mut Tree, width: BlockSizeValue, height, ratio, items: &[f32]| {
        let style = BlockStyle {
            aspect_ratio: BoxRatio::of_content(ratio),
            ..sized(width, height)
        };
        words(tree, style, items)
    };
    let wide = ratio(&mut tree, px(60.0), AUTO, 2.0, &[10.0]);
    let full = ratio(&mut tree, px(60.0), AUTO, 6.0, &[40.0, 40.0]);
    let tall = ratio(&mut tree, AUTO, px(30.0), 1.5, &[10.0]);
    let line = text(&mut tree, &[Atomic; 3], &[wide, full, tall]);
    page(&mut tree, 300.0, &[line]);

    assert_eq!(size(&tree, wide), (60.0, 30.0));
    assert_eq!(size(&tree, full), (60.0, 20.0));
    assert_eq!(size(&tree, tall), (45.0, 30.0));
}

#[test]
fn replaced_boxes_follow_percentages_of_the_line() {
    let mut tree = Tree::with_lines();
    let mut image = |max_width: BlockSizeValue| {
        let style = BlockStyle {
            replaced: true,
            max_size: BlockDimensions::new(max_width, BlockSizeValue::None),
            aspect_ratio: BoxRatio::of_content(2.0),
            ..sized(px(80.0), AUTO)
        };
        tree.new_with_children_and_block_style(
            AlgorithmKind::Leaf,
            style,
            lowered(style),
            &[],
            "image",
        )
    };
    let limited = image(share(0.5));
    let free = image(BlockSizeValue::None);
    let line = text(&mut tree, &[Atomic; 2], &[limited, free]);
    page(&mut tree, 100.0, &[line]);

    assert_eq!(size(&tree, limited), (50.0, 25.0));
    assert_eq!(size(&tree, free), (80.0, 40.0));
}

#[test]
fn a_flex_container_in_a_line_sizes_itself_by_its_items() {
    let mut tree = Tree::with_lines();
    let first = text(&mut tree, &[Word(30.0)], &[]);
    let second = text(&mut tree, &[Word(45.0)], &[]);
    let flex = tree.new_with_children_and_block_style(
        AlgorithmKind::Flex,
        BlockStyle::default(),
        Style {
            display: Display::Flex,
            ..Style::default()
        },
        &[first, second],
        "flex",
    );
    let line = text(&mut tree, &[Atomic], &[flex]);
    page(&mut tree, 200.0, &[line]);

    assert_eq!(size(&tree, flex), (75.0, 10.0));
    assert_eq!(tree.layout(second).x, 30.0);
}

#[test]
fn a_box_and_what_it_holds_keep_their_fractions() {
    let mut tree = Tree::with_lines();
    let child = block(&mut tree, sized(px(12.3), px(4.6)), &[]);
    let inner = inline_block(&mut tree, sized(px(33.4), px(20.7)), &[child]);
    let line = text(&mut tree, &[Atomic], &[inner]);
    let outer = block(&mut tree, sized(px(80.6), px(30.2)), &[line]);
    page(&mut tree, 100.0, &[outer]);

    assert_eq!(size(&tree, outer), (81.0, 30.0));
    assert_eq!(size(&tree, inner), (33.4, 20.7));
    assert_eq!(size(&tree, child), (12.3, 4.6));
}

#[test]
fn a_box_reports_the_baselines_of_its_lines() {
    let mut tree = Tree::with_lines();
    let first = text(&mut tree, &[Word(40.0), Word(40.0)], &[]);
    let spacer = block(&mut tree, sized(px(5.0), px(7.0)), &[]);
    let last = text(&mut tree, &[Word(40.0), Word(40.0)], &[]);
    let inner = inline_block(&mut tree, sized(px(50.0), AUTO), &[first, spacer, last]);
    let empty = inline_block(&mut tree, sized(px(5.0), px(5.0)), &[]);
    let line = text(&mut tree, &[Atomic, Atomic], &[inner, empty]);
    page(&mut tree, 200.0, &[line]);

    let boxes = &tree.context(line).expect("a line").boxes;
    assert_eq!(boxes[0].size, AlgorithmSize::new(50.0, 47.0));
    assert_eq!(boxes[0].contribution, None);
    assert_eq!(
        boxes[0].baselines,
        Baselines {
            first: Some(ASCENT),
            last: Some(20.0 + 7.0 + 10.0 + ASCENT),
        }
    );
    assert_eq!(boxes[1].baselines, Baselines::default());
}

#[test]
fn flex_items_align_on_the_baseline_of_their_lines() {
    let mut tree = Tree::with_lines();
    let tall = text(&mut tree, &[Word(40.0)], &[]);
    let padded = Style {
        padding: taffy::Rect {
            top: LengthPercentage::length(20.0),
            ..taffy::Rect::zero()
        },
        ..Style::default()
    };
    let tall = tree.new_with_children_and_block_style(
        AlgorithmKind::Flex,
        BlockStyle::default(),
        padded,
        &[tall],
        "tall",
    );
    let short = text(&mut tree, &[Word(40.0)], &[]);
    let flex = tree.new_with_children_and_block_style(
        AlgorithmKind::Flex,
        BlockStyle::default(),
        Style {
            display: Display::Flex,
            align_items: taffy::AlignItems::BASELINE,
            ..Style::default()
        },
        &[tall, short],
        "flex",
    );
    page(&mut tree, 200.0, &[flex]);

    assert_eq!(tree.layout(tall).y, 0.0);
    assert_eq!(tree.layout(short).y, 20.0);
}

#[test]
fn a_turned_box_shrinks_in_the_axis_of_the_line() {
    let mut tree = Tree::with_lines();
    let vertical = FlowAxes::new(WritingMode::VerticalRl, Direction::Ltr);
    let column = text_in(&mut tree, vertical, &[Word(30.0), Word(40.0)], &[]);
    let style = BlockStyle {
        flow: vertical,
        containing_flow: LTR,
        ..sized(AUTO, px(50.0))
    };
    let turned = inline_block(&mut tree, style, &[column]);
    let line = text(&mut tree, &[Word(10.0), Atomic], &[turned]);
    page(&mut tree, 200.0, &[line]);

    assert_eq!(size(&tree, turned), (20.0, 50.0));
    assert_eq!(size(&tree, line).1, 50.0);
}

#[test]
fn boxes_on_a_vertical_line_are_sized_along_it() {
    let mut tree = Tree::with_lines();
    let vertical = FlowAxes::new(WritingMode::VerticalRl, Direction::Ltr);
    let column = text_in(&mut tree, vertical, &[Word(30.0), Word(40.0)], &[]);
    let style = BlockStyle {
        flow: vertical,
        containing_flow: vertical,
        shrink_to_fit: true,
        ..BlockStyle::default()
    };
    let inner = block(&mut tree, style, &[column]);
    let line = text_in(&mut tree, vertical, &[Word(10.0), Atomic], &[inner]);
    let root = block(
        &mut tree,
        BlockStyle {
            flow: vertical,
            containing_flow: LTR,
            ..sized(px(100.0), px(200.0))
        },
        &[line],
    );
    lay_out(&mut tree, root, 100.0);

    assert_eq!(size(&tree, inner), (10.0, 70.0));
}

#[test]
fn asking_for_a_size_leaves_the_last_layout_in_place() {
    let mut tree = Tree::with_lines();
    let innermost = words(&mut tree, sized(share(0.5), AUTO), &[20.0, 20.0]);
    let inner_line = text(&mut tree, &[Atomic], &[innermost]);
    let inner = inline_block(&mut tree, sized(share(0.5), AUTO), &[inner_line]);
    let line = text(&mut tree, &[Atomic], &[inner]);
    let item = tree.new_with_children_and_block_style(
        AlgorithmKind::Block,
        BlockStyle::default(),
        Style {
            display: Display::Block,
            flex_grow: 1.0,
            ..Style::default()
        },
        &[line],
        "item",
    );
    let column = tree.new_with_children_and_block_style(
        AlgorithmKind::Flex,
        BlockStyle::default(),
        Style {
            display: Display::Flex,
            flex_direction: taffy::FlexDirection::Column,
            ..Style::default()
        },
        &[item],
        "column",
    );
    page(&mut tree, 120.0, &[column]);

    assert_eq!(size(&tree, inner), (60.0, 20.0));
    assert_eq!(size(&tree, innermost), (30.0, 20.0));
    let held = |node| tree.context(node).expect("a line").boxes[0];
    assert_eq!(held(line).size, AlgorithmSize::new(60.0, 20.0));
    assert_eq!(held(inner_line).size, AlgorithmSize::new(30.0, 20.0));
}

#[test]
fn nesting_boxes_does_not_multiply_the_work() {
    let measured = |depth: usize| {
        let mut tree = Tree::with_lines();
        let mut node = words(&mut tree, BlockStyle::default(), &[30.0, 10.0]);
        for _ in 0..depth {
            let line = text(&mut tree, &[Word(1.0), Atomic], &[node]);
            node = inline_block(&mut tree, BlockStyle::default(), &[line]);
        }
        let line = text(&mut tree, &[Atomic], &[node]);
        page(&mut tree, 500.0, &[line]);
        assert_eq!(size(&tree, node), (40.0 + depth as f32, 10.0));
        MEASURED.get()
    };
    let (short, long) = (measured(10), measured(20));
    assert!(long <= short * 2 + 4, "{short} then {long}");
}
