use super::*;
use crate::layout::used_values::is_inline_flow;

const SAME: f32 = 0.001;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::layout) struct SettledBox {
    inline: Option<f32>,
    block: Option<f32>,
    percentages_of: Option<PhysicalSize>,
    table_containing: Option<PhysicalSize>,
}

impl SettledBox {
    pub(in crate::layout) fn keeps_basis(self, placement: &PositionedPlacement) -> bool {
        let size = placement.containing_dimensions();
        [self.percentages_of, self.table_containing]
            .into_iter()
            .flatten()
            .all(|basis| basis == size)
    }

    pub(in crate::layout) fn apply_to<Context, Source>(
        self,
        tree: &mut AlgorithmTree<Context, Source>,
        node: AlgorithmNodeId,
        style: &BlockStyle,
    ) {
        if let Some(size) = self.table_containing
            && !tree.is_stand_in(node)
        {
            tree.set_positioned_table_containing(node, size);
        }
        if let Some(containing) = self.percentages_of {
            tree.resolve_positioned_percentages(node, style, containing);
        }
        if let Some(size) = self.inline {
            tree.set_positioned_inline_size(node, size);
        }
        if let Some(size) = self.block {
            tree.set_positioned_block_size(node, size);
        }
    }
}

pub(in crate::layout) type SettledBoxes = HashMap<BoxId, SettledBox>;

#[derive(Debug, Default)]
pub(in crate::layout) struct Resized {
    pub(in crate::layout) nodes: Vec<AlgorithmNodeId>,
    pub(in crate::layout) to_measure: Vec<(BoxId, AlgorithmNodeId)>,
    pub(in crate::layout) repeat: bool,
}

pub(in crate::layout) fn settle_positioned_sizes<Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    candidates: &[(BoxId, AlgorithmNodeId)],
    placements: &[PositionedPlacement],
    intrinsic_sizes: &HashMap<BoxId, IntrinsicSizes>,
    settled: &mut SettledBoxes,
) -> Resized {
    let placements = placements
        .iter()
        .map(|placement| (placement.box_id, placement))
        .collect::<HashMap<_, _>>();
    let mut resized = Resized::default();
    for &(box_id, node) in candidates {
        let Some(&placement) = placements.get(&box_id) else {
            continue;
        };
        let known = settled.get(&box_id).copied().unwrap_or_default();
        let is_admitted = intrinsic_sizes.contains_key(&box_id)
            || placement.inline_size_from_insets()
            || (placement.has_contained_intrinsic_inline
                && matches!(tree.kind(node), AlgorithmKind::Block | AlgorithmKind::Leaf));
        let inline = placement
            .formatter_inline_size()
            .filter(|_| is_admitted)
            .filter(|_| known.inline.is_some() || !placement.has_its_inline_size(tree, node));
        let waits = inline != known.inline && placement.block_limits_follow_content();
        let now = SettledBox {
            inline,
            block: (!placement.is_table)
                .then(|| placement.formatter_block_size())
                .flatten()
                .filter(|_| !waits)
                .or(known.block),
            percentages_of: placement
                .has_percentages()
                .then(|| placement.containing_dimensions()),
            table_containing: placement
                .is_table
                .then(|| placement.containing_dimensions()),
        };
        if now == known {
            continue;
        }
        settled.insert(box_id, now);
        now.apply_to(tree, node, &placement.style);
        resized.nodes.push(node);
        if (now.block, now.percentages_of) != (known.block, known.percentages_of) {
            resized.to_measure.push((box_id, node));
        }
    }
    resized.repeat = !resized.nodes.is_empty() || tree.needs_positioning_replay();
    resized
}

impl PositionedPlacement {
    fn containing_dimensions(&self) -> PhysicalSize {
        PhysicalSize {
            width: self.containing_rect.width,
            height: self.containing_rect.height,
        }
    }

    fn is_orthogonal(&self) -> bool {
        self.style.flow.is_horizontal() != self.containing_flow.is_horizontal()
    }

    fn has_percentages(&self) -> bool {
        let style = &self.style;
        let is_percentage = |size| match size {
            BlockSizeValue::Length(length) => length.has_percentage(),
            _ => false,
        };
        let mut edges = false;
        style
            .padding
            .map(|padding| edges |= padding.has_percentage());
        style.margin.map(|margin| {
            edges |= matches!(margin, FlowLengthAuto::Value(margin) if margin.has_percentage());
        });
        edges
            || [style.size, style.min_size, style.max_size]
                .into_iter()
                .any(|size| is_percentage(size.width) || is_percentage(size.height))
    }

    fn insets_along(&self, horizontal: bool) -> [FlowLengthAuto; 2] {
        let inset = self.style.inset;
        if horizontal {
            [inset.left, inset.right]
        } else {
            [inset.top, inset.bottom]
        }
    }

    fn fills(&self, horizontal: bool) -> bool {
        self.style.stretches(horizontal)
            || (self.style.size.along(horizontal) == BlockSizeValue::Auto
                && !self
                    .insets_along(horizontal)
                    .contains(&FlowLengthAuto::Auto))
    }

    fn inline_size_from_insets(&self) -> bool {
        !self.is_orthogonal() && self.fills(self.style.flow.is_horizontal())
    }

    fn block_limits_follow_content(&self) -> bool {
        let across = !self.style.flow.is_horizontal();
        [self.style.min_size, self.style.max_size]
            .into_iter()
            .any(|limit| limit.along(across).is_keyword())
    }

    fn has_its_inline_size<Context, Source>(
        &self,
        tree: &AlgorithmTree<Context, Source>,
        node: AlgorithmNodeId,
    ) -> bool {
        let laid_out = tree.unrounded_layout(node);
        let laid_out = if self.style.flow.is_horizontal() {
            laid_out.width
        } else {
            laid_out.height
        };
        (laid_out - self.border_box_inline_size()).abs() <= SAME
    }

    fn border_box_inline_size(&self) -> f32 {
        if self.is_orthogonal() {
            self.geometry.logical_rect.block_size
        } else {
            self.geometry.logical_rect.inline_size
        }
    }

    pub(in crate::layout) fn formatter_inline_size(&self) -> Option<f32> {
        let orthogonal = self.is_orthogonal();
        if self.is_table || (orthogonal && !self.has_orthogonal_intrinsic) {
            return None;
        }
        let horizontal = self.style.flow.is_horizontal();
        let has_length = matches!(self.style.size.along(horizontal), BlockSizeValue::Length(_));
        let has_plain_limits = [self.style.min_size, self.style.max_size]
            .iter()
            .all(|limit| {
                matches!(
                    limit.along(horizontal),
                    BlockSizeValue::Auto | BlockSizeValue::None | BlockSizeValue::Length(_)
                )
            });
        if has_length && has_plain_limits {
            return None;
        }
        let padding_border = self
            .style
            .logical_padding_border(self.containing_size.inline);
        let decoration = if orthogonal {
            padding_border.block_start + padding_border.block_end
        } else {
            padding_border.inline_start + padding_border.inline_end
        };
        let border_box = self.border_box_inline_size();
        Some(match self.style.box_sizing {
            BlockBoxSizing::ContentBox => (border_box - decoration).max(0.0),
            BlockBoxSizing::BorderBox => border_box,
        })
    }

    fn formatter_block_size(&self) -> Option<f32> {
        let orthogonal = self.is_orthogonal();
        let across = !self.style.flow.is_horizontal();
        let is_solved =
            self.has_orthogonal_intrinsic || (!orthogonal && self.geometry.block_size_solved);
        let from_outside = self.fills(across) || self.style.aspect_ratio.is_some();
        if !(is_solved && from_outside) {
            return None;
        }
        let measured = self
            .style
            .flow
            .logical_size(PhysicalSize {
                width: self.current.width,
                height: self.current.height,
            })
            .block;
        let border_box = if orthogonal {
            self.geometry.logical_rect.inline_size
        } else {
            self.geometry.logical_rect.block_size
        };
        if (border_box - measured).abs() <= 0.01 {
            return None;
        }
        let padding_border = self
            .style
            .logical_padding_border(self.containing_size.inline);
        let decoration = if orthogonal {
            padding_border.inline_start + padding_border.inline_end
        } else {
            padding_border.block_start + padding_border.block_end
        };
        Some(match self.style.box_sizing {
            BlockBoxSizing::ContentBox => (border_box - decoration).max(0.0),
            BlockBoxSizing::BorderBox => border_box,
        })
    }
}

pub(super) fn static_edges<Id>(
    boxes: &buckram::CssBoxTree<Id>,
    box_id: BoxId,
    containing: FlowAxes,
) -> PerAxis<StaticEdge>
where
    Id: Copy + Eq + Hash,
{
    let mut holder = boxes[box_id].parent();
    while let Some(id) = holder
        && is_inline_flow(&boxes[id])
    {
        holder = boxes[id].parent();
    }
    let Some(holder) = holder.map(|id| &boxes[id]).filter(|holder| {
        matches!(
            holder.display.inside,
            Some(DisplayInside::Flow | DisplayInside::FlowRoot)
        )
    }) else {
        return PerAxis::default();
    };
    let starts = [holder.flow.inline_start(), holder.flow.block_start()];
    let edge = |end| {
        if starts.contains(&end) {
            StaticEdge::End
        } else {
            StaticEdge::Start
        }
    };
    PerAxis::new(edge(containing.inline_end()), edge(containing.block_end()))
}
