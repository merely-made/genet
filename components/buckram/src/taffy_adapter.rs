use std::slice;

use taffy::{
    BlockContext, CacheTree, DetailedLayoutInfo, Layout, LayoutBlockContainer,
    LayoutContainingBlock, LayoutFlexboxContainer, LayoutInput, LayoutOutput, LayoutPartialTree,
    NodeId, RoundTree, RunMode, SizingMode, Style, TraversePartialTree, TraverseTree,
    compute_block_layout, compute_cached_layout, compute_flexbox_layout, compute_hidden_layout,
    compute_leaf_layout, compute_oof_layout, compute_root_layout, round_layout,
};

use crate::block::FloatContextState;
use crate::block::solve_in_flow_inline_size_for_border_box;
use crate::fragmentation::SequentialMulticolInput;
use crate::{
    Baselines, BlockBoxSizing, BlockContainingBlock, BlockDeferral, BlockFormattingContext,
    BlockMarginState, BlockSizeValue, BlockStyle, ClearSide, CollapsedMargin, FloatLineConstraints,
    FloatSide, FlowAxes, FlowLength, FlowLengthAuto, IntrinsicSizeKind, IntrinsicSizes,
    LogicalRect, LogicalSides, LogicalSize, PhysicalRect, PhysicalSides, PhysicalSize,
    solve_float_inline_size, solve_in_flow_inline_size, solve_shrink_to_fit_inline_size,
};

mod grid_geometry;
mod grid_items;
mod grid_run;
#[cfg(test)]
mod grid_block_tests;
#[cfg(test)]
mod grid_tests;
mod node_cache;
mod promotion;
mod replay;
mod table_rows;
mod retained_geometry;
mod run;
#[cfg(test)]
mod tests;

pub use replay::{NodeReplay, NodeRounding};
use run::*;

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
pub enum BlockAlgorithm {
    Buckram,
    Taffy,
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
    block_algorithm: Option<BlockAlgorithm>,
    block_deferral: Option<BlockDeferral>,
    block_margins: Option<BlockMarginState>,
    exported_float_state: Option<FloatContextState>,
    nested_float_state_enabled: bool,
    inline_context_float: bool,
    float_line_constraints_enabled: bool,
    float_avoidance_enabled: bool,
    intrinsic_shrink_to_fit_enabled: bool,
    flex_content_base_query: bool,
    flex_content_base_probe_active: bool,
    layout_is_stale: bool,
    intrinsic_inline_sizes: Option<IntrinsicSizes>,
    table_wrapper_inline_size: Option<f32>,
    table_rows: Option<Box<crate::multicol::TableRows>>,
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
    sequential_multicol: Option<SequentialMulticolInput>,
    columns: Option<crate::BlockColumnInput>,
    spans_columns: bool,
    span_slice: promotion::SpanSlice,
    column_break_avoidance: crate::ColumnBreakAvoidance,
    column_layout: Option<Box<crate::BlockColumnLayout>>,
    column_lines: crate::ColumnLineMeasure,
    log: replay::AnswerLog,
    stand_in: Option<Box<replay::StandIn>>,
}

pub struct AlgorithmTree<Context, Source> {
    core: AlgorithmCore,
    contexts: Vec<Option<Context>>,
    sources: Vec<Source>,
    column_lines: Option<fn(&Context, AlgorithmSize<f32>) -> crate::ColumnLineMeasure>,
}

#[doc(hidden)]
pub struct AlgorithmCore {
    nodes: Vec<AlgorithmNode>,
    fragmentation_output: FragmentationOutput,
    calc_resolver: Option<fn(*const (), f32) -> f32>,
    recording: bool,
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
                fragmentation_output: FragmentationOutput::default(),
                calc_resolver: None,
                recording: false,
                unanswered: std::collections::HashSet::new(),
            },
            contexts: Vec::new(),
            sources: Vec::new(),
            column_lines: None,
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
        self.push(
            AlgorithmKind::Leaf,
            block_style,
            style,
            &[],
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
        self.nodes.push(AlgorithmNode {
            kind,
            block_style,
            block_algorithm: None,
            block_deferral: None,
            block_margins: None,
            exported_float_state: None,
            nested_float_state_enabled: false,
            inline_context_float: false,
            float_line_constraints_enabled: false,
            float_avoidance_enabled: false,
            intrinsic_shrink_to_fit_enabled: false,
            flex_content_base_query: false,
            flex_content_base_probe_active: false,
            layout_is_stale: false,
            intrinsic_inline_sizes: None,
            table_wrapper_inline_size: None,
            table_rows: None,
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
            sequential_multicol: None,
            columns: None,
            spans_columns: false,
            span_slice: promotion::SpanSlice::default(),
            column_break_avoidance: crate::ColumnBreakAvoidance::default(),
            column_layout: None,
            column_lines: crate::ColumnLineMeasure::default(),
            log: replay::AnswerLog::default(),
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
        id
    }

    pub fn source(&self, id: AlgorithmNodeId) -> &Source {
        &self.sources[id.index()]
    }

    pub fn positioned_intrinsic_inline_sizes<Measure>(
        &mut self,
        id: AlgorithmNodeId,
        mut measure: Measure,
    ) -> Option<IntrinsicSizes>
    where
        Measure: FnMut(
            AlgorithmSize<Option<f32>>,
            AlgorithmSize<AlgorithmAvailableSpace>,
            AlgorithmNodeId,
            Option<&mut Context>,
            Option<&FloatLineConstraints>,
        ) -> AlgorithmSize<f32>,
    {
        if !matches!(
            self.nodes[id.index()].kind,
            AlgorithmKind::Block | AlgorithmKind::Leaf
        ) || !matches!(
            self.nodes[id.index()].block_style.position,
            crate::BlockPosition::Absolute | crate::BlockPosition::Fixed
        ) {
            return None;
        }

        let original_style = self.nodes[id.index()].block_style;
        {
            let root_style = &mut self.nodes[id.index()].block_style;
            root_style.position = crate::BlockPosition::Static;
            root_style.containing_flow = root_style.flow;
            root_style.aspect_ratio = None;
        }
        if !self.intrinsic_inline_subtree_is_admitted(id, true) {
            self.nodes[id.index()].block_style = original_style;
            return None;
        }

        let contexts = &mut self.contexts;
        let mut measure = |known,
                           available,
                           id: AlgorithmNodeId,
                           constraints: Option<&FloatLineConstraints>,
                           _| {
            (
                measure(
                    known,
                    available,
                    id,
                    contexts[id.index()].as_mut(),
                    constraints,
                ),
                crate::ColumnLineMeasure::default(),
            )
        };
        let mut run = AlgorithmRun {
            tree: &mut self.core,
            measure: &mut measure,
            line_constraints: None,
            nested_float_state: None,
            resolved_shrink_to_fit: None,
            fixed_leaf_intrinsics_enabled: false,
            record_column_lines: false,
            column_block_limit: None,
            column_block_start: 0.0,
        };
        let result = run.measure_intrinsic_inline_subtree(id, None).ok();
        run.tree.nodes[id.index()].block_style = original_style;
        result
    }

    pub fn context(&self, id: AlgorithmNodeId) -> Option<&Context> {
        self.contexts[id.index()].as_ref()
    }

    pub fn set_column_line_reader(
        &mut self,
        reader: fn(&Context, AlgorithmSize<f32>) -> crate::ColumnLineMeasure,
    ) {
        self.column_lines = Some(reader);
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
    pub fn set_calc_resolver(&mut self, resolver: fn(*const (), f32) -> f32) {
        self.calc_resolver = Some(resolver);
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

    pub fn block_algorithm(&self, id: AlgorithmNodeId) -> Option<BlockAlgorithm> {
        self.nodes[id.index()].block_algorithm
    }

    pub fn block_deferral(&self, id: AlgorithmNodeId) -> Option<BlockDeferral> {
        self.nodes[id.index()].block_deferral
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

    pub fn fragmentation_output(&self) -> &FragmentationOutput {
        &self.fragmentation_output
    }

    pub fn block_algorithm_counts(&self) -> (usize, usize) {
        self.nodes.iter().fold((0, 0), |(buckram, taffy), node| {
            match node.block_algorithm {
                Some(BlockAlgorithm::Buckram) => (buckram + 1, taffy),
                Some(BlockAlgorithm::Taffy) => (buckram, taffy + 1),
                None => (buckram, taffy),
            }
        })
    }

    pub fn block_deferral_count(&self, deferral: BlockDeferral) -> usize {
        self.nodes
            .iter()
            .filter(|node| {
                node.block_algorithm == Some(BlockAlgorithm::Taffy)
                    && node.block_deferral == Some(deferral)
            })
            .count()
    }

    pub fn style_mut(&mut self, id: AlgorithmNodeId) -> &mut Style {
        &mut self.nodes[id.index()].style
    }

    pub fn set_border(&mut self, id: AlgorithmNodeId, border: PhysicalSides<f32>) {
        let node = &mut self.nodes[id.index()];
        node.block_style.border = border;
        node.style.border = to_taffy_rect(border).map(taffy::LengthPercentage::length);
        node.cache.clear();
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

    pub fn set_positioned_inline_size(&mut self, id: AlgorithmNodeId, size: f32) {
        assert!(
            size.is_finite() && size >= 0.0,
            "a positioned formatting inline size must be finite and non-negative"
        );
        let style = &mut self.nodes[id.index()].block_style;
        let size = BlockSizeValue::Length(FlowLength::px(size));
        if style.flow.is_horizontal() {
            style.size.width = size;
        } else {
            style.size.height = size;
        }
    }

    pub fn set_positioned_block_size(&mut self, id: AlgorithmNodeId, size: f32) {
        assert!(
            size.is_finite() && size >= 0.0,
            "a positioned formatting block size must be finite and non-negative"
        );
        let style = &mut self.nodes[id.index()].block_style;
        let size = BlockSizeValue::Length(FlowLength::px(size));
        if style.flow.is_horizontal() {
            style.size.height = size;
        } else {
            style.size.width = size;
        }
    }

    pub fn clear_layout_cache(&mut self) {
        for node in &mut self.nodes {
            node.cache.clear();
            node.intrinsic_inline_sizes = None;
            node.log.clear();
        }
    }

    pub fn enable_float_line_constraints(&mut self, id: AlgorithmNodeId) {
        assert!(
            self.nodes[id.index()].has_context,
            "only a measured leaf can consume float line constraints"
        );
        self.nodes[id.index()].float_line_constraints_enabled = true;
    }

    pub fn enable_nested_float_state(&mut self, id: AlgorithmNodeId) {
        let node = &self.nodes[id.index()];
        assert_eq!(
            node.kind,
            AlgorithmKind::Block,
            "nested float state requires an ordinary block algorithm node"
        );
        assert!(
            !node.block_style.establishes_bfc,
            "an explicit BFC must not inherit its parent's float state"
        );
        self.nodes[id.index()].nested_float_state_enabled = true;
    }

    pub fn mark_inline_context_float(&mut self, id: AlgorithmNodeId) {
        assert_ne!(
            self.nodes[id.index()].block_style.float,
            FloatSide::None,
            "only a floated box can carry inline-context float provenance"
        );
        self.nodes[id.index()].inline_context_float = true;
    }

    pub fn enable_float_avoidance(&mut self, id: AlgorithmNodeId) {
        let node = &mut self.nodes[id.index()];
        assert!(
            matches!(
                node.kind,
                AlgorithmKind::Leaf
                    | AlgorithmKind::Block
                    | AlgorithmKind::Flex
                    | AlgorithmKind::Grid
            ),
            "float avoidance accepts block, leaf, flex, and grid algorithms"
        );
        assert!(
            node.block_style.establishes_bfc && node.block_style.float == FloatSide::None,
            "float avoidance requires an in-flow BFC"
        );
        node.float_avoidance_enabled = true;
    }

    pub fn supports_intrinsic_shrink_to_fit(&self, id: AlgorithmNodeId) -> bool {
        let node = &self.nodes[id.index()];
        matches!(
            node.kind,
            AlgorithmKind::Block | AlgorithmKind::Leaf | AlgorithmKind::Flex | AlgorithmKind::Grid
        ) && node.block_style.shrink_to_fit
            && self.intrinsic_inline_subtree_is_admitted(id, true)
    }

    pub fn enable_intrinsic_shrink_to_fit(&mut self, id: AlgorithmNodeId) {
        let node = &self.nodes[id.index()];
        assert!(
            matches!(
                node.kind,
                AlgorithmKind::Block
                    | AlgorithmKind::Leaf
                    | AlgorithmKind::Flex
                    | AlgorithmKind::Grid
            ),
            "intrinsic shrink-to-fit requires an admitted formatting context"
        );
        assert!(
            node.block_style.shrink_to_fit,
            "intrinsic shrink-to-fit requires an auto-width shrink-to-fit box"
        );
        assert!(
            self.supports_intrinsic_shrink_to_fit(id),
            "intrinsic shrink-to-fit requires an admitted in-flow subtree"
        );
        self.nodes[id.index()].intrinsic_shrink_to_fit_enabled = true;
    }

    pub fn uses_intrinsic_shrink_to_fit(&self, id: AlgorithmNodeId) -> bool {
        self.nodes[id.index()].intrinsic_shrink_to_fit_enabled
    }

    fn intrinsic_inline_subtree_is_admitted(&self, id: AlgorithmNodeId, is_root: bool) -> bool {
        self.intrinsic_subtree_admitted(id, is_root, false)
    }

    pub(in crate::taffy_adapter) fn orthogonal_intrinsic_subtree_is_admitted(
        &self,
        id: AlgorithmNodeId,
    ) -> bool {
        self.intrinsic_subtree_admitted(id, true, true)
    }

    fn intrinsic_subtree_admitted(
        &self,
        id: AlgorithmNodeId,
        is_root: bool,
        cross_flow: bool,
    ) -> bool {
        let node = &self.nodes[id.index()];
        let style = node.block_style;
        if !is_root && style.is_out_of_flow() {
            return true;
        }
        if cross_flow
            && !is_root
            && style.flow.is_horizontal() != style.containing_flow.is_horizontal()
        {
            return matches!(node.kind, AlgorithmKind::Block | AlgorithmKind::Leaf)
                && style.position == crate::BlockPosition::Static
                && style.float == FloatSide::None
                && !style.replaced
                && style.aspect_ratio.is_none()
                && !style.size_containment.width
                && !style.size_containment.height
                && !style.has_nonlinear_lengths
                && self.intrinsic_subtree_admitted(id, true, true);
        }
        if !self.intrinsic_node_admitted(id, is_root, cross_flow) {
            return false;
        }
        if let Some(replay) = self.stand_in_replay(id) {
            return replay.children_admit_intrinsics();
        }
        node.children
            .iter()
            .copied()
            .all(|child| self.intrinsic_subtree_admitted(child, false, cross_flow))
    }

    fn intrinsic_node_admitted(
        &self,
        id: AlgorithmNodeId,
        is_root: bool,
        cross_flow: bool,
    ) -> bool {
        let node = &self.nodes[id.index()];
        let mut style = node.block_style;
        if !is_root && style.is_out_of_flow() {
            return true;
        }
        if cross_flow && is_root {
            style.containing_flow = style.flow;
        }
        let measured_replaced_leaf = node.kind == AlgorithmKind::Leaf
            && style.replaced
            && (node.has_context
                || matches!(intrinsic_definite_inline_content_size(style), Ok(Some(_))));
        if (style.replaced || style.aspect_ratio.is_some()) && !measured_replaced_leaf {
            return false;
        }
        if !intrinsic_inline_style_is_admitted(style, is_root) {
            return false;
        }
        if !node.block_style.flow.is_horizontal()
            && (matches!(node.kind, AlgorithmKind::Flex | AlgorithmKind::Grid)
                || (node.kind == AlgorithmKind::Leaf
                    && node.has_context
                    && !node.vertical_leaf_intrinsics
                    && !(cross_flow
                        && matches!(intrinsic_definite_inline_content_size(style), Ok(Some(_))))))
        {
            return false;
        }
        node.kind != AlgorithmKind::Table
    }

    pub fn parent(&self, id: AlgorithmNodeId) -> Option<AlgorithmNodeId> {
        self.nodes[id.index()].parent
    }

    pub fn children(&self, id: AlgorithmNodeId) -> &[AlgorithmNodeId] {
        &self.nodes[id.index()].children
    }

    pub fn static_layout(&self, id: AlgorithmNodeId) -> AlgorithmLayout {
        let layout = self.nodes[id.index()].final_layout;
        AlgorithmLayout {
            x: layout.static_location.x,
            y: layout.static_location.y,
            width: layout.size.width,
            height: layout.size.height,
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

    pub fn propagate_baselines(&mut self) {
        for node in &mut self.nodes {
            if node.kind != AlgorithmKind::Table {
                node.baselines =
                    Baselines::synthesized_from_block_end(node.final_layout.size.height);
            }
        }
        self.propagate_declared_baselines();
    }

    pub fn propagate_declared_baselines(&mut self) {
        let mut is_child = vec![false; self.nodes.len()];
        for child in self.nodes.iter().flat_map(|node| &node.children) {
            is_child[child.index()] = true;
        }
        let roots = self
            .node_ids()
            .filter(|id| !is_child[id.index()])
            .collect();
        self.select_baselines_below(roots);
    }

    pub fn propagate_declared_baselines_within(&mut self, root: AlgorithmNodeId) {
        self.select_baselines_below(vec![root]);
    }

    fn select_baselines_below(&mut self, mut stack: Vec<AlgorithmNodeId>) {
        let mut order = Vec::new();
        while let Some(id) = stack.pop() {
            order.push(id);
            stack.extend(self.nodes[id.index()].children.iter().copied());
        }
        for id in order.into_iter().rev() {
            self.select_declared_baselines(id.index());
        }
    }

    fn select_declared_baselines(&mut self, index: usize) {
        if self.nodes[index].kind == AlgorithmKind::Table {
            return;
        }
        if let Some(replay) = self.stand_in_replay(AlgorithmNodeId(index as u32)) {
            self.nodes[index].baselines = replay.baselines();
            return;
        }
        let children = self.nodes[index].children.clone();
        let first = children.iter().copied().find_map(|child| {
            let child_node = &self.nodes[child.index()];
            (child_node.block_style.float == FloatSide::None
                && !child_node.block_style.is_out_of_flow())
            .then(|| {
                child_node
                    .baselines
                    .first
                    .map(|baseline| child_node.final_layout.location.y + baseline)
            })
            .flatten()
        });
        let last = children.iter().rev().copied().find_map(|child| {
            let child_node = &self.nodes[child.index()];
            (child_node.block_style.float == FloatSide::None
                && !child_node.block_style.is_out_of_flow())
            .then(|| {
                child_node
                    .baselines
                    .last
                    .map(|baseline| child_node.final_layout.location.y + baseline)
            })
            .flatten()
        });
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

    fn begin_fragmentation_run(&mut self) {
        self.fragmentation_output = FragmentationOutput::default();
        for (index, node) in self.nodes.iter().enumerate() {
            if let Some(input) = node.sequential_multicol {
                self.fragmentation_output.dispatch =
                    FragmentationDispatch::SequentialMulticolUnsupported;
                self.fragmentation_output
                    .sequential_inputs
                    .push((AlgorithmNodeId(index as u32), input));
            }
        }
    }
}

impl<Context, Source> AlgorithmTree<Context, Source> {
    pub fn compute_layout_with_measure_excluding_out_of_flow_children<Measure>(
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
        let children = self.nodes[root.index()].children.clone();
        let mut flipped = Vec::new();
        for child in children {
            if !self.nodes[child.index()].block_style.is_out_of_flow() {
                continue;
            }
            let style = &mut self.nodes[child.index()].style;
            flipped.push((child, style.position));
            style.position = taffy::Position::Absolute;
        }
        self.clear_layout_cache();
        self.compute_layout_with_measure(root, available, measure);
        for (child, previous) in flipped {
            self.nodes[child.index()].style.position = previous;
        }
        self.clear_layout_cache();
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
            compute_root_layout(run, root.into_taffy(), available);
            round_layout(run, root.into_taffy());
            run.tree.propagate_baselines();
        });
    }

    fn run_with_measure<Measure>(
        &mut self,
        mut measure: Measure,
        body: impl FnOnce(&mut AlgorithmRun<'_>),
    ) where
        Measure: FnMut(
            AlgorithmSize<Option<f32>>,
            AlgorithmSize<AlgorithmAvailableSpace>,
            AlgorithmNodeId,
            Option<&mut Context>,
            Option<&FloatLineConstraints>,
        ) -> AlgorithmSize<f32>,
    {
        self.begin_fragmentation_run();
        let contexts = &mut self.contexts;
        let read_lines = self.column_lines;
        let mut measure = |known,
                           available,
                           id: AlgorithmNodeId,
                           constraints: Option<&FloatLineConstraints>,
                           record| {
            let context = &mut contexts[id.index()];
            let size = measure(known, available, id, context.as_mut(), constraints);
            let lines = if record {
                read_lines
                    .zip(context.as_ref())
                    .map_or_else(crate::ColumnLineMeasure::default, |(read, ctx)| {
                        read(ctx, size)
                    })
            } else {
                crate::ColumnLineMeasure::default()
            };
            (size, lines)
        };
        let mut run = AlgorithmRun {
            tree: &mut self.core,
            measure: &mut measure,
            line_constraints: None,
            nested_float_state: None,
            resolved_shrink_to_fit: None,
            fixed_leaf_intrinsics_enabled: false,
            record_column_lines: false,
            column_block_limit: None,
            column_block_start: 0.0,
        };
        body(&mut run);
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

#[derive(Clone, Copy)]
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

fn resolve_outer_dimension(
    preferred: BlockSizeValue,
    minimum: BlockSizeValue,
    maximum: BlockSizeValue,
    containing_size: Option<f32>,
    padding_border: f32,
    box_sizing: BlockBoxSizing,
) -> Option<f32> {
    preferred
        .resolve_definite(containing_size)
        .map(|preferred| specified_outer_size(preferred, padding_border, box_sizing))
        .map(|preferred| {
            clamp_outer_dimension(
                preferred,
                minimum,
                maximum,
                containing_size,
                padding_border,
                box_sizing,
            )
        })
}

fn clamp_outer_dimension(
    value: f32,
    minimum: BlockSizeValue,
    maximum: BlockSizeValue,
    containing_size: Option<f32>,
    padding_border: f32,
    box_sizing: BlockBoxSizing,
) -> f32 {
    let minimum = minimum
        .resolve_definite(containing_size)
        .map(|minimum| specified_outer_size(minimum, padding_border, box_sizing))
        .unwrap_or(padding_border);
    let maximum = maximum
        .resolve_definite(containing_size)
        .map(|maximum| specified_outer_size(maximum, padding_border, box_sizing));
    let value = value.max(minimum);
    maximum.map_or(value, |maximum| value.min(maximum.max(padding_border)))
}

fn specified_outer_size(specified: f32, padding_border: f32, box_sizing: BlockBoxSizing) -> f32 {
    match box_sizing {
        BlockBoxSizing::ContentBox => specified.max(0.0) + padding_border,
        BlockBoxSizing::BorderBox => specified.max(padding_border),
    }
}

fn to_taffy_rect(sides: PhysicalSides<f32>) -> taffy::Rect<f32> {
    taffy::Rect {
        left: sides.left,
        right: sides.right,
        top: sides.top,
        bottom: sides.bottom,
    }
}

fn is_opaque_formatting_root(style: BlockStyle) -> bool {
    style.establishes_bfc && style.float == FloatSide::None
}

fn admits_orthogonal_auto_block_flex_child(
    parent_style: BlockStyle,
    child_kind: AlgorithmKind,
    child_style: BlockStyle,
    child_flex_direction: taffy::FlexDirection,
) -> bool {
    let child_block_size = if child_style.flow.is_horizontal() {
        child_style.size.height
    } else {
        child_style.size.width
    };
    parent_style.flow.is_horizontal()
        && child_kind == AlgorithmKind::Flex
        && matches!(
            child_style.position,
            crate::BlockPosition::Static | crate::BlockPosition::Relative
        )
        && child_style.float == FloatSide::None
        && child_style.clear == ClearSide::None
        && !child_style.shrink_to_fit
        && !child_style.replaced
        && child_style.aspect_ratio.is_none()
        && !child_style.size_containment.width
        && !child_style.size_containment.height
        && !child_style.has_nonlinear_lengths
        && child_style.containing_flow == parent_style.flow
        && child_style.flow.is_horizontal() != parent_style.flow.is_horizontal()
        && child_style.min_size
            == crate::BlockDimensions::new(BlockSizeValue::Auto, BlockSizeValue::Auto)
        && child_style.max_size
            == crate::BlockDimensions::new(BlockSizeValue::None, BlockSizeValue::None)
        && matches!(
            intrinsic_absolute_size(intrinsic_inline_dimension(
                child_style.size,
                child_style.flow
            )),
            Some(_)
        )
        && matches!(child_block_size, BlockSizeValue::Auto)
        && matches!(
            child_flex_direction,
            taffy::FlexDirection::Column | taffy::FlexDirection::ColumnReverse
        )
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
