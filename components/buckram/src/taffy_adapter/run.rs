use super::*;

mod block_children;
mod block_columns;
mod block_layout;
mod block_margins;
mod columns;
mod containers;
mod content_basis;
mod content_sizes;
mod flex_content;
mod flex_items;
mod item_limits;
mod line_boxes;
mod orthogonal;
mod quirks_height;
mod replaced_leaf;
mod roots;
mod sizes;
mod spanners;
mod table_layout;

use block_children::{ChildSpace, PlacedChild, Surroundings};
pub(in crate::taffy_adapter) use content_basis::{AxisLimits, ContentBasis};
pub(in crate::taffy_adapter) use content_sizes::ContentSizes;
pub(in crate::taffy_adapter) use flex_items::in_columns;
pub(in crate::taffy_adapter) use line_boxes::baseline_placement;
pub(in crate::taffy_adapter) use table_layout::TableSizing;
pub use table_layout::{TableLayoutInput, TableRelativeOffset};

const DEFINITE: taffy::Size<bool> = taffy::Size {
    width: true,
    height: true,
};

pub(in crate::taffy_adapter) struct AlgorithmRun<'a> {
    pub(in crate::taffy_adapter) tree: &'a mut AlgorithmCore,
    pub(in crate::taffy_adapter) content: &'a mut (dyn LeafContent + 'a),
    pub(in crate::taffy_adapter) line_constraints: Option<FloatLineConstraints>,
    pub(in crate::taffy_adapter) nested_float_state: Option<FloatContextState>,
    pub(in crate::taffy_adapter) initial_containing_block: PhysicalSize,
    pub(in crate::taffy_adapter) record_column_lines: bool,
    pub(in crate::taffy_adapter) column_block_limit: Option<f32>,
    pub(in crate::taffy_adapter) column_block_start: f32,
    pub(in crate::taffy_adapter) quirks: super::quirks::QuirksSpace,
}

impl<'a> AlgorithmRun<'a> {
    pub(in crate::taffy_adapter) fn new(
        tree: &'a mut AlgorithmCore,
        content: &'a mut (dyn LeafContent + 'a),
    ) -> Self {
        let unlimited = PhysicalSize {
            width: f32::INFINITY,
            height: f32::INFINITY,
        };
        Self {
            initial_containing_block: tree.initial_containing_block.unwrap_or(unlimited),
            tree,
            content,
            line_constraints: None,
            nested_float_state: None,
            record_column_lines: false,
            column_block_limit: None,
            column_block_start: 0.0,
            quirks: super::quirks::QuirksSpace::default(),
        }
    }
}

fn inline_axis(flow: FlowAxes) -> taffy::RequestedAxis {
    if flow.is_horizontal() {
        taffy::RequestedAxis::Horizontal
    } else {
        taffy::RequestedAxis::Vertical
    }
}

fn border_box_size(output: &LayoutOutput) -> PhysicalSize {
    PhysicalSize {
        width: output.size.width,
        height: output.size.height,
    }
}

impl AlgorithmRun<'_> {
    pub(in crate::taffy_adapter) fn with_quirks<T>(
        &mut self,
        quirks: super::quirks::QuirksSpace,
        run: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = std::mem::replace(&mut self.quirks, quirks);
        let result = run(self);
        self.quirks = previous;
        result
    }

    fn style(&self, id: NodeId) -> &Style {
        &self.tree.nodes[AlgorithmNodeId::from_taffy(id).index()].style
    }

    fn mark_layouts_stale(&mut self, id: AlgorithmNodeId) {
        let mut next = Some(id).filter(|id| !self.tree.is_empty_box(*id));
        while let Some(id) = next {
            let node = &mut self.tree.nodes[id.index()];
            node.layout_is_stale = true;
            next = node.parent;
        }
    }

    pub(in crate::taffy_adapter) fn isolated<T>(
        &mut self,
        layout: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let line_constraints = self.line_constraints.take();
        let nested_float_state = self.nested_float_state.take();
        let column_block_limit = self.column_block_limit.take();
        let column_block_start = std::mem::take(&mut self.column_block_start);
        let result = layout(self);
        self.line_constraints = line_constraints;
        self.nested_float_state = nested_float_state;
        self.column_block_limit = column_block_limit;
        self.column_block_start = column_block_start;
        result
    }

    pub(in crate::taffy_adapter) fn compute_node(
        &mut self,
        id: AlgorithmNodeId,
        inputs: LayoutInput,
    ) -> LayoutOutput {
        crate::box_tree::with_box_tree_stack(move || {
            let record_column_lines = self.record_column_lines;
            let column_block_limit = self.column_block_limit;
            let column_block_start = self.column_block_start;
            self.record_column_lines |= self.tree.nodes[id.index()]
                .columns
                .is_some_and(|columns| columns.direct_inline.is_none());
            let output = self.compute_node_on_this_stack(id, inputs);
            self.record_column_lines = record_column_lines;
            self.column_block_limit = column_block_limit;
            self.column_block_start = column_block_start;
            output
        })
    }

    fn compute_node_on_this_stack(
        &mut self,
        id: AlgorithmNodeId,
        inputs: LayoutInput,
    ) -> LayoutOutput {
        if inputs.run_mode == RunMode::PerformHiddenLayout {
            return compute_hidden_layout(self, id.into_taffy());
        }
        if self.tree.is_stand_in(id) {
            return self.replay_answer(id, &inputs);
        }
        let output =
            compute_cached_layout(self, id.into_taffy(), inputs, |run, node_id, inputs| {
                let id = AlgorithmNodeId::from_taffy(node_id);
                let kind = run.tree.nodes[id.index()].kind;
                let mut output = match kind {
                    AlgorithmKind::Hidden => compute_hidden_layout(run, node_id),
                    AlgorithmKind::Block => run.compute_block(id, inputs),
                    AlgorithmKind::Flex | AlgorithmKind::Grid => run.compute_container(id, inputs),
                    AlgorithmKind::Table => {
                        run.lay_out_table(id, inputs);
                        run.table_output(id)
                    },
                    AlgorithmKind::Leaf if run.tree.is_empty_box(id) => {
                        run.compute_block(id, inputs)
                    },
                    AlgorithmKind::Leaf => run.compute_leaf(id, inputs),
                };
                if inputs.run_mode == RunMode::PerformLayout {
                    run.clear_hoisted_children(node_id);
                    if kind == AlgorithmKind::Grid {
                        run.compute_grid_oof_layout(node_id, &mut output);
                    } else {
                        compute_oof_layout(run, node_id, &mut output);
                    }
                }
                if run.tree.nodes[id.index()].block_style.hides_baselines {
                    output.baselines = taffy::Baselines {
                        first: None,
                        last: None,
                    };
                }
                output
            });
        self.note_answer(id, inputs, &output);
        output
    }

    fn table_output(&mut self, id: AlgorithmNodeId) -> LayoutOutput {
        let table = &mut self.tree.nodes[id.index()];
        let mut size = table.final_layout.size;
        if let Some(rows) = table.table_rows.as_deref_mut() {
            let block = rows.layout(self.column_block_limit, self.column_block_start);
            if table.block_style.flow.is_horizontal() {
                size.height = block;
            } else {
                size.width = block;
            }
        }
        LayoutOutput {
            baselines: if table.block_style.flow.is_horizontal() {
                taffy::Baselines {
                    first: table.baselines.first,
                    last: table.baselines.last,
                }
            } else {
                taffy::Baselines::NONE
            },
            ..LayoutOutput::from_outer_size(size)
        }
    }
}

impl TraversePartialTree for AlgorithmRun<'_> {
    type ChildIter<'a>
        = ChildIter<'a>
    where
        Self: 'a;

    fn child_ids(&self, parent_node_id: NodeId) -> Self::ChildIter<'_> {
        ChildIter(
            self.tree.nodes[AlgorithmNodeId::from_taffy(parent_node_id).index()]
                .children
                .iter(),
        )
    }

    fn child_count(&self, parent_node_id: NodeId) -> usize {
        self.tree.nodes[AlgorithmNodeId::from_taffy(parent_node_id).index()]
            .children
            .len()
    }

    fn get_child_id(&self, parent_node_id: NodeId, child_index: usize) -> NodeId {
        self.tree.nodes[AlgorithmNodeId::from_taffy(parent_node_id).index()].children[child_index]
            .into_taffy()
    }
}

impl TraverseTree for AlgorithmRun<'_> {}

impl LayoutPartialTree for AlgorithmRun<'_> {
    type CoreContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type CustomIdent = String;

    fn get_core_container_style(&self, node_id: NodeId) -> Self::CoreContainerStyle<'_> {
        self.style(node_id)
    }

    fn set_unrounded_layout(&mut self, node_id: NodeId, layout: &Layout) {
        let node = &mut self.tree.nodes[AlgorithmNodeId::from_taffy(node_id).index()];
        node.unrounded_layout = *layout;
        node.has_used_edges = true;
    }

    fn resolve_calc_value(&self, value: CalcHandle, basis: f32) -> f32 {
        self.tree
            .calc_resolver
            .map_or(0.0, |resolver| resolver(value, basis))
    }

    fn compute_child_layout(&mut self, node_id: NodeId, inputs: LayoutInput) -> LayoutOutput {
        let id = AlgorithmNodeId::from_taffy(node_id);
        self.with_quirks(super::quirks::QuirksSpace::default(), |run| {
            run.compute_node(id, run.with_item_basis(id, inputs))
        })
    }
}

impl LayoutContainingBlock for AlgorithmRun<'_> {
    type OofItemStyle<'a>
        = &'a Style
    where
        Self: 'a;
    fn get_oof_item_style(&self, node_id: NodeId) -> Self::OofItemStyle<'_> {
        self.style(node_id)
    }
    fn clear_hoisted_children(&mut self, node_id: NodeId) {
        self.tree.nodes[AlgorithmNodeId::from_taffy(node_id).index()]
            .hoisted_children
            .clear();
    }
    fn add_hoisted_children(&mut self, node_id: NodeId, hoisted: &[NodeId]) {
        self.tree.nodes[AlgorithmNodeId::from_taffy(node_id).index()]
            .hoisted_children
            .extend_from_slice(hoisted);
    }
    fn get_detailed_layout_info(&self, node_id: NodeId) -> &DetailedLayoutInfo {
        &self.tree.nodes[AlgorithmNodeId::from_taffy(node_id).index()].detailed_info
    }
}

impl CacheTree for AlgorithmRun<'_> {
    fn cache_get(&self, node_id: NodeId, input: &LayoutInput) -> Option<LayoutOutput> {
        let node = &self.tree.nodes[AlgorithmNodeId::from_taffy(node_id).index()];
        if input.run_mode == RunMode::PerformLayout && node.layout_is_stale {
            return None;
        }
        node.cache.get(input, self.quirks)
    }

    fn cache_store(&mut self, node_id: NodeId, input: &LayoutInput, output: LayoutOutput) {
        let node = &mut self.tree.nodes[AlgorithmNodeId::from_taffy(node_id).index()];
        if input.run_mode == RunMode::PerformLayout {
            node.layout_is_stale = false;
        }
        node.cache.store(input, self.quirks, output);
    }

    fn cache_clear(&mut self, node_id: NodeId) {
        self.tree.nodes[AlgorithmNodeId::from_taffy(node_id).index()]
            .cache
            .clear();
    }
}

impl LayoutFlexboxContainer for AlgorithmRun<'_> {
    type FlexboxContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type FlexboxItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    fn get_flexbox_container_style(&self, node_id: NodeId) -> Self::FlexboxContainerStyle<'_> {
        self.style(node_id)
    }

    fn get_flexbox_child_style(&self, child_node_id: NodeId) -> Self::FlexboxItemStyle<'_> {
        self.style(child_node_id)
    }
}

impl RoundTree for AlgorithmRun<'_> {
    fn is_out_of_flow(&self, node_id: NodeId) -> bool {
        self.style(node_id).position.is_out_of_flow()
    }
    fn hoisted_child_count(&self, node_id: NodeId) -> usize {
        self.tree.nodes[AlgorithmNodeId::from_taffy(node_id).index()]
            .hoisted_children
            .len()
    }
    fn get_hoisted_child_id(&self, node_id: NodeId, index: usize) -> NodeId {
        self.tree.nodes[AlgorithmNodeId::from_taffy(node_id).index()].hoisted_children[index]
    }

    fn get_unrounded_layout(&self, node_id: NodeId) -> Layout {
        self.tree.nodes[AlgorithmNodeId::from_taffy(node_id).index()].unrounded_layout
    }

    fn set_final_layout(&mut self, node_id: NodeId, layout: &Layout) {
        self.tree.nodes[AlgorithmNodeId::from_taffy(node_id).index()].final_layout = *layout;
    }
}
