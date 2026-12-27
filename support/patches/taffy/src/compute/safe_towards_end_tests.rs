use crate::prelude::*;
use crate::style::{AlignItemsKeyword, AlignmentSafety};
use crate::{Layout, Overflow, Point};

const SAFETY: AlignmentSafety = AlignmentSafety::SafeTowardsEnd;

fn sized(width: f32, height: f32) -> Style {
    Style { size: Size { width: length(width), height: length(height) }, flex_shrink: 0.0, ..Style::default() }
}

fn flex() -> Style {
    Style { display: Display::Flex, ..sized(100.0, 100.0) }
}

fn lay_out<const N: usize>(container: Style, children: [Style; N]) -> [Layout; N] {
    let mut tree: TaffyTree<()> = TaffyTree::new();
    let children = children.map(|style| tree.new_leaf(style).unwrap());
    let root = tree.new_with_children(container, &children).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    children.map(|child| *tree.layout(child).unwrap())
}

#[test]
fn overflowing_flex_item_falls_back_to_the_end() {
    for keyword in [AlignSelf::START, AlignSelf::CENTER, AlignSelf::END, AlignSelf::FLEX_START, AlignSelf::STRETCH] {
        let item = Style { align_self: Some(keyword.with_safety(SAFETY)), ..sized(50.0, 150.0) };
        assert_eq!(lay_out(flex(), [item])[0].location.y, -50.0, "{keyword:?}");
    }
}

#[test]
fn fitting_flex_item_keeps_its_alignment() {
    for (keyword, y) in [(AlignSelf::START, 0.0), (AlignSelf::CENTER, 30.0), (AlignSelf::END, 60.0)] {
        let item = Style { align_self: Some(keyword.with_safety(SAFETY)), ..sized(50.0, 40.0) };
        assert_eq!(lay_out(flex(), [item])[0].location.y, y, "{keyword:?}");
    }
}

#[test]
fn stretch_fills_the_line_and_starts_at_the_end() {
    for alignment in [AlignItems::NORMAL, AlignItems::STRETCH] {
        let container = Style { align_items: alignment.with_safety(SAFETY), ..flex() };
        let auto = Style { size: Size { width: length(20.0), height: auto() }, ..Style::default() };
        let [stretched, definite] = lay_out(container, [auto, sized(20.0, 40.0)]);
        assert_eq!((stretched.location.y, stretched.size.height), (0.0, 100.0), "{alignment:?}");
        assert_eq!((definite.location.y, definite.size.height), (60.0, 40.0), "{alignment:?}");
    }
}

#[test]
fn stretched_lines_fill_the_container() {
    for alignment in [AlignContent::NORMAL, AlignContent::STRETCH] {
        let container = Style { flex_wrap: FlexWrap::Wrap, align_content: alignment.with_safety(SAFETY), ..flex() };
        let item = Style { size: Size { width: length(60.0), height: auto() }, ..Style::default() };
        let [first, second] = lay_out(container, [item.clone(), item]);
        assert_eq!((first.location.y, first.size.height), (0.0, 50.0), "{alignment:?}");
        assert_eq!((second.location.y, second.size.height), (50.0, 50.0), "{alignment:?}");
    }
}

#[test]
fn overflowing_content_falls_back_to_the_end() {
    for alignment in
        [AlignContent::CENTER, AlignContent::START, AlignContent::SPACE_BETWEEN, AlignContent::SPACE_AROUND]
    {
        let alignment = alignment.with_safety(SAFETY);
        let main = Style { justify_content: alignment, ..flex() };
        let [first, second] = lay_out(main, [sized(80.0, 10.0), sized(80.0, 10.0)]);
        assert_eq!((first.location.x, second.location.x), (-60.0, 20.0), "{alignment:?}");

        let cross = Style { flex_wrap: FlexWrap::Wrap, align_content: alignment, ..flex() };
        let [first, second] = lay_out(cross, [sized(60.0, 80.0), sized(60.0, 80.0)]);
        assert_eq!((first.location.y, second.location.y), (-60.0, 20.0), "{alignment:?}");
    }
}

#[test]
fn overflowing_positioned_box_falls_back_to_the_end() {
    let container = Style { position: Position::Relative, ..flex() };
    let item = Style {
        position: Position::Absolute,
        align_self: Some(AlignSelf::CENTER.with_safety(SAFETY)),
        ..sized(50.0, 150.0)
    };
    let inset =
        Style { inset: Rect { left: auto(), right: auto(), top: length(0.0), bottom: length(0.0) }, ..item.clone() };
    let fitting = Style { size: Size { width: length(50.0), height: length(40.0) }, ..item.clone() };
    let layouts = lay_out(container, [item, inset, fitting]);
    assert_eq!(layouts.map(|layout| layout.location.y), [-50.0, -50.0, 30.0]);
}

#[test]
fn stretch_starts_at_the_end_in_reversed_wrapping() {
    let container = Style { flex_wrap: FlexWrap::WrapReverse, ..flex() };
    for (height, y) in [(40.0, 60.0), (150.0, -50.0)] {
        let item = Style { align_self: Some(AlignSelf::STRETCH.with_safety(SAFETY)), ..sized(50.0, height) };
        assert_eq!(lay_out(container.clone(), [item])[0].location.y, y, "{height}");
    }
}

#[test]
fn stretch_keeps_the_static_position_of_a_positioned_box() {
    let mut tree: TaffyTree<()> = TaffyTree::new();
    let item = Style {
        position: Position::Absolute,
        align_self: Some(AlignSelf::STRETCH.with_safety(SAFETY)),
        ..sized(20.0, 150.0)
    };
    let item = tree.new_leaf(item).unwrap();
    let container = Style { position: Position::Static, ..sized(60.0, 50.0) };
    let container = tree.new_with_children(Style { display: Display::Flex, ..container }, &[item]).unwrap();
    let root = Style {
        display: Display::Flex,
        position: Position::Relative,
        padding: Rect { left: length(0.0), right: length(0.0), top: length(20.0), bottom: length(0.0) },
        align_items: AlignItems::START,
        ..sized(100.0, 100.0)
    };
    let root = tree.new_with_children(root, &[container]).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!([container, item].map(|node| tree.layout(node).unwrap().location.y), [20.0, -80.0]);
}

#[test]
fn scroll_container_items_fall_back_to_the_end() {
    let container = Style { overflow: Point { x: Overflow::Hidden, y: Overflow::Hidden }, ..flex() };
    let item = Style { align_self: Some(AlignSelf::CENTER.with_safety(SAFETY)), ..sized(50.0, 150.0) };
    assert_eq!(lay_out(container, [item])[0].location.y, -50.0);
}

#[cfg(feature = "block_layout")]
#[test]
fn overflowing_block_child_falls_back_to_the_end() {
    let container = Style { display: Display::Block, ..sized(100.0, 100.0) };
    let child = Style { justify_self: Some(AlignSelf::CENTER.with_safety(SAFETY)), ..sized(150.0, 10.0) };
    assert_eq!(lay_out(container, [child])[0].location.x, -50.0);
}

#[cfg(feature = "grid")]
#[test]
fn overflowing_grid_item_falls_back_to_the_end() {
    let container = Style {
        display: Display::Grid,
        grid_template_rows: vec![length(100.0)],
        grid_template_columns: vec![length(100.0)],
        ..sized(100.0, 100.0)
    };
    let item = Style { align_self: Some(AlignSelf::CENTER.with_safety(SAFETY)), ..sized(50.0, 150.0) };
    assert_eq!(lay_out(container, [item])[0].location.y, -50.0);
}

#[cfg(feature = "serde")]
#[test]
fn serialized_alignment_keeps_its_safety() {
    for alignment in [AlignItems::NORMAL, AlignItems::STRETCH, AlignItems::CENTER, AlignItems::SELF_END] {
        let alignment = alignment.with_safety(SAFETY);
        let text = serde_json::to_string(&alignment).unwrap();
        assert_eq!(serde_json::from_str::<AlignItems>(&text).unwrap(), alignment, "{text}");
    }
    for alignment in [AlignContent::NORMAL, AlignContent::SPACE_BETWEEN, AlignContent::END] {
        let alignment = alignment.with_safety(SAFETY);
        let text = serde_json::to_string(&alignment).unwrap();
        assert_eq!(serde_json::from_str::<AlignContent>(&text).unwrap(), alignment, "{text}");
    }
    assert_eq!(serde_json::to_string(&AlignItems::CENTER.with_safety(SAFETY)).unwrap(), "\"SafeTowardsEndCenter\"");
    assert_eq!(AlignItems::CENTER.with_safety(SAFETY).keyword(), AlignItemsKeyword::Center);
    for text in ["SafeTowardsEndSafeCenter", "SafeTowardsEndUnsafeEnd", "SafeTowardsEndSafeTowardsEndCenter"] {
        let text = format!("\"{text}\"");
        assert!(serde_json::from_str::<AlignItems>(&text).is_err(), "{text}");
        assert!(serde_json::from_str::<AlignContent>(&text).is_err(), "{text}");
    }
}
