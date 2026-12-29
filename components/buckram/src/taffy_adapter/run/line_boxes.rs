use super::*;
use crate::taffy_adapter::content::LineBox;

impl AlgorithmRun<'_> {
    pub(super) fn compute_leaf(
        &mut self,
        leaf: AlgorithmNodeId,
        inputs: LayoutInput,
    ) -> LayoutOutput {
        if self.tree.nodes[leaf.index()].block_style.replaced {
            return self.compute_replaced_leaf(leaf, inputs);
        }
        let style = std::mem::take(&mut self.tree.nodes[leaf.index()].style);
        let resolver = self.tree.calc_resolver;
        let mut output = compute_leaf_layout(
            inputs,
            &style,
            |value, basis| resolver.map_or(0.0, |resolve| resolve(value, basis)),
            |known, available| {
                self.lay_out_line_boxes(leaf, &inputs, available);
                let size = self.content.measure(
                    leaf,
                    AlgorithmSize::new(known.width, known.height),
                    AlgorithmSize::new(
                        from_taffy_available(available.width),
                        from_taffy_available(available.height),
                    ),
                    self.line_constraints.as_ref(),
                );
                taffy::Size {
                    width: size.width,
                    height: size.height,
                }
            },
        );
        self.tree.nodes[leaf.index()].style = style;
        if inputs.run_mode != RunMode::PerformLayout {
            return output;
        }
        let size = AlgorithmSize::new(output.size.width, output.size.height);
        self.content.settle(leaf, self.line_constraints.as_ref());
        let baselines = self.content.baselines(leaf, size);
        let lines = self
            .record_column_lines
            .then(|| self.content.column_lines(leaf, size));
        let node = &mut self.tree.nodes[leaf.index()];
        node.line_baselines = baselines;
        if let Some(lines) = lines {
            node.column_lines = lines;
        }
        if node.block_style.flow.is_horizontal() {
            output.baselines = taffy::Baselines {
                first: baselines.first,
                last: baselines.last,
            };
        }
        output
    }

    fn lay_out_line_boxes(
        &mut self,
        leaf: AlgorithmNodeId,
        inputs: &LayoutInput,
        available: taffy::Size<taffy::AvailableSpace>,
    ) {
        let node = &self.tree.nodes[leaf.index()];
        if node.children.is_empty() {
            return;
        }
        let flow = node.block_style.flow;
        let boxes = node.children.clone();
        let parent = PhysicalOptionalSize::from_taffy(inputs.parent_size);
        let block = logical_optional_size(flow, parent).block;
        let kind = match logical_available_size(flow, available).width {
            AlgorithmAvailableSpace::Definite(inline) => {
                let inline = self.content.line_inline_size(leaf, inline);
                let line_boxes = self.line_boxes_within(boxes, flow, inline, block);
                self.finish_line_boxes(leaf, inputs, line_boxes);
                return;
            },
            AlgorithmAvailableSpace::MinContent => IntrinsicSizeKind::MinContent,
            AlgorithmAvailableSpace::MaxContent => IntrinsicSizeKind::MaxContent,
        };
        let sized = inputs.run_mode == RunMode::PerformLayout || inputs.axis != inline_axis(flow);
        let line_boxes = self.contributed_line_boxes(boxes, flow, block, sized.then_some(kind));
        self.finish_line_boxes(leaf, inputs, line_boxes);
    }

    fn finish_line_boxes(
        &mut self,
        leaf: AlgorithmNodeId,
        inputs: &LayoutInput,
        line_boxes: Vec<LineBox>,
    ) {
        if inputs.run_mode == RunMode::ComputeSize {
            self.mark_layouts_stale(leaf);
        }
        self.content.swap_line_boxes(leaf, line_boxes);
    }

    fn line_boxes_within(
        &mut self,
        boxes: Vec<AlgorithmNodeId>,
        flow: FlowAxes,
        inline: f32,
        block: Option<f32>,
    ) -> Vec<LineBox> {
        let space = ChildSpace {
            flow,
            inline: Some(inline),
            block,
            quirks: self.quirks,
        };
        boxes
            .into_iter()
            .map(|id| {
                let edges = self.used_edges(id, inline);
                let own = self.isolated(|run| run.child_inline(id, space, &edges, true));
                let room = inline - edges.outside(flow.is_horizontal());
                self.lay_out_line_box(id, space, own.known(own.border_box(room)))
            })
            .collect()
    }

    pub(super) fn hand_over_contributions(
        &mut self,
        leaf: AlgorithmNodeId,
        block: Option<f32>,
    ) -> Option<Vec<LineBox>> {
        let node = &self.tree.nodes[leaf.index()];
        if node.children.is_empty() {
            return None;
        }
        let flow = node.block_style.flow;
        let boxes = node.children.clone();
        let line_boxes = self.contributed_line_boxes(boxes, flow, block, None);
        Some(self.content.swap_line_boxes(leaf, line_boxes))
    }

    fn contributed_line_boxes(
        &mut self,
        boxes: Vec<AlgorithmNodeId>,
        flow: FlowAxes,
        block: Option<f32>,
        sized: Option<IntrinsicSizeKind>,
    ) -> Vec<LineBox> {
        boxes
            .into_iter()
            .map(|id| {
                let contribution = self.contribution(id, flow, block);
                let line_box = sized.map(|kind| {
                    let itself = self.tree.sizes_itself(id);
                    let empty = !itself || kind == IntrinsicSizeKind::MinContent;
                    let space = ChildSpace {
                        flow,
                        inline: empty.then_some(0.0),
                        block,
                        quirks: self.quirks,
                    };
                    let size = (!itself).then(|| contribution.get(kind));
                    self.lay_out_line_box(id, space, size)
                });
                LineBox {
                    contribution: Some(contribution),
                    ..line_box.unwrap_or(LineBox {
                        size: AlgorithmSize::new(0.0, 0.0),
                        contribution: None,
                        baselines: Baselines::default(),
                    })
                }
            })
            .collect()
    }

    fn lay_out_line_box(
        &mut self,
        id: AlgorithmNodeId,
        space: ChildSpace,
        inline: Option<f32>,
    ) -> LineBox {
        let known = LogicalOptionalSize {
            inline,
            block: None,
        };
        let records_lines = std::mem::take(&mut self.record_column_lines);
        let output =
            self.isolated(|run| run.compute_child(id, space, known, Surroundings::default()));
        self.record_column_lines = records_lines;
        let edges = self.used_edges(id, space.inline.unwrap_or(0.0));
        let mut layout = Layout::new();
        layout.size = output.size;
        layout.padding = to_taffy_rect(edges.padding);
        layout.border = to_taffy_rect(edges.border);
        layout.margin = to_taffy_rect(edges.margins());
        self.set_unrounded_layout(id.into_taffy(), &layout);
        let own_flow = self.tree.nodes[id.index()].block_style.flow;
        let baselines = if own_flow.is_horizontal() == space.flow.is_horizontal() {
            let baselines = self.line_box_baselines(id);
            if own_flow.block_start() == space.flow.block_start() {
                baselines
            } else {
                let block = space.flow.logical_size(border_box_size(&output)).block;
                Baselines {
                    first: baselines.first.map(|baseline| block - baseline),
                    last: baselines.last.map(|baseline| block - baseline),
                }
            }
        } else {
            Baselines::default()
        };
        LineBox {
            size: AlgorithmSize::new(output.size.width, output.size.height),
            contribution: None,
            baselines,
        }
    }

    fn line_box_baselines(&self, id: AlgorithmNodeId) -> Baselines {
        let table = self.tree.nodes[id.index()]
            .children
            .iter()
            .find(|child| self.tree.nodes[child.index()].kind == AlgorithmKind::Table);
        if let Some(table) = table {
            let parent = &self.tree.nodes[id.index()];
            let table = &self.tree.nodes[table.index()];
            return baseline_placement(parent, table, false)
                .map_or_else(Baselines::default, |where_| where_.apply(table.baselines));
        }
        self.tree.line_baselines_below(id, false)
    }
}

impl AlgorithmCore {
    pub(in crate::taffy_adapter) fn keep_line_boxes_exact(&mut self, root: AlgorithmNodeId) {
        if !self.has_line_boxes {
            return;
        }
        let mut pending = vec![(root, false)];
        while let Some((id, exact)) = pending.pop() {
            let node = &mut self.nodes[id.index()];
            if exact {
                node.final_layout = node.unrounded_layout;
            }
            let exact = exact || node.kind == AlgorithmKind::Leaf;
            pending.extend(node.children.iter().map(|child| (*child, exact)));
        }
    }

    pub(in crate::taffy_adapter) fn line_baselines_of(
        &self,
        id: AlgorithmNodeId,
        below: impl Fn(AlgorithmNodeId) -> Baselines,
    ) -> Baselines {
        self.own_line_baselines(id).unwrap_or_else(|| {
            let first = self
                .children_in_flow(id)
                .find_map(|(child, placement)| placement.apply(below(child)).first);
            let last = self
                .children_in_flow(id)
                .rev()
                .find_map(|(child, placement)| {
                    let last = self.scrolled_baseline(child).or_else(|| below(child).last);
                    last.map(|baseline| placement.at(baseline))
                });
            Baselines { first, last }
        })
    }

    pub(super) fn line_baselines_below(
        &self,
        root: AlgorithmNodeId,
        includes_tables: bool,
    ) -> Baselines {
        let find = |last: bool| {
            let mut pending = vec![(root, BaselinePlacement::IDENTITY)];
            while let Some((id, placement)) = pending.pop() {
                if last
                    && id != root
                    && let Some(edge) = self.scrolled_baseline(id)
                {
                    return Some(placement.at(edge));
                }
                let node = &self.nodes[id.index()];
                let owns_table = includes_tables && self.holds_table(id);
                let own = if includes_tables && node.kind == AlgorithmKind::Table {
                    Some(node.baselines)
                } else if owns_table {
                    None
                } else {
                    self.own_line_baselines(id)
                };
                if let Some(own) = own {
                    let baseline = if last { own.last } else { own.first };
                    if let Some(baseline) = baseline {
                        return Some(placement.at(baseline));
                    }
                    continue;
                }
                let from = pending.len();
                pending.extend(
                    self.children_in_flow(id)
                        .filter(|(child, _)| {
                            !owns_table || self.nodes[child.index()].kind == AlgorithmKind::Table
                        })
                        .map(|(child, offset)| (child, placement.composed(offset))),
                );
                if !last {
                    pending[from..].reverse();
                }
            }
            None
        };
        Baselines {
            first: find(false),
            last: find(true),
        }
    }

    fn scrolled_baseline(&self, id: AlgorithmNodeId) -> Option<f32> {
        let node = &self.nodes[id.index()];
        let is_block_container = matches!(node.kind, AlgorithmKind::Block | AlgorithmKind::Leaf)
            && !node.block_style.hides_baselines
            && !node.has_context
            && !node.block_style.replaced
            && !self.holds_table(id);
        let layout = &node.unrounded_layout;
        let flow = node.block_style.flow;
        let block_axis_scrolls = if flow.is_horizontal() {
            node.style.overflow.y
        } else {
            node.style.overflow.x
        }
        .is_scroll_container();
        let size = flow.logical_size(PhysicalSize {
            width: layout.size.width,
            height: layout.size.height,
        });
        let edges = flow.logical_sides(PhysicalSides {
            top: layout.margin.top,
            right: layout.margin.right,
            bottom: layout.margin.bottom,
            left: layout.margin.left,
        });
        (is_block_container && block_axis_scrolls).then_some(size.block + edges.block_end)
    }

    fn holds_table(&self, id: AlgorithmNodeId) -> bool {
        self.nodes[id.index()]
            .children
            .iter()
            .any(|child| self.nodes[child.index()].kind == AlgorithmKind::Table)
    }

    fn own_line_baselines(&self, id: AlgorithmNodeId) -> Option<Baselines> {
        let node = &self.nodes[id.index()];
        if node.block_style.hides_baselines {
            return Some(Baselines::default());
        }
        if let Some(replay) = self.stand_in_replay(id) {
            return Some(replay.line_baselines());
        }
        if node.has_context {
            return Some(node.line_baselines);
        }
        if self.holds_table(id) {
            return Some(Baselines::default());
        }
        matches!(node.kind, AlgorithmKind::Flex | AlgorithmKind::Grid)
            .then_some(node.line_baselines)
    }

    fn children_in_flow(
        &self,
        id: AlgorithmNodeId,
    ) -> impl DoubleEndedIterator<Item = (AlgorithmNodeId, BaselinePlacement)> + '_ {
        let parent = &self.nodes[id.index()];
        parent.children.iter().filter_map(|child| {
            let node = &self.nodes[child.index()];
            let in_flow =
                node.block_style.float == FloatSide::None && !node.block_style.is_out_of_flow();
            in_flow
                .then(|| Some((*child, baseline_placement(parent, node, false)?)))
                .flatten()
        })
    }
}

#[derive(Clone, Copy)]
pub(in crate::taffy_adapter) struct BaselinePlacement {
    shift: f32,
    sign: f32,
}

impl BaselinePlacement {
    const IDENTITY: Self = Self {
        shift: 0.0,
        sign: 1.0,
    };

    fn at(self, value: f32) -> f32 {
        self.shift + self.sign * value
    }

    fn composed(self, nested: Self) -> Self {
        Self {
            shift: self.at(nested.shift),
            sign: self.sign * nested.sign,
        }
    }

    pub(in crate::taffy_adapter) fn apply(self, values: Baselines) -> Baselines {
        Baselines {
            first: values.first.map(|value| self.at(value)),
            last: values.last.map(|value| self.at(value)),
        }
    }
}

pub(in crate::taffy_adapter) fn baseline_placement(
    parent: &AlgorithmNode,
    child: &AlgorithmNode,
    snapped: bool,
) -> Option<BaselinePlacement> {
    let flow = parent.block_style.flow;
    let child_flow = child.block_style.flow;
    if flow.is_horizontal() != child_flow.is_horizontal() {
        return None;
    }
    let placement = if snapped {
        child.final_layout
    } else {
        child.unrounded_layout
    };
    let parent_size = if snapped {
        parent.final_layout.size
    } else {
        parent.unrounded_layout.size
    };
    let rect = flow.logical_rect(
        PhysicalRect {
            x: placement.location.x,
            y: placement.location.y,
            width: placement.size.width,
            height: placement.size.height,
        },
        PhysicalSize {
            width: parent_size.width,
            height: parent_size.height,
        },
    );
    Some(if flow.block_start() == child_flow.block_start() {
        BaselinePlacement {
            shift: rect.block_start,
            sign: 1.0,
        }
    } else {
        BaselinePlacement {
            shift: rect.block_start + rect.block_size,
            sign: -1.0,
        }
    })
}
