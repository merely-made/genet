use super::block_children::BlockChild;
use super::*;

impl AlgorithmRun<'_> {
    pub(super) fn predicted_margins(
        &self,
        context: &BlockFormattingContext,
        child: &BlockChild,
    ) -> BlockMarginState {
        let own = own_margins(child.style);
        if context.float_exclusion_count() == 0 {
            return own;
        }
        if let Some(margins) = self.tree.nodes[child.id.index()].block_margins {
            return margins;
        }
        let mut margins = own;
        let mut parent = child.id;
        let mut parent_style = child.style;
        while parent_style
            .child_margin_collapse(0.0, None, false, false)
            .block_start
        {
            let mut first = None;
            for &id in self.tree.nodes[parent.index()].block_children() {
                let node = &self.tree.nodes[id.index()];
                let edges = self.used_edges(id, child.containing());
                let style = self.settled_style(id, child.space.physical(), &edges);
                if style.float != FloatSide::None
                    || style.is_out_of_flow()
                    || node.kind == AlgorithmKind::Hidden
                {
                    continue;
                }
                if style.clear != ClearSide::None || node.has_context {
                    break;
                }
                let sides = own_margins(style);
                margins.block_start = margins.block_start.collapse_with(sides.block_start);
                let empty = node.kind == AlgorithmKind::Leaf
                    && !self.tree.avoids_floats(id)
                    && style.can_collapse_through(0.0, None, false, false, true);
                if !empty {
                    first = (node.kind == AlgorithmKind::Block && !style.establishes_bfc)
                        .then_some((id, style));
                    break;
                }
                margins.block_start = margins.block_start.collapse_with(sides.block_end);
            }
            let Some((id, style)) = first else {
                break;
            };
            parent = id;
            parent_style = style;
        }
        margins
    }

    pub(super) fn child_margin_state(
        &self,
        child: AlgorithmNodeId,
        style: BlockStyle,
        output: &LayoutOutput,
    ) -> BlockMarginState {
        let node = &self.tree.nodes[child.index()];
        if node.kind == AlgorithmKind::Block
            && let Some(margins) = node.block_margins
        {
            return margins;
        }
        let size = style.containing_flow.logical_size(border_box_size(output));
        let collapses_through = size.block == 0.0
            && !style.replaced
            && node.line_baselines == Baselines::default()
            && style.can_collapse_through(0.0, None, false, false, true);
        BlockMarginState {
            collapses_through,
            ..own_margins(style)
        }
    }
}

impl AlgorithmCore {
    pub(super) fn open_sides_around(&self, id: AlgorithmNodeId) -> taffy::Line<bool> {
        let node = &self.nodes[id.index()];
        match node.parent {
            Some(parent) if node.basis_use.stretches => self.open_sides(parent),
            _ => taffy::Line::FALSE,
        }
    }

    fn open_sides(&self, id: AlgorithmNodeId) -> taffy::Line<bool> {
        let node = &self.nodes[id.index()];
        let style = node.block_style;
        let Some(parent) = node.parent else {
            return taffy::Line::FALSE;
        };
        if style.anonymous {
            return self.open_sides(parent);
        }
        let contains_margins = node.kind != AlgorithmKind::Block
            || self.nodes[parent.index()].kind != AlgorithmKind::Block
            || self.contains_floats(id);
        let padding = style.flow.logical_sides(style.padding);
        let border = style.flow.logical_sides(style.border);
        let open =
            |padding, border| !contains_margins && padding == FlowLength::ZERO && border == 0.0;
        taffy::Line {
            start: open(padding.block_start, border.block_start),
            end: open(padding.block_end, border.block_end),
        }
    }

    fn contains_floats(&self, id: AlgorithmNodeId) -> bool {
        let node = &self.nodes[id.index()];
        let style = node.block_style;
        style.establishes_bfc
            || style.is_root_element
            || style.float != FloatSide::None
            || style.is_out_of_flow()
            || style.flow.writing_mode != style.containing_flow.writing_mode
            || node.spans_columns
            || node.columns.is_some()
    }
}

pub(super) fn own_margins(style: BlockStyle) -> BlockMarginState {
    BlockMarginState::from_box(
        style,
        0.0,
        CollapsedMargin::ZERO,
        CollapsedMargin::ZERO,
        crate::BlockMarginCollapse::NONE,
        false,
    )
}
