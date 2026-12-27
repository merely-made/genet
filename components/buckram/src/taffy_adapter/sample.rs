use taffy::prelude::{Dimension, Style};
use taffy::{LengthPercentage, LengthPercentageAuto};

use super::*;
use crate::BlockDimensions;

pub(super) type Tree = AlgorithmTree<(), u8>;
type Sizes = BlockDimensions<BlockSizeValue>;

pub(super) const AUTO: BlockSizeValue = BlockSizeValue::Auto;
pub(super) const NONE: BlockSizeValue = BlockSizeValue::None;

pub(super) fn px(value: f32) -> BlockSizeValue {
    BlockSizeValue::Length(FlowLength::px(value))
}

pub(super) fn sized(width: BlockSizeValue, height: BlockSizeValue) -> BlockStyle {
    BlockStyle {
        size: BlockDimensions::new(width, height),
        ..BlockStyle::default()
    }
}

pub(super) fn lowered(style: &BlockStyle) -> Style {
    let length = |size| match size {
        BlockSizeValue::Length(length) if length.has_percentage() => {
            LengthPercentageAuto::percent(length.percentage)
        },
        BlockSizeValue::Length(length) => LengthPercentageAuto::length(length.px),
        _ => LengthPercentageAuto::auto(),
    };
    let sizes = |sizes: Sizes| taffy::Size {
        width: length(sizes.width),
        height: length(sizes.height),
    };
    let padding = style
        .padding
        .map(|padding| LengthPercentage::length(padding.px));
    Style {
        size: sizes(style.size).map(Dimension::from),
        min_size: sizes(style.min_size),
        max_size: sizes(style.max_size),
        padding: taffy::Rect {
            left: padding.left,
            right: padding.right,
            top: padding.top,
            bottom: padding.bottom,
        },
        box_sizing: match style.box_sizing {
            BlockBoxSizing::ContentBox => taffy::BoxSizing::ContentBox,
            BlockBoxSizing::BorderBox => taffy::BoxSizing::BorderBox,
        },
        ..Style::default()
    }
}

pub(super) fn add(
    tree: &mut Tree,
    kind: AlgorithmKind,
    style: BlockStyle,
    children: &[AlgorithmNodeId],
) -> AlgorithmNodeId {
    let backend = lowered(&style);
    tree.new_with_children_and_block_style(kind, style, backend, children, 0)
}

pub(super) fn block(tree: &mut Tree, width: f32, height: f32) -> AlgorithmNodeId {
    add(
        tree,
        AlgorithmKind::Block,
        sized(px(width), px(height)),
        &[],
    )
}

pub(super) fn lay_out(tree: &mut Tree, root: AlgorithmNodeId) {
    tree.compute_layout_with_measure(
        root,
        AlgorithmSize::new(
            AlgorithmAvailableSpace::Definite(800.0),
            AlgorithmAvailableSpace::Definite(600.0),
        ),
        |_, _, _, _: Option<&mut ()>, _| AlgorithmSize::new(0.0, 0.0),
    );
}

pub(super) fn size_in(tree: &mut Tree, root: AlgorithmNodeId, node: AlgorithmNodeId) -> (f32, f32) {
    lay_out(tree, root);
    let layout = tree.layout(node);
    (layout.width, layout.height)
}
