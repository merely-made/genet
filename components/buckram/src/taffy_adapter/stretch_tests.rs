use super::sample::*;
use super::*;
use crate::{BlockDimensions, BoxRatio, ContentAlignment, ContentPosition, OverflowAlignment};
use crate::{SelfAlignment, SelfPosition};

const STRETCH: BlockSizeValue = BlockSizeValue::Stretch;

fn margins(top: f32, right: f32, bottom: f32, left: f32) -> PhysicalSides<FlowLengthAuto> {
    let sides = PhysicalSides {
        top,
        right,
        bottom,
        left,
    };
    sides.map(|margin| FlowLengthAuto::Value(FlowLength::px(margin)))
}

fn in_a_block(parent: BlockStyle, child: BlockStyle) -> (f32, f32) {
    let mut tree = Tree::new();
    let child = add(&mut tree, AlgorithmKind::Block, child, &[]);
    let parent = add(&mut tree, AlgorithmKind::Block, parent, &[child]);
    let root = add(
        &mut tree,
        AlgorithmKind::Block,
        sized(px(800.0), AUTO),
        &[parent],
    );
    size_in(&mut tree, root, child)
}

#[test]
fn a_stretched_box_leaves_room_for_the_margins_that_stay_inside_its_parent() {
    let child = BlockStyle {
        margin: margins(10.0, 20.0, 30.0, 40.0),
        ..sized(STRETCH, STRETCH)
    };
    let open = sized(px(200.0), px(100.0));
    let closed = BlockStyle {
        establishes_bfc: true,
        ..open
    };
    let edge = |top, bottom| BlockStyle {
        border: PhysicalSides {
            top,
            bottom,
            ..PhysicalSides::splat(0.0)
        },
        ..open
    };

    assert_eq!(in_a_block(closed, child), (140.0, 60.0));
    assert_eq!(in_a_block(open, child), (140.0, 100.0));
    assert_eq!(in_a_block(edge(1.0, 0.0), child), (140.0, 90.0));
    assert_eq!(in_a_block(edge(0.0, 1.0), child), (140.0, 70.0));
}

#[test]
fn a_stretched_size_is_automatic_without_a_size_to_fill() {
    let parent = sized(px(200.0), AUTO);
    assert_eq!(in_a_block(parent, sized(AUTO, STRETCH)), (200.0, 0.0));
    let floor = BlockStyle {
        min_size: BlockDimensions::new(AUTO, STRETCH),
        ..sized(AUTO, px(20.0))
    };
    let ceiling = BlockStyle {
        max_size: BlockDimensions::new(NONE, STRETCH),
        ..sized(AUTO, px(20.0))
    };
    assert_eq!(in_a_block(parent, floor), (200.0, 20.0));
    assert_eq!(in_a_block(parent, ceiling), (200.0, 20.0));
}

#[test]
fn stretched_limits_use_the_same_space() {
    let parent = BlockStyle {
        establishes_bfc: true,
        ..sized(px(200.0), px(100.0))
    };
    let margin = margins(10.0, 10.0, 10.0, 10.0);
    let floor = BlockStyle {
        margin,
        min_size: BlockDimensions::new(STRETCH, STRETCH),
        ..sized(px(20.0), px(20.0))
    };
    let ceiling = BlockStyle {
        margin,
        max_size: BlockDimensions::new(STRETCH, STRETCH),
        ..sized(px(500.0), px(500.0))
    };
    assert_eq!(in_a_block(parent, floor), (180.0, 80.0));
    assert_eq!(in_a_block(parent, ceiling), (180.0, 80.0));
}

#[test]
fn a_ratio_follows_a_stretched_side() {
    let parent = BlockStyle {
        establishes_bfc: true,
        ..sized(px(200.0), px(60.0))
    };
    let with_ratio = |style: BlockStyle| BlockStyle {
        aspect_ratio: BoxRatio::new(2.0, style.box_sizing),
        ..style
    };
    assert_eq!(
        in_a_block(parent, with_ratio(sized(STRETCH, AUTO))),
        (200.0, 100.0)
    );
    let sideways = BlockStyle {
        shrink_to_fit: true,
        ..sized(AUTO, STRETCH)
    };
    assert_eq!(in_a_block(parent, with_ratio(sideways)), (120.0, 60.0));
}

#[test]
fn a_child_with_a_percentage_resolves_against_a_stretched_height() {
    let mut tree = Tree::new();
    let half = BlockSizeValue::Length(FlowLength::percent(0.5));
    let inner = add(&mut tree, AlgorithmKind::Block, sized(AUTO, half), &[]);
    let filled = add(
        &mut tree,
        AlgorithmKind::Block,
        sized(AUTO, STRETCH),
        &[inner],
    );
    let root = add(
        &mut tree,
        AlgorithmKind::Block,
        sized(px(200.0), px(100.0)),
        &[filled],
    );
    assert_eq!(size_in(&mut tree, root, inner), (200.0, 50.0));
}

fn aligned_child(parent: BlockStyle, child: BlockStyle) -> (f32, f32) {
    let mut tree = Tree::new();
    let child = add(&mut tree, AlgorithmKind::Block, child, &[]);
    let root = add(&mut tree, AlgorithmKind::Block, parent, &[child]);
    lay_out(&mut tree, root);
    let layout = tree.layout(child);
    (layout.x, layout.y)
}

#[test]
fn a_block_moves_its_content_along_the_block_axis() {
    let at = |position, overflow, content: f32| {
        let parent = BlockStyle {
            establishes_bfc: true,
            align_content: ContentAlignment { position, overflow },
            ..sized(px(200.0), px(100.0))
        };
        aligned_child(parent, sized(AUTO, px(content))).1
    };
    use ContentPosition::{Center, End, Normal, SpaceAround, SpaceBetween, Start, Stretch};
    use OverflowAlignment::{Default, Safe, Unsafe};
    for (position, small, large) in [
        (Normal, 0.0, 0.0),
        (Start, 0.0, 0.0),
        (Stretch, 0.0, 0.0),
        (SpaceBetween, 0.0, 0.0),
        (SpaceAround, 40.0, 0.0),
        (Center, 40.0, -10.0),
        (End, 80.0, -20.0),
    ] {
        assert_eq!(at(position, Default, 20.0), small, "{position:?}");
        assert_eq!(at(position, Default, 120.0), 0.0, "{position:?}");
        assert_eq!(at(position, Safe, 120.0), 0.0, "{position:?}");
        assert_eq!(at(position, Unsafe, 120.0), large, "{position:?}");
    }
}

#[test]
fn a_block_is_placed_in_the_space_its_container_leaves() {
    let parent = BlockStyle {
        establishes_bfc: true,
        ..sized(px(200.0), AUTO)
    };
    let at = |position, overflow, width: f32, margin| {
        let child = BlockStyle {
            justify_self: SelfAlignment { position, overflow },
            margin,
            ..sized(px(width), px(10.0))
        };
        aligned_child(parent, child).0
    };
    use OverflowAlignment::{Default, Safe};
    use SelfPosition::{Center, End, Start};
    let some = margins(0.0, 30.0, 0.0, 10.0);
    for (position, small, large) in [
        (Start, 10.0, 10.0),
        (Center, 65.0, -10.0),
        (End, 120.0, -30.0),
    ] {
        assert_eq!(at(position, Default, 50.0, some), small, "{position:?}");
        assert_eq!(at(position, Default, 200.0, some), large, "{position:?}");
        assert_eq!(at(position, Safe, 200.0, some), 10.0, "{position:?}");
    }
    let auto = PhysicalSides::splat(FlowLengthAuto::Auto);
    assert_eq!(at(End, Default, 50.0, auto), 75.0);
}
