use super::*;

#[derive(Clone, Copy, Default)]
pub(super) struct SpanSlice {
    pub(super) previous: Option<AlgorithmNodeId>,
    pub(super) following: bool,
    pub(super) consumed: f32,
}

impl<Context, Source> AlgorithmTree<Context, Source> {
    pub fn active_column_spanner(&self, id: AlgorithmNodeId) -> bool {
        let node = &self.nodes[id.index()];
        node.spans_columns
            && node
                .parent
                .and_then(|parent| self.block_columns(parent))
                .is_some_and(|columns| !columns.sections.is_empty())
    }

    pub fn column_slice(&self, id: AlgorithmNodeId) -> (bool, bool) {
        let slice = self.nodes[id.index()].span_slice;
        (slice.previous.is_some(), slice.following)
    }
}

impl<Context, Source: Clone> AlgorithmTree<Context, Source> {
    pub fn promote_column_spanners(
        &mut self,
        owner: AlgorithmNodeId,
        policy: impl Fn(&Source) -> (bool, bool),
    ) {
        let flow = self.nodes[owner.index()].block_style.flow;
        let mut pending = vec![(owner, true)];
        let mut ancestors = Vec::new();
        while let Some((id, reaches_owner)) = pending.pop() {
            let node = &self.nodes[id.index()];
            if node.kind == AlgorithmKind::Hidden {
                continue;
            }
            let style = node.block_style;
            if style.is_out_of_flow()
                || style.float != FloatSide::None
                || style.flow.is_horizontal() != flow.is_horizontal()
                || !matches!(node.kind, AlgorithmKind::Block | AlgorithmKind::Leaf)
            {
                return;
            }
            let passes = id == owner
                || (reaches_owner
                    && !node.spans_columns
                    && node.columns.is_none()
                    && !node.children.is_empty()
                    && node.kind == AlgorithmKind::Block
                    && !node.has_context
                    && !style.establishes_bfc
                    && !policy(self.source(id)).0);
            pending.extend(node.children.iter().map(|child| (*child, passes)));
            if passes && id != owner {
                ancestors.push(id);
            }
        }
        for id in ancestors.into_iter().rev() {
            let children = &self.nodes[id.index()].children;
            if !children
                .iter()
                .any(|child| self.nodes[child.index()].spans_columns)
            {
                continue;
            }
            let clone_edges = policy(self.source(id)).1;
            self.split_around_spans(id, clone_edges);
        }
    }

    fn split_around_spans(&mut self, id: AlgorithmNodeId, clone_edges: bool) {
        let parent = self.nodes[id.index()].parent.expect("intervening block");
        let children = std::mem::take(&mut self.nodes[id.index()].children);
        let original = self.nodes[id.index()].block_style;
        let avoidance = self.nodes[id.index()].column_break_avoidance;
        let mut parts = Vec::new();
        let mut previous = None;
        let mut start = 0;
        for end in 0..=children.len() {
            let span = children.get(end).copied();
            if span.is_some_and(|child| !self.nodes[child.index()].spans_columns) {
                continue;
            }
            let slice = &children[start..end];
            if slice.is_empty()
                && previous.is_some()
                && let Some(span) = span
            {
                self.nodes[span.index()].parent = Some(parent);
                parts.push(span);
                start = end + 1;
                continue;
            }
            let style = slice_style(original, previous.is_some(), span.is_some(), clone_edges);
            let piece = if previous.is_none() {
                self.nodes[id.index()].block_style = style;
                self.nodes[id.index()].children = slice.to_vec();
                id
            } else {
                for child in slice {
                    self.nodes[child.index()].parent = None;
                }
                self.new_with_children_and_block_style(
                    AlgorithmKind::Block,
                    style,
                    self.nodes[id.index()].style.clone(),
                    slice,
                    self.source(id).clone(),
                )
            };
            let node = &mut self.nodes[piece.index()];
            node.parent = Some(parent);
            node.span_slice = SpanSlice {
                previous,
                following: span.is_some(),
                consumed: 0.0,
            };
            node.column_break_avoidance = avoidance;
            parts.push(piece);
            if let Some(span) = span {
                self.nodes[span.index()].parent = Some(parent);
                parts.push(span);
            }
            previous = Some(piece);
            start = end + 1;
        }
        let siblings = &mut self.nodes[parent.index()].children;
        let index = siblings
            .iter()
            .position(|&child| child == id)
            .expect("attached ancestor");
        siblings.splice(index..=index, parts);
    }
}

fn slice_style(mut style: BlockStyle, before: bool, after: bool, clone_edges: bool) -> BlockStyle {
    let flow = style.flow;
    let mut margin = flow.logical_sides(style.margin);
    let mut padding = flow.logical_sides(style.padding);
    let mut border = flow.logical_sides(style.border);
    if before {
        margin.block_start = FlowLengthAuto::ZERO;
        if !clone_edges {
            padding.block_start = FlowLength::ZERO;
            border.block_start = 0.0;
        }
    }
    if after {
        margin.block_end = FlowLengthAuto::ZERO;
        if !clone_edges {
            padding.block_end = FlowLength::ZERO;
            border.block_end = 0.0;
        }
        if flow.is_horizontal() {
            style.size.height = BlockSizeValue::Auto;
            style.min_size.height = BlockSizeValue::Auto;
            style.max_size.height = BlockSizeValue::None;
        } else {
            style.size.width = BlockSizeValue::Auto;
            style.min_size.width = BlockSizeValue::Auto;
            style.max_size.width = BlockSizeValue::None;
        }
    }
    style.margin = flow.physical_sides(margin);
    style.padding = flow.physical_sides(padding);
    style.border = flow.physical_sides(border);
    style
}
