use taffy::Dimension;
use taffy::style::ExpandedDimension;

use super::*;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct BasisUse {
    pub(super) layout: bool,
    pub(super) stretches: bool,
    pub(super) content: bool,
    pub(super) contribution: bool,
    pub(super) inline_limits: bool,
    pub(super) block_limits: bool,
}

impl AlgorithmCore {
    pub(super) fn note_basis_use(&mut self, id: AlgorithmNodeId) -> bool {
        let basis_use = self.basis_use(id);
        let pulls_up = self.children_pull_up(id);
        let node = &mut self.nodes[id.index()];
        let changed = node.basis_use != basis_use || node.pulls_up != pulls_up;
        node.basis_use = basis_use;
        node.pulls_up = pulls_up;
        changed
    }

    fn basis_use(&self, id: AlgorithmNodeId) -> BasisUse {
        let node = &self.nodes[id.index()];
        let style = node.block_style;
        let stretches = style.stretches(!style.containing_flow.is_horizontal());
        let own = stretches || sizes_follow_the_containing_block(node);
        let orthogonal = style.flow.is_horizontal() != style.containing_flow.is_horizontal();
        let passes_on = style.anonymous || node.kind == AlgorithmKind::Leaf;
        let below = |uses: fn(BasisUse) -> bool| {
            node.children.iter().any(|child| {
                let child = &self.nodes[child.index()];
                !child.block_style.is_out_of_flow() && uses(child.basis_use)
            })
        };
        let layout = own
            || orthogonal
            || node.table_grid.is_some()
            || (passes_on && below(|child| child.layout));
        let content = matches!(node.kind, AlgorithmKind::Flex | AlgorithmKind::Grid)
            || below(|child| child.contribution);
        let keeps_ratio = style.replaced || style.aspect_ratio.is_some();
        let repeats = |axis| {
            let grid = node.grid_container.as_deref();
            grid.is_some_and(|grid| grid.templates.get(axis).auto_repetition().is_some())
        };
        let wraps_columns = node.kind == AlgorithmKind::Flex
            && node.style.flex_wrap != taffy::FlexWrap::NoWrap
            && run::in_columns(node) == style.flow.is_horizontal();
        BasisUse {
            layout,
            stretches: stretches || (passes_on && below(|child| child.stretches)),
            content,
            contribution: orthogonal || (own && keeps_ratio) || (layout && content),
            inline_limits: repeats(css_flow::LogicalAxis::Inline),
            block_limits: repeats(css_flow::LogicalAxis::Block) || wraps_columns,
        }
    }

    fn children_pull_up(&self, id: AlgorithmNodeId) -> bool {
        let node = &self.nodes[id.index()];
        node.kind == AlgorithmKind::Block
            && node.children.iter().any(|&id| {
                let child = &self.nodes[id.index()];
                let style = child.block_style;
                let margin = style.containing_flow.logical_sides(style.margin);
                let negative = |margin| {
                    matches!(margin, FlowLengthAuto::Value(margin) if margin.may_be_negative())
                };
                !style.is_out_of_flow()
                    && (style.has_nonlinear_lengths
                        || negative(margin.block_start)
                        || negative(margin.block_end)
                        || (child.pulls_up && !self.avoids_floats(id)))
            })
    }

    pub(super) fn avoids_floats(&self, id: AlgorithmNodeId) -> bool {
        let node = &self.nodes[id.index()];
        let style = node.block_style;
        style.float == FloatSide::None
            && (style.establishes_bfc
                || style.replaced
                || node.columns.is_some()
                || node.table_grid.is_some()
                || node.table_wrapper_inline_size.is_some()
                || style.flow.writing_mode != style.containing_flow.writing_mode
                || matches!(
                    node.kind,
                    AlgorithmKind::Flex | AlgorithmKind::Grid | AlgorithmKind::Table
                ))
    }
}

fn sizes_follow_the_containing_block(node: &AlgorithmNode) -> bool {
    let horizontal = node.block_style.containing_flow.is_horizontal();
    let relative = |sizes: crate::BlockDimensions<BlockSizeValue>,
                    lowered: taffy::Size<Dimension>| {
        let (size, lowered) = if horizontal {
            (sizes.height, lowered.height)
        } else {
            (sizes.width, lowered.width)
        };
        matches!(size, BlockSizeValue::Length(length) | BlockSizeValue::FitContentWithin(length)
            if length.has_percentage())
            || matches!(
                lowered.expand(),
                ExpandedDimension::Percent(_) | ExpandedDimension::Calc(_)
            )
    };
    let style = &node.style;
    relative(node.block_style.size, style.size)
        || relative(
            node.block_style.min_size,
            style.min_size.map(Dimension::from),
        )
        || relative(
            node.block_style.max_size,
            style.max_size.map(Dimension::from),
        )
}
