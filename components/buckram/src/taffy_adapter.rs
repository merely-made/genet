use std::slice;

use taffy::{
    CacheTree, CalcHandle, DetailedLayoutInfo, Layout, LayoutContainingBlock,
    LayoutFlexboxContainer, LayoutInput, LayoutOutput, LayoutPartialTree, NodeId, RoundTree,
    RunMode, SizingMode, Style, TraversePartialTree, TraverseTree, compute_cached_layout,
    compute_flexbox_layout, compute_hidden_layout, compute_leaf_layout, compute_oof_layout,
    compute_root_layout, round_layout,
};

use crate::block::{FloatContextState, SharingChild, solve_inline_margins};
use crate::fragmentation::SequentialMulticolInput;
use crate::{
    Baselines, BlockBoxSizing, BlockContainingBlock, BlockFormattingContext, BlockMarginState,
    BlockSizeValue, BlockStyle, ClearSide, CollapsedMargin, FloatLineConstraints, FloatSide,
    FlowAxes, FlowLength, FlowLengthAuto, IntrinsicSizeKind, IntrinsicSizes, LogicalRect,
    LogicalSides, LogicalSize, PhysicalOffset, PhysicalRect, PhysicalSide, PhysicalSides,
    PhysicalSize,
};

mod basis_use;
#[cfg(test)]
mod clearance_tests;
mod content;
#[cfg(test)]
mod content_basis_tests;
#[cfg(test)]
mod grid_block_tests;
mod grid_geometry;
mod grid_items;
mod grid_run;
#[cfg(test)]
mod grid_tests;
#[cfg(test)]
mod keyword_tests;
#[cfg(test)]
mod line_box_tests;
mod node_cache;
mod positioned;
mod promotion;
mod quirks;
#[cfg(test)]
mod ratio_tests;
mod replay;
mod retained_geometry;
mod run;
#[cfg(test)]
mod sample;
#[cfg(test)]
mod stretch_tests;
mod table_rows;
#[cfg(test)]
mod tests;

use content::{Contents, LeafContent, LineHooks};
pub use content::{InlineContent, LineBox};
pub use replay::{NodeReplay, NodeRounding};
use run::*;
pub use run::{TableLayoutInput, TableRelativeOffset};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AlgorithmKind {
    Hidden,
    Leaf,
    Block,
    Flex,
    Grid,
    Table,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FragmentationDispatch {
    Continuous,
    SequentialMulticolUnsupported,
}

impl Default for FragmentationDispatch {
    fn default() -> Self {
        Self::Continuous
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FragmentationOutput {
    pub dispatch: FragmentationDispatch,
    pub sequential_inputs: Vec<(AlgorithmNodeId, SequentialMulticolInput)>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct AlgorithmNodeId(u32);

impl AlgorithmNodeId {
    pub fn index(self) -> usize {
        self.0 as usize
    }

    fn from_taffy(id: NodeId) -> Self {
        Self(
            usize::from(id)
                .try_into()
                .expect("a Taffy node id exceeded u32::MAX"),
        )
    }

    fn into_taffy(self) -> NodeId {
        NodeId::from(self.index())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AlgorithmSize<T> {
    pub width: T,
    pub height: T,
}

impl<T> AlgorithmSize<T> {
    pub const fn new(width: T, height: T) -> Self {
        Self { width, height }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlgorithmAvailableSpace {
    Definite(f32),
    MinContent,
    MaxContent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AlgorithmLayout {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

struct AlgorithmNode {
    kind: AlgorithmKind,
    block_style: BlockStyle,
    basis_use: basis_use::BasisUse,
    item_basis: PhysicalOptionalSize,
    limits: crate::PerAxis<AxisLimits>,
    pulls_up: bool,
    block_margins: Option<BlockMarginState>,
    exported_float_state: Option<FloatContextState>,
    shaped_from_outside: bool,
    layout_is_stale: bool,
    content_sizes: Vec<(ContentBasis, ContentSizes)>,
    contributions: Vec<(Option<f32>, IntrinsicSizes)>,
    table_wrapper_inline_size: Option<f32>,
    table_wrapper_intrinsic_sizes: Option<IntrinsicSizes>,
    table_rows: Option<Box<crate::multicol::TableRows>>,
    table_grid: Option<AlgorithmNodeId>,
    positioned_table_containing: Option<PhysicalSize>,
    table_input: Option<std::sync::Arc<TableLayoutInput>>,
    table_sizing: Option<Box<run::TableSizing>>,
    table_contribution: Option<IntrinsicSizes>,
    style: Style,
    has_context: bool,
    vertical_leaf_intrinsics: bool,
    parent: Option<AlgorithmNodeId>,
    children: Vec<AlgorithmNodeId>,
    cache: node_cache::NodeCache,
    unrounded_layout: Layout,
    final_layout: Layout,
    has_used_edges: bool,
    detailed_info: DetailedLayoutInfo,
    hoisted_children: Vec<NodeId>,
    grid_static_position_uses_grid_area: bool,
    grid_container: Option<Box<crate::GridContainerInput>>,
    grid_item: Option<Box<crate::GridItemInput>>,
    grid_layout: Option<Box<crate::GridLayout>>,
    baselines: Baselines,
    line_baselines: Baselines,
    sequential_multicol: Option<SequentialMulticolInput>,
    columns: Option<crate::BlockColumnInput>,
    spans_columns: bool,
    span_slice: promotion::SpanSlice,
    column_break_avoidance: crate::ColumnBreakAvoidance,
    column_layout: Option<Box<crate::BlockColumnLayout>>,
    column_lines: crate::ColumnLineMeasure,
    log: replay::AnswerLog,
    answers_before_positioning: Option<Box<replay::AnswerLog>>,
    stand_in: Option<Box<replay::StandIn>>,
}

impl AlgorithmNode {
    fn block_children(&self) -> &[AlgorithmNodeId] {
        if self.has_context {
            &[]
        } else {
            &self.children
        }
    }
}

pub struct AlgorithmTree<Context, Source> {
    core: AlgorithmCore,
    contexts: Vec<Option<Context>>,
    sources: Vec<Source>,
    hooks: Option<LineHooks<Context>>,
}

impl<Context: InlineContent, Source> AlgorithmTree<Context, Source> {
    pub fn with_lines() -> Self {
        Self {
            hooks: Some(LineHooks::NEW),
            ..Self::new()
        }
    }
}

#[doc(hidden)]
pub struct AlgorithmCore {
    nodes: Vec<AlgorithmNode>,
    calc_resolver: Option<fn(CalcHandle, f32) -> f32>,
    initial_containing_block: Option<PhysicalSize>,
    recording: bool,
    positions_resolved: bool,
    has_line_boxes: bool,
    unanswered: std::collections::HashSet<AlgorithmNodeId>,
}

impl<Context, Source> Default for AlgorithmTree<Context, Source> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Context, Source> AlgorithmTree<Context, Source> {
    pub fn new() -> Self {
        Self {
            core: AlgorithmCore {
                nodes: Vec::new(),
                calc_resolver: None,
                initial_containing_block: None,
                recording: false,
                positions_resolved: false,
                has_line_boxes: false,
                unanswered: std::collections::HashSet::new(),
            },
            contexts: Vec::new(),
            sources: Vec::new(),
            hooks: None,
        }
    }

    pub fn new_with_children(
        &mut self,
        kind: AlgorithmKind,
        style: Style,
        children: &[AlgorithmNodeId],
        source: Source,
    ) -> AlgorithmNodeId {
        self.new_with_children_and_block_style(kind, BlockStyle::default(), style, children, source)
    }

    pub fn new_with_children_and_block_style(
        &mut self,
        kind: AlgorithmKind,
        block_style: BlockStyle,
        style: Style,
        children: &[AlgorithmNodeId],
        source: Source,
    ) -> AlgorithmNodeId {
        self.push(kind, block_style, style, children, None, source)
    }

    pub fn new_leaf_with_context(
        &mut self,
        style: Style,
        context: Context,
        source: Source,
    ) -> AlgorithmNodeId {
        self.new_leaf_with_context_and_block_style(BlockStyle::default(), style, context, source)
    }

    pub fn new_leaf_with_context_and_block_style(
        &mut self,
        block_style: BlockStyle,
        style: Style,
        context: Context,
        source: Source,
    ) -> AlgorithmNodeId {
        self.new_leaf_with_line_boxes(block_style, style, context, &[], source)
    }

    pub fn new_leaf_with_line_boxes(
        &mut self,
        block_style: BlockStyle,
        style: Style,
        context: Context,
        line_boxes: &[AlgorithmNodeId],
        source: Source,
    ) -> AlgorithmNodeId {
        self.push(
            AlgorithmKind::Leaf,
            block_style,
            style,
            line_boxes,
            Some(context),
            source,
        )
    }

    fn push(
        &mut self,
        kind: AlgorithmKind,
        block_style: BlockStyle,
        style: Style,
        children: &[AlgorithmNodeId],
        context: Option<Context>,
        source: Source,
    ) -> AlgorithmNodeId {
        let id = AlgorithmNodeId(
            self.nodes
                .len()
                .try_into()
                .expect("an algorithm tree exceeded u32::MAX nodes"),
        );
        self.has_line_boxes |= kind == AlgorithmKind::Leaf && !children.is_empty();
        self.nodes.push(AlgorithmNode {
            kind,
            block_style,
            basis_use: basis_use::BasisUse::default(),
            item_basis: PhysicalOptionalSize::default(),
            limits: crate::PerAxis::default(),
            pulls_up: false,
            block_margins: None,
            exported_float_state: None,
            shaped_from_outside: false,
            layout_is_stale: false,
            content_sizes: Vec::new(),
            contributions: Vec::new(),
            table_wrapper_inline_size: None,
            table_wrapper_intrinsic_sizes: None,
            table_rows: None,
            table_grid: None,
            positioned_table_containing: None,
            table_input: None,
            table_sizing: None,
            table_contribution: None,
            style,
            has_context: context.is_some(),
            vertical_leaf_intrinsics: false,
            parent: None,
            children: children.to_vec(),
            cache: node_cache::NodeCache::new(),
            unrounded_layout: Layout::new(),
            final_layout: Layout::new(),
            has_used_edges: false,
            detailed_info: DetailedLayoutInfo::None,
            hoisted_children: Vec::new(),
            grid_static_position_uses_grid_area: false,
            grid_container: None,
            grid_item: None,
            grid_layout: None,
            baselines: Baselines::default(),
            line_baselines: Baselines::default(),
            sequential_multicol: None,
            columns: None,
            spans_columns: false,
            span_slice: promotion::SpanSlice::default(),
            column_break_avoidance: crate::ColumnBreakAvoidance::default(),
            column_layout: None,
            column_lines: crate::ColumnLineMeasure::default(),
            log: replay::AnswerLog::default(),
            answers_before_positioning: None,
            stand_in: None,
        });
        self.contexts.push(context);
        self.sources.push(source);
        for child in children {
            let previous = self.nodes[child.index()].parent.replace(id);
            assert!(
                previous.is_none(),
                "an algorithm scratch node cannot have two parents"
            );
        }
        self.note_basis_use(id);
        id
    }

    pub fn source(&self, id: AlgorithmNodeId) -> &Source {
        &self.sources[id.index()]
    }

    pub fn has_quirks_sizing_queries(&self) -> bool {
        self.core.nodes.iter().any(|node| {
            let style = node.block_style;
            use crate::QuirksElement;
            match style.quirks.element {
                QuirksElement::None => false,
                QuirksElement::Document | QuirksElement::Body => true,
                QuirksElement::Other => {
                    style.quirks.percentage_height
                        || [style.size, style.min_size, style.max_size]
                            .into_iter()
                            .any(|size| {
                                size.height == BlockSizeValue::Stretch
                                    || size.width == BlockSizeValue::Stretch
                            })
                },
            }
        })
    }

    pub fn content_inline_sizes<Measure>(
        &mut self,
        id: AlgorithmNodeId,
        flow: FlowAxes,
        measure: Measure,
    ) -> IntrinsicSizes
    where
        Measure: FnMut(
            AlgorithmSize<Option<f32>>,
            AlgorithmSize<AlgorithmAvailableSpace>,
            AlgorithmNodeId,
            Option<&mut Context>,
            Option<&FloatLineConstraints>,
        ) -> AlgorithmSize<f32>,
    {
        self.run_with_measure(measure, |run| run.content_extent(id, flow))
    }

    pub fn inline_contribution<Measure>(
        &mut self,
        id: AlgorithmNodeId,
        measure: Measure,
    ) -> IntrinsicSizes
    where
        Measure: FnMut(
            AlgorithmSize<Option<f32>>,
            AlgorithmSize<AlgorithmAvailableSpace>,
            AlgorithmNodeId,
            Option<&mut Context>,
            Option<&FloatLineConstraints>,
        ) -> AlgorithmSize<f32>,
    {
        let flow = self.nodes[id.index()].block_style.containing_flow;
        self.run_with_measure(measure, |run| run.contribution(id, flow, None))
    }

    pub fn context(&self, id: AlgorithmNodeId) -> Option<&Context> {
        self.contexts[id.index()].as_ref()
    }

    pub fn set_block_columns(&mut self, id: AlgorithmNodeId, columns: crate::BlockColumnInput) {
        self.nodes[id.index()].columns = Some(columns);
    }

    pub fn set_column_span_all(&mut self, id: AlgorithmNodeId) {
        self.nodes[id.index()].spans_columns = true;
    }

    pub fn set_column_break_avoidance(
        &mut self,
        id: AlgorithmNodeId,
        avoidance: crate::ColumnBreakAvoidance,
    ) {
        self.nodes[id.index()].column_break_avoidance = avoidance;
    }

    pub fn block_columns(&self, id: AlgorithmNodeId) -> Option<&crate::BlockColumnLayout> {
        self.nodes[id.index()].column_layout.as_deref()
    }

    pub fn enable_vertical_leaf_intrinsics(&mut self, id: AlgorithmNodeId) {
        let node = &mut self.core.nodes[id.index()];
        debug_assert!(node.kind == AlgorithmKind::Leaf && node.has_context);
        node.vertical_leaf_intrinsics = true;
    }

    pub fn update_contexts(&mut self, mut update: impl FnMut(AlgorithmNodeId, &mut Context)) {
        self.clear_layout_cache();
        for (index, context) in self.contexts.iter_mut().enumerate() {
            if let Some(context) = context {
                update(AlgorithmNodeId(index as u32), context);
            }
        }
    }
}

impl<Context, Source> std::ops::Deref for AlgorithmTree<Context, Source> {
    type Target = AlgorithmCore;
    fn deref(&self) -> &AlgorithmCore {
        &self.core
    }
}

impl<Context, Source> std::ops::DerefMut for AlgorithmTree<Context, Source> {
    fn deref_mut(&mut self) -> &mut AlgorithmCore {
        &mut self.core
    }
}

impl AlgorithmCore {
    pub fn set_calc_resolver(&mut self, resolver: fn(CalcHandle, f32) -> f32) {
        self.calc_resolver = Some(resolver);
    }

    pub fn set_initial_containing_block(&mut self, size: PhysicalSize) {
        self.initial_containing_block = Some(size);
    }

    pub fn kind(&self, id: AlgorithmNodeId) -> AlgorithmKind {
        self.nodes[id.index()].kind
    }

    pub fn style(&self, id: AlgorithmNodeId) -> &Style {
        &self.nodes[id.index()].style
    }

    pub fn block_style(&self, id: AlgorithmNodeId) -> BlockStyle {
        self.nodes[id.index()].block_style
    }

    pub fn block_margins(&self, id: AlgorithmNodeId) -> Option<BlockMarginState> {
        self.nodes[id.index()].block_margins
    }

    pub fn set_sequential_multicol(&mut self, id: AlgorithmNodeId, input: SequentialMulticolInput) {
        self.nodes[id.index()].sequential_multicol = Some(input);
        self.nodes[id.index()].cache.clear();
    }

    pub fn clear_sequential_multicol(&mut self, id: AlgorithmNodeId) {
        self.nodes[id.index()].sequential_multicol = None;
        self.nodes[id.index()].cache.clear();
    }

    pub fn sequential_multicol(&self, id: AlgorithmNodeId) -> Option<SequentialMulticolInput> {
        self.nodes[id.index()].sequential_multicol
    }

    pub fn fragmentation_output(&self) -> FragmentationOutput {
        let sequential_inputs = self
            .node_ids()
            .filter_map(|id| Some((id, self.sequential_multicol(id)?)))
            .collect::<Vec<_>>();
        FragmentationOutput {
            dispatch: if sequential_inputs.is_empty() {
                FragmentationDispatch::Continuous
            } else {
                FragmentationDispatch::SequentialMulticolUnsupported
            },
            sequential_inputs,
        }
    }

    pub fn style_mut(&mut self, id: AlgorithmNodeId) -> &mut Style {
        &mut self.nodes[id.index()].style
    }

    pub fn set_padding(&mut self, id: AlgorithmNodeId, padding: PhysicalSides<f32>) {
        let node = &mut self.nodes[id.index()];
        node.block_style.padding = padding.map(FlowLength::px);
        node.style.padding = to_taffy_rect(padding).map(taffy::LengthPercentage::length);
        node.cache.clear();
    }

    pub fn enable_flex_grid_static_position_provider(&mut self, id: AlgorithmNodeId) {
        let parent = self.nodes[id.index()]
            .parent
            .expect("a flex/grid static-position provider requires an attached direct child");
        assert!(
            matches!(
                self.nodes[parent.index()].kind,
                AlgorithmKind::Flex | AlgorithmKind::Grid
            ),
            "the static-position provider belongs only to a flex or grid parent"
        );
        assert!(
            matches!(
                self.nodes[id.index()].block_style.position,
                crate::BlockPosition::Absolute | crate::BlockPosition::Fixed
            ),
            "the static-position provider requires an absolute or fixed child"
        );
        self.nodes[id.index()].style.position = taffy::Position::Absolute;
    }

    pub fn use_grid_area_for_static_position(&mut self, id: AlgorithmNodeId) {
        let parent = self.nodes[id.index()]
            .parent
            .expect("a grid static-position area requires an attached direct child");
        assert_eq!(
            self.nodes[parent.index()].kind,
            AlgorithmKind::Grid,
            "only a direct grid child can use a grid-area static-position rectangle"
        );
        assert!(
            matches!(
                self.nodes[id.index()].block_style.position,
                crate::BlockPosition::Absolute | crate::BlockPosition::Fixed
            ),
            "the grid-area static-position rectangle requires an absolute or fixed child"
        );
        self.nodes[id.index()].grid_static_position_uses_grid_area = true;
    }

    pub fn set_border(&mut self, id: AlgorithmNodeId, border: PhysicalSides<f32>) {
        let node = &mut self.nodes[id.index()];
        node.block_style.border = border;
        node.style.border = to_taffy_rect(border).map(taffy::LengthPercentage::length);
        node.cache.clear();
    }

    pub fn clear_layout_cache(&mut self) {
        self.positions_resolved = false;
        for node in &mut self.nodes {
            node.cache.clear();
            node.content_sizes.clear();
            node.contributions.clear();
            node.log.clear();
            node.answers_before_positioning = None;
            node.table_sizing = None;
            node.table_contribution = None;
        }
    }

    pub fn parent(&self, id: AlgorithmNodeId) -> Option<AlgorithmNodeId> {
        self.nodes[id.index()].parent
    }

    pub fn children(&self, id: AlgorithmNodeId) -> &[AlgorithmNodeId] {
        &self.nodes[id.index()].children
    }

    pub fn static_layout(&self, id: AlgorithmNodeId) -> AlgorithmLayout {
        let layout = self.nodes[id.index()].final_layout;
        let margin = layout.margin;
        AlgorithmLayout {
            x: layout.static_location.x - margin.left,
            y: layout.static_location.y - margin.top,
            width: layout.size.width + margin.left + margin.right,
            height: layout.size.height + margin.top + margin.bottom,
        }
    }

    pub fn unrounded_layout(&self, id: AlgorithmNodeId) -> AlgorithmLayout {
        let layout = self.nodes[id.index()].unrounded_layout;
        AlgorithmLayout {
            x: layout.location.x,
            y: layout.location.y,
            width: layout.size.width,
            height: layout.size.height,
        }
    }

    pub fn set_kind(&mut self, id: AlgorithmNodeId, kind: AlgorithmKind) {
        self.nodes[id.index()].kind = kind;
    }

    pub fn set_layout(&mut self, id: AlgorithmNodeId, layout: AlgorithmLayout) {
        assert!(
            [layout.x, layout.y, layout.width, layout.height]
                .into_iter()
                .all(f32::is_finite),
            "an owned formatting context must write a finite rectangle"
        );
        let node = &mut self.nodes[id.index()];
        node.unrounded_layout.location.x = layout.x;
        node.unrounded_layout.location.y = layout.y;
        node.unrounded_layout.size.width = layout.width;
        node.unrounded_layout.size.height = layout.height;
        node.final_layout = node.unrounded_layout;
    }

    pub fn baselines(&self, id: AlgorithmNodeId) -> Baselines {
        self.nodes[id.index()].baselines
    }

    pub fn set_baselines(&mut self, id: AlgorithmNodeId, baselines: Baselines) {
        assert!(
            Baselines::new(baselines.first, baselines.last).is_some(),
            "formatting-context baselines must be finite logical offsets"
        );
        self.nodes[id.index()].baselines = baselines;
    }

    pub fn propagate_baselines_within(&mut self, root: AlgorithmNodeId) {
        let order = self.nodes_below(vec![root]);
        for id in &order {
            let node = &mut self.nodes[id.index()];
            if node.kind != AlgorithmKind::Table {
                let size = node.final_layout.size;
                let logical = node.block_style.flow.logical_size(PhysicalSize {
                    width: size.width,
                    height: size.height,
                });
                node.baselines = Baselines::synthesized_from_block_end(logical.block);
            }
        }
        self.select_baselines(order);
    }

    pub fn propagate_declared_baselines(&mut self) {
        let mut is_child = vec![false; self.nodes.len()];
        for child in self.nodes.iter().flat_map(|node| &node.children) {
            is_child[child.index()] = true;
        }
        let roots = self.node_ids().filter(|id| !is_child[id.index()]).collect();
        self.select_baselines(self.nodes_below(roots));
    }

    pub fn propagate_declared_baselines_within(&mut self, root: AlgorithmNodeId) {
        self.select_baselines(self.nodes_below(vec![root]));
    }

    fn nodes_below(&self, mut stack: Vec<AlgorithmNodeId>) -> Vec<AlgorithmNodeId> {
        let mut order = Vec::new();
        while let Some(id) = stack.pop() {
            order.push(id);
            stack.extend(self.nodes[id.index()].children.iter().copied());
        }
        order
    }

    fn select_baselines(&mut self, parents_first: Vec<AlgorithmNodeId>) {
        for id in parents_first.into_iter().rev() {
            self.select_declared_baselines(id.index());
        }
    }

    fn select_declared_baselines(&mut self, index: usize) {
        if self.nodes[index].block_style.hides_baselines {
            self.nodes[index].baselines = Baselines::default();
            return;
        }
        if self.nodes[index].kind == AlgorithmKind::Table || self.nodes[index].has_context {
            return;
        }
        if let Some(replay) = self.stand_in_replay(AlgorithmNodeId(index as u32)) {
            self.nodes[index].baselines = replay.baselines();
            return;
        }
        let parent = &self.nodes[index];
        let children = parent.children.iter().filter_map(|child| {
            let child = &self.nodes[child.index()];
            if child.block_style.float != FloatSide::None || child.block_style.is_out_of_flow() {
                return None;
            }
            Some(run::baseline_placement(parent, child, true)?.apply(child.baselines))
        });
        let first = children.clone().find_map(|values| values.first);
        let last = children.rev().find_map(|values| values.last);
        if first.is_some() || last.is_some() {
            self.nodes[index].baselines = Baselines::new(first, last)
                .expect("child baseline outputs remain finite logical offsets");
        }
    }

    pub fn node_ids(&self) -> impl Iterator<Item = AlgorithmNodeId> + '_ {
        (0..self.nodes.len()).map(|index| {
            AlgorithmNodeId(
                index
                    .try_into()
                    .expect("an algorithm scratch tree exceeded u32::MAX nodes"),
            )
        })
    }
}

impl<Context, Source> AlgorithmTree<Context, Source> {
    pub fn lay_out_content<Measure>(
        &mut self,
        root: AlgorithmNodeId,
        inline_size: Option<f32>,
        block_size: Option<f32>,
        measure: Measure,
    ) where
        Measure: FnMut(
            AlgorithmSize<Option<f32>>,
            AlgorithmSize<AlgorithmAvailableSpace>,
            AlgorithmNodeId,
            Option<&mut Context>,
            Option<&FloatLineConstraints>,
        ) -> AlgorithmSize<f32>,
    {
        self.run_with_measure(measure, |run| {
            run.lay_out_content(
                root,
                LogicalOptionalSize {
                    inline: inline_size,
                    block: block_size,
                },
            );
            run.finish(root);
        });
    }

    pub fn compute_layout_with_measure<Measure>(
        &mut self,
        root: AlgorithmNodeId,
        available: AlgorithmSize<AlgorithmAvailableSpace>,
        measure: Measure,
    ) where
        Measure: FnMut(
            AlgorithmSize<Option<f32>>,
            AlgorithmSize<AlgorithmAvailableSpace>,
            AlgorithmNodeId,
            Option<&mut Context>,
            Option<&FloatLineConstraints>,
        ) -> AlgorithmSize<f32>,
    {
        let available = taffy::Size {
            width: to_taffy_available(available.width),
            height: to_taffy_available(available.height),
        };
        self.run_with_measure(measure, |run| {
            run.lay_out_root(root, available);
            run.finish(root);
        });
    }

    fn run_with_measure<Measure, Output>(
        &mut self,
        mut measure: Measure,
        body: impl FnOnce(&mut AlgorithmRun<'_>) -> Output,
    ) -> Output
    where
        Measure: FnMut(
            AlgorithmSize<Option<f32>>,
            AlgorithmSize<AlgorithmAvailableSpace>,
            AlgorithmNodeId,
            Option<&mut Context>,
            Option<&FloatLineConstraints>,
        ) -> AlgorithmSize<f32>,
    {
        let mut content = Contents {
            contexts: &mut self.contexts,
            hooks: self.hooks,
            measure: &mut measure,
        };
        body(&mut AlgorithmRun::new(&mut self.core, &mut content))
    }
}

fn to_taffy_available(value: AlgorithmAvailableSpace) -> taffy::AvailableSpace {
    match value {
        AlgorithmAvailableSpace::Definite(value) => taffy::AvailableSpace::Definite(value),
        AlgorithmAvailableSpace::MinContent => taffy::AvailableSpace::MinContent,
        AlgorithmAvailableSpace::MaxContent => taffy::AvailableSpace::MaxContent,
    }
}

fn from_taffy_available(value: taffy::AvailableSpace) -> AlgorithmAvailableSpace {
    match value {
        taffy::AvailableSpace::Definite(value) => AlgorithmAvailableSpace::Definite(value),
        taffy::AvailableSpace::MinContent => AlgorithmAvailableSpace::MinContent,
        taffy::AvailableSpace::MaxContent => AlgorithmAvailableSpace::MaxContent,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct PhysicalOptionalSize {
    width: Option<f32>,
    height: Option<f32>,
}

impl PhysicalOptionalSize {
    fn from_taffy(size: taffy::Size<Option<f32>>) -> Self {
        Self {
            width: size.width,
            height: size.height,
        }
    }

    fn from_available(size: taffy::Size<taffy::AvailableSpace>) -> Self {
        Self {
            width: available_option(size.width),
            height: available_option(size.height),
        }
    }

    fn into_taffy(self) -> taffy::Size<Option<f32>> {
        taffy::Size {
            width: self.width,
            height: self.height,
        }
    }
}

fn available_option(value: taffy::AvailableSpace) -> Option<f32> {
    match value {
        taffy::AvailableSpace::Definite(value) => Some(value),
        taffy::AvailableSpace::MinContent | taffy::AvailableSpace::MaxContent => None,
    }
}

fn logical_optional_size(axes: FlowAxes, physical: PhysicalOptionalSize) -> LogicalOptionalSize {
    if axes.is_horizontal() {
        LogicalOptionalSize {
            inline: physical.width,
            block: physical.height,
        }
    } else {
        LogicalOptionalSize {
            inline: physical.height,
            block: physical.width,
        }
    }
}

fn physical_optional_size(axes: FlowAxes, logical: LogicalOptionalSize) -> PhysicalOptionalSize {
    if axes.is_horizontal() {
        PhysicalOptionalSize {
            width: logical.inline,
            height: logical.block,
        }
    } else {
        PhysicalOptionalSize {
            width: logical.block,
            height: logical.inline,
        }
    }
}

fn physical_available_size(
    axes: FlowAxes,
    logical: AlgorithmSize<AlgorithmAvailableSpace>,
) -> taffy::Size<taffy::AvailableSpace> {
    if axes.is_horizontal() {
        taffy::Size {
            width: to_taffy_available(logical.width),
            height: to_taffy_available(logical.height),
        }
    } else {
        taffy::Size {
            width: to_taffy_available(logical.height),
            height: to_taffy_available(logical.width),
        }
    }
}

fn logical_available_size(
    axes: FlowAxes,
    physical: taffy::Size<taffy::AvailableSpace>,
) -> AlgorithmSize<AlgorithmAvailableSpace> {
    if axes.is_horizontal() {
        AlgorithmSize::new(
            from_taffy_available(physical.width),
            from_taffy_available(physical.height),
        )
    } else {
        AlgorithmSize::new(
            from_taffy_available(physical.height),
            from_taffy_available(physical.width),
        )
    }
}

#[derive(Clone, Copy)]
struct LogicalOptionalSize {
    inline: Option<f32>,
    block: Option<f32>,
}

fn specified_outer_size(specified: f32, padding_border: f32, box_sizing: BlockBoxSizing) -> f32 {
    match box_sizing {
        BlockBoxSizing::ContentBox => specified.max(0.0) + padding_border,
        BlockBoxSizing::BorderBox => specified.max(padding_border),
    }
}

fn to_taffy_rect<T>(sides: PhysicalSides<T>) -> taffy::Rect<T> {
    taffy::Rect {
        left: sides.left,
        right: sides.right,
        top: sides.top,
        bottom: sides.bottom,
    }
}

fn from_taffy_rect<T>(rect: taffy::Rect<T>) -> PhysicalSides<T> {
    PhysicalSides {
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
        left: rect.left,
    }
}

fn is_content_sizing_mode(sizing_mode: SizingMode) -> bool {
    matches!(
        sizing_mode,
        SizingMode::ContentSize | SizingMode::ContentSizeForAutomaticMinimum
    )
}

struct ChildIter<'a>(slice::Iter<'a, AlgorithmNodeId>);

impl Iterator for ChildIter<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().copied().map(AlgorithmNodeId::into_taffy)
    }
}
