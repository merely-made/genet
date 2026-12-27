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
            pending.extend(node.block_children().iter().map(|child| (*child, passes)));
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
        let lowered = self.nodes[id.index()].style.clone();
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
            let ends = SliceEnds {
                before: previous.is_some(),
                after: span.is_some(),
                clone_edges,
            };
            let style = ends.block_style(original);
            let lowered = ends.lowered(original.flow, lowered.clone());
            let piece = if previous.is_none() {
                let node = &mut self.nodes[id.index()];
                node.block_style = style;
                node.style = lowered;
                node.children = slice.to_vec();
                self.note_basis_use(id);
                id
            } else {
                for child in slice {
                    self.nodes[child.index()].parent = None;
                }
                self.new_with_children_and_block_style(
                    AlgorithmKind::Block,
                    style,
                    lowered,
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
        self.note_basis_use(parent);
    }
}

#[derive(Clone, Copy)]
struct SliceEnds {
    before: bool,
    after: bool,
    clone_edges: bool,
}

impl SliceEnds {
    fn cut<T>(
        self,
        flow: FlowAxes,
        sides: PhysicalSides<T>,
        zero: T,
        edges: bool,
    ) -> PhysicalSides<T>
    where
        T: Copy,
    {
        let mut sides = flow.logical_sides(sides);
        let cuts = !edges || !self.clone_edges;
        if self.before && cuts {
            sides.block_start = zero;
        }
        if self.after && cuts {
            sides.block_end = zero;
        }
        flow.physical_sides(sides)
    }

    fn block_style(self, mut style: BlockStyle) -> BlockStyle {
        let flow = style.flow;
        style.margin = self.cut(flow, style.margin, FlowLengthAuto::ZERO, false);
        style.padding = self.cut(flow, style.padding, FlowLength::ZERO, true);
        style.border = self.cut(flow, style.border, 0.0, true);
        if self.after {
            let (size, minimum, maximum) = if flow.is_horizontal() {
                (
                    &mut style.size.height,
                    &mut style.min_size.height,
                    &mut style.max_size.height,
                )
            } else {
                (
                    &mut style.size.width,
                    &mut style.min_size.width,
                    &mut style.max_size.width,
                )
            };
            *size = BlockSizeValue::Auto;
            *minimum = BlockSizeValue::Auto;
            *maximum = BlockSizeValue::None;
        }
        style
    }

    fn lowered(self, flow: FlowAxes, mut style: Style) -> Style {
        let zero = taffy::LengthPercentage::length(0.0);
        style.margin = to_taffy_rect(self.cut(
            flow,
            from_taffy_rect(style.margin),
            taffy::LengthPercentageAuto::length(0.0),
            false,
        ));
        style.padding = to_taffy_rect(self.cut(flow, from_taffy_rect(style.padding), zero, true));
        style.border = to_taffy_rect(self.cut(flow, from_taffy_rect(style.border), zero, true));
        if self.after {
            let auto = taffy::LengthPercentageAuto::auto();
            if flow.is_horizontal() {
                style.size.height = taffy::Dimension::auto();
                style.min_size.height = auto;
                style.max_size.height = auto;
            } else {
                style.size.width = taffy::Dimension::auto();
                style.min_size.width = auto;
                style.max_size.width = auto;
            }
        }
        style
    }
}
