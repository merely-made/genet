use std::sync::Arc;

use super::{line_boxes::AtomicBoxes, *};

pub(in crate::layout) struct InlineBuildState<'a, D: LayoutDom> {
    pub(in crate::layout) dom: &'a D,
    pub(in crate::layout) styles: &'a StylePlane<D::NodeId>,
    pub(in crate::layout) boxes: &'a GeneratedBoxTree<D::NodeId>,
    pub(in crate::layout) tree: AlgorithmTree<InlineMeasure, Vec<BoxId>>,
    pub(in crate::layout) text_batch: text_batch::TextBatch,
    pub(in crate::layout) image_sources: &'a dyn crate::ImageSourceLookup,
    pub(in crate::layout) table_shadow: TableShadowLedger,
    pub(in crate::layout) pending_tables: Vec<PendingTable<D::NodeId>>,
    pub(in crate::layout) pending_table_handoff:
        Option<(TableGrid, Vec<Option<AlgorithmNodeId>>)>,
    pub(in crate::layout) reuse: Option<&'a Reuse<'a>>,
    pub(in crate::layout) built_from: HashMap<BoxId, BuiltFrom>,
}

impl<'a, D> InlineBuildState<'a, D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    pub(in crate::layout) fn new(
        dom: &'a D,
        styles: &'a StylePlane<D::NodeId>,
        boxes: &'a GeneratedBoxTree<D::NodeId>,
        text: &TextSystem,
        image_sources: &'a dyn crate::ImageSourceLookup,
        reuse: Option<&'a Reuse<'a>>,
    ) -> Self {
        let mut tree = AlgorithmTree::with_lines();
        tree.set_calc_resolver(resolve_taffy_calc);
        Self {
            dom,
            styles,
            boxes,
            tree,
            text_batch: text_batch::TextBatch::new(text.shaping_options().record_timings),
            image_sources,
            table_shadow: TableShadowLedger::default(),
            pending_tables: Vec::new(),
            pending_table_handoff: None,
            reuse,
            built_from: HashMap::new(),
        }
    }

    pub(in crate::layout) fn build_box(
        &mut self,
        box_id: BoxId,
        inherited: Option<&ComputedValues>,
        parent_font_size: f32,
        containing_size: (Option<f32>, Option<f32>),
    ) -> Result<Option<AlgorithmNodeId>, LayoutError> {
        crate::with_recursion_stack(move || {
            self.build_box_on_this_stack(box_id, inherited, parent_font_size, containing_size)
        })
    }

    fn build_box_on_this_stack(
        &mut self,
        box_id: BoxId,
        inherited: Option<&ComputedValues>,
        parent_font_size: f32,
        containing_size: (Option<f32>, Option<f32>),
    ) -> Result<Option<AlgorithmNodeId>, LayoutError> {
        let built_from = BuiltFrom {
            containing_size,
            containing_flow: self.boxes.containing_flow(box_id),
            parent_font_size,
        };
        self.built_from.insert(box_id, built_from);
        match self.boxes[box_id].origin {
            BoxOrigin::Element(node) => {
                let mut computed = self
                    .styles
                    .get(node)
                    .cloned()
                    .unwrap_or_else(|| self.styles.initial_style());
                let justify_self = alignment::justify_in_block(
                    self.dom,
                    self.styles,
                    self.boxes,
                    box_id,
                    &mut computed,
                );
                let (mut computed, table_style) =
                    if self.boxes[box_id].display.internal_table == Some(InternalTableRole::Grid) {
                        (grid_style(&computed, containing_size), Some(computed))
                    } else {
                        (computed, None)
                    };
                debug_assert!(
                    self.pending_table_handoff.is_none(),
                    "a table handoff must be consumed by its own build_box call"
                );
                let font_size = font_size_px(&computed.font_size, parent_font_size);
                let stretched = stretched_by_ancestor_context(self.boxes, box_id)
                    && !matches!(
                        computed.position,
                        CssPosition::Absolute | CssPosition::Fixed
                    );
                let control_size = controls::apply_natural_size(
                    &mut computed,
                    self.dom,
                    self.styles,
                    node,
                    font_size,
                    containing_size.0.unwrap_or(0.0),
                    stretched,
                );
                let child_containing_size =
                    resolved_child_containing_size(&computed, font_size, containing_size);
                let mut inline_container_style = computed.clone();
                if matches!(
                    computed.position,
                    CssPosition::Absolute | CssPosition::Fixed
                ) {
                    inline_container_style.vertical_align = VerticalAlign::Baseline;
                }
                let stand_in = self
                    .reuse
                    .and_then(|reuse| reuse.stand_in(box_id, built_from));
                let children = if is_text_area(self.dom, node) || stand_in.is_some() {
                    Vec::new()
                } else {
                    self.build_children(
                        box_id,
                        &inline_container_style,
                        font_size,
                        child_containing_size,
                    )?
                };
                let table_handoff = self.pending_table_handoff.take();
                let mut taffy_style = to_taffy_style(&computed, self.boxes[box_id].flow, font_size);
                let mut block_style =
                    to_block_style(self.boxes, self.styles, box_id, &computed, font_size);
                block_style.justify_self = justify_self;
                controls::center_button_content(
                    &mut block_style,
                    self.dom,
                    node,
                    &self.boxes[box_id],
                );
                let replaced_size = apply_replaced_intrinsic_style(
                    &mut block_style,
                    self.dom,
                    node,
                    &computed,
                    self.image_sources,
                )
                .or(control_size);
                let childless = children.is_empty() && stand_in.is_none();
                let replaced_size = replaced_size.filter(|_| childless);
                taffy_style.item_is_compressible_replaced = replaced_size.is_some();
                taffy_style.item_is_replaced = replaced_size.is_some() && control_size.is_none();
                let kind = algorithm_kind(&self.boxes[box_id], childless);
                let dom_node = node;
                let node = if let Some(size) = replaced_size {
                    self.tree.new_leaf_with_context_and_block_style(
                        block_style,
                        taffy_style,
                        InlineMeasure::replaced(box_id, computed.clone(), size),
                        vec![box_id],
                    )
                } else {
                    self.tree.new_with_children_and_block_style(
                        kind,
                        block_style,
                        taffy_style,
                        &children,
                        vec![box_id],
                    )
                };
                if let Some((replay, rounding)) = stand_in {
                    self.tree.stand_in(node, replay, rounding);
                }
                let kind = self.tree.kind(node);
                enable_flex_grid_static_position_provider(
                    &mut self.tree,
                    self.styles,
                    self.boxes,
                    box_id,
                    node,
                );
                self.tree
                    .set_column_break_avoidance(node, multicol::break_avoidance(&computed));
                if computed.column_span == livery::values::ColumnSpan::All
                    && self.boxes[box_id].display.outside == Some(DisplayOutside::Block)
                    && self.boxes[box_id].positioning.is_in_flow()
                    && block_style.float == FloatSide::None
                {
                    self.tree.set_column_span_all(node);
                }
                if (kind == AlgorithmKind::Block
                    || (children.is_empty() && !self.boxes[box_id].replaced))
                    && matches!(
                        self.boxes[box_id].display.inside,
                        Some(DisplayInside::Flow | DisplayInside::FlowRoot)
                    )
                    && let Some(columns) = multicol::block_column_input(
                        &computed,
                        matches!(children.as_slice(), [child] if self.tree.context(*child)
                            .is_some_and(|context| context.formatting_owner == box_id)),
                    )
                {
                    multicol::install(
                        &mut self.tree, self.dom, self.boxes, self.styles, node, dom_node, columns,
                    );
                }
                if let Some((grid, cell_nodes)) = table_handoff {
                    self.pending_tables.push(PendingTable {
                        table: box_id,
                        node: Some(dom_node),
                        table_style: table_style.unwrap_or_default(),
                        table_node: node,
                        wrapper: None,
                        captions: Vec::new(),
                        grid,
                        collapsed_borders: None,
                        collapsed_border_metrics: None,
                        cell_nodes,
                        font_size,
                        containing_width: containing_size.0,
                        containing_height: containing_size.1,
                        styles: Default::default(),
                        columns: None,
                        block: None,
                    });
                }
                Ok(Some(node))
            },
            BoxOrigin::Text(_) => {
                let style = inherited
                    .cloned()
                    .unwrap_or_else(|| self.styles.initial_style());
                self.build_inline_group(box_id, &[box_id], &style, containing_size)
                    .map(Some)
            },
            BoxOrigin::Pseudo { .. }
                if generated_image::is_generated_image(&self.boxes[box_id]) =>
            {
                let image = generated_image::generated_image(
                    self.boxes,
                    self.styles,
                    self.image_sources,
                    box_id,
                    parent_font_size,
                );
                Ok(image.map(|image| {
                    self.tree.new_leaf_with_context_and_block_style(
                        image.block_style,
                        image.style,
                        InlineMeasure::replaced(box_id, image.computed, image.size),
                        vec![box_id],
                    )
                }))
            },
            BoxOrigin::Pseudo { .. } | BoxOrigin::Anonymous { .. } => {
                if let Some(grid) = wrapped_table_grid(self.boxes, box_id)
                    && let Some(mut table) =
                        wrapped_table_style(self.boxes, self.styles, box_id, inherited)
                {
                    let justify_self = alignment::justify_in_block(
                        self.dom,
                        self.styles,
                        self.boxes,
                        box_id,
                        &mut table,
                    );
                    let computed = wrapper_style(&table);
                    let font_size = font_size_px(&computed.font_size, parent_font_size);
                    let mut caption_nodes = Vec::new();
                    let mut children = Vec::new();
                    for child in wrapper_children_in_caption_order(self.boxes, self.styles, box_id)
                    {
                        let Some(child_node) =
                            self.build_box(child, inherited, parent_font_size, containing_size)?
                        else {
                            continue;
                        };
                        if self.boxes[child].display.internal_table
                            == Some(InternalTableRole::Caption)
                            && matches!(
                                self.boxes[child].positioning,
                                PositioningScheme::Static
                                    | PositioningScheme::Relative
                                    | PositioningScheme::Sticky
                            )
                        {
                            let caption = self
                                .boxes
                                .origin_node(child)
                                .and_then(|node| self.styles.get(node))
                                .cloned()
                                .unwrap_or_default();
                            let em = font_size_px(&caption.font_size, font_size);
                            caption_nodes.push((
                                child_node,
                                caption_horizontal_margins(&caption, em, containing_size.0),
                            ));
                        }
                        children.push(child_node);
                    }
                    let mut taffy_style =
                        to_taffy_style(&computed, self.boxes[box_id].flow, font_size);
                    let logical_wrapper =
                        wrapper_uses_logical_block_axis(&mut taffy_style, self.boxes[box_id].flow);
                    let wrapper_grid_width = wrapper_width_from_grid(&to_taffy_style(
                        &grid_style(&table, containing_size),
                        self.boxes[box_id].flow,
                        font_size,
                    ));
                    if let Some(width) = wrapper_grid_width {
                        taffy_style.size.width = width;
                    }
                    let mut block_style =
                        to_block_style(self.boxes, self.styles, box_id, &computed, font_size);
                    block_style.justify_self = justify_self;
                    let kind = if logical_wrapper {
                        AlgorithmKind::Flex
                    } else {
                        algorithm_kind(&self.boxes[box_id], children.is_empty())
                    };
                    let node = self.tree.new_with_children_and_block_style(
                        kind,
                        block_style,
                        taffy_style,
                        &children,
                        vec![box_id],
                    );
                    if let Some(width) = wrapper_grid_width.and_then(definite_px) {
                        self.tree.set_table_wrapper_inline_size(node, width);
                    }
                    enable_flex_grid_static_position_provider(
                        &mut self.tree,
                        self.styles,
                        self.boxes,
                        box_id,
                        node,
                    );
                    if let Some(pending) = self
                        .pending_tables
                        .iter_mut()
                        .find(|pending| pending.table == grid)
                    {
                        pending.wrapper = Some(node);
                        pending.captions = caption_nodes;
                    }
                    return Ok(Some(node));
                }
                if self.boxes[box_id].display.internal_table == Some(InternalTableRole::Grid) {
                    return self.build_anonymous_table_grid(
                        box_id,
                        inherited,
                        parent_font_size,
                        containing_size,
                    );
                }
                let pseudo_style = positioned_pseudo_style(&self.boxes[box_id], self.styles);
                let computed = pseudo_style
                    .or(inherited)
                    .cloned()
                    .unwrap_or_else(|| self.styles.initial_style());
                let computed = match computed.display {
                    CssDisplay::Table | CssDisplay::InlineTable => ComputedValues {
                        display: CssDisplay::Block,
                        ..computed
                    },
                    _ => computed,
                };
                let children =
                    self.build_children(box_id, &computed, parent_font_size, containing_size)?;
                let (block_style, taffy_style) = generated_box_styles(
                    self.boxes,
                    self.styles,
                    box_id,
                    pseudo_style,
                    parent_font_size,
                );
                let kind = algorithm_kind(&self.boxes[box_id], children.is_empty());
                let node = self.tree.new_with_children_and_block_style(
                    kind,
                    block_style,
                    taffy_style,
                    &children,
                    vec![box_id],
                );
                enable_flex_grid_static_position_provider(
                    &mut self.tree,
                    self.styles,
                    self.boxes,
                    box_id,
                    node,
                );
                Ok(Some(node))
            },
        }
    }

    pub(in crate::layout) fn set_viewport(&mut self, (width, height): (f32, f32)) {
        self.tree
            .set_initial_containing_block(PhysicalSize { width, height });
    }

    pub(in crate::layout) fn measure_cell_intrinsics(
        &mut self,
        text: &mut TextSystem,
        cell_node: AlgorithmNodeId,
    ) -> IntrinsicSizes {
        let (dom, styles, boxes) = (self.dom, self.styles, self.boxes);
        let flow = self.tree.block_style(cell_node).containing_flow;
        self.tree
            .content_inline_sizes(cell_node, flow, |_, available, _, context, lines| {
                measure_inline_algorithm_node(text, dom, styles, boxes, available, context, lines)
            })
    }

    pub(in crate::layout) fn measure_caption_min(
        &mut self,
        text: &mut TextSystem,
        captions: &[(AlgorithmNodeId, f32)],
    ) -> Option<f32> {
        let (dom, styles, boxes) = (self.dom, self.styles, self.boxes);
        captions
            .iter()
            .map(|(caption, margins)| {
                let sizes =
                    self.tree
                        .inline_contribution(*caption, |_, available, _, context, lines| {
                            measure_inline_algorithm_node(
                                text, dom, styles, boxes, available, context, lines,
                            )
                        });
                sizes.min_content + margins
            })
            .reduce(f32::max)
            .filter(|minimum| minimum.is_finite() && *minimum >= 0.0)
    }

    pub(in crate::layout) fn apply_buckram_table_layout(
        &mut self,
        text: &mut TextSystem,
    ) -> Result<(), LayoutError> {
        if !crate::TABLE_LAYOUT {
            return Ok(());
        }
        let mut pendings = std::mem::take(&mut self.pending_tables);
        for pending in &mut pendings {
            let mut ledger = TableShadowLedger::default();
            let (boxes, styles) = (self.boxes, self.styles);
            prepare_table(&mut self.tree, boxes, styles, pending, &mut ledger);
            let contents = pending
                .cell_nodes
                .iter()
                .map(|node| {
                    node.map_or(IntrinsicSizes::ZERO, |node| {
                        self.measure_cell_intrinsics(text, node)
                    })
                })
                .collect::<Vec<_>>();
            let caption_min = self
                .measure_caption_min(text, &pending.captions)
                .unwrap_or(0.0);
            size_columns(&mut self.tree, pending, &contents, caption_min, &mut ledger);
            self.format_rows(text, pending, &mut ledger);
            self.table_shadow.record_table(pending.table, ledger);
        }
        self.pending_tables = pendings;
        text_batch::check_errors(&self.tree)
    }

    fn format_rows(
        &mut self,
        text: &mut TextSystem,
        pending: &mut PendingTable<D::NodeId>,
        ledger: &mut TableShadowLedger,
    ) {
        let (dom, boxes, styles) = (self.dom, self.boxes, self.styles);
        lay_out_rows(
            &mut self.tree,
            boxes,
            styles,
            pending,
            ledger,
            |tree, node, request, edge| {
                format_table_cell(
                    tree,
                    node,
                    request,
                    edge,
                    |_, available, _, context, lines| {
                        measure_inline_algorithm_node(
                            text, dom, styles, boxes, available, context, lines,
                        )
                    },
                    buckram::InlineContent::baselines,
                )
            },
        );
    }

    pub(in crate::layout) fn format_rows_around(
        &mut self,
        text: &mut TextSystem,
        nodes: &[AlgorithmNodeId],
    ) -> Result<(), LayoutError> {
        let tables = tables_around(&self.tree, nodes);
        let mut pendings = std::mem::take(&mut self.pending_tables);
        for pending in &mut pendings {
            if tables.contains(&pending.table_node) {
                let mut ledger = self.table_shadow.take_table(pending.table);
                self.format_rows(text, pending, &mut ledger);
                self.table_shadow.record_table(pending.table, ledger);
            }
        }
        self.pending_tables = pendings;
        text_batch::check_errors(&self.tree)
    }

    pub(in crate::layout) fn table_paint_plane(&self) -> TablePaintPlane {
        table_paint_plane(&self.pending_tables)
    }

    pub(in crate::layout) fn verify_table_layout(
        &mut self,
        live_rect_of: impl Fn(BoxId) -> Option<Fragment>,
    ) {
        if !crate::TABLE_LAYOUT {
            return;
        }
        let pendings = std::mem::take(&mut self.pending_tables);
        for pending in pendings {
            let mut ledger = self.table_shadow.take_table(pending.table);
            verify_one_table(&pending, &live_rect_of, &mut ledger);
            self.table_shadow.record_table(pending.table, ledger);
        }
    }

    pub(in crate::layout) fn build_anonymous_table_grid(
        &mut self,
        box_id: BoxId,
        inherited: Option<&ComputedValues>,
        parent_font_size: f32,
        containing_size: (Option<f32>, Option<f32>),
    ) -> Result<Option<AlgorithmNodeId>, LayoutError> {
        if !crate::TABLE_LAYOUT {
            return Ok(None);
        }
        let table_style = anonymous_table_style(inherited, || self.styles.initial_style());
        let computed = grid_style(&table_style, containing_size);
        debug_assert!(
            self.pending_table_handoff.is_none(),
            "a table handoff must be consumed by its own build_box call"
        );
        let font_size = font_size_px(&computed.font_size, parent_font_size);
        let child_containing_size =
            resolved_child_containing_size(&computed, font_size, containing_size);
        let children = self.build_children(box_id, &computed, font_size, child_containing_size)?;
        let table_handoff = self.pending_table_handoff.take();
        let taffy_style = to_taffy_style(&computed, self.boxes[box_id].flow, font_size);
        let block_style = to_block_style(self.boxes, self.styles, box_id, &computed, font_size);
        let kind = algorithm_kind(&self.boxes[box_id], children.is_empty());
        let node = self.tree.new_with_children_and_block_style(
            kind,
            block_style,
            taffy_style,
            &children,
            vec![box_id],
        );
        enable_flex_grid_static_position_provider(
            &mut self.tree,
            self.styles,
            self.boxes,
            box_id,
            node,
        );
        if let Some((grid, cell_nodes)) = table_handoff {
            self.pending_tables.push(PendingTable {
                table: box_id,
                node: None,
                table_style,
                table_node: node,
                wrapper: None,
                captions: Vec::new(),
                grid,
                collapsed_borders: None,
                collapsed_border_metrics: None,
                cell_nodes,
                font_size,
                containing_width: containing_size.0,
                containing_height: containing_size.1,
                styles: Default::default(),
                columns: None,
                block: None,
            });
        }
        Ok(Some(node))
    }

    pub(in crate::layout) fn build_children(
        &mut self,
        parent: BoxId,
        parent_style: &ComputedValues,
        parent_font_size: f32,
        containing_size: (Option<f32>, Option<f32>),
    ) -> Result<Vec<AlgorithmNodeId>, LayoutError> {
        if crate::TABLE_LAYOUT
            && matches!(
                parent_style.display,
                CssDisplay::Table | CssDisplay::InlineTable
            )
        {
            let table = build_table_grid(self.boxes, self.dom, parent);
            let mut cell_nodes = Vec::with_capacity(table.cells.len());
            let mut children = Vec::with_capacity(table.cells.len());
            for cell in &table.cells {
                let built = self.build_box(
                    cell.source,
                    Some(parent_style),
                    parent_font_size,
                    containing_size,
                )?;
                cell_nodes.push(built);
                let Some(node) = built else {
                    continue;
                };
                children.push(node);
            }
            self.pending_table_handoff = Some((table, cell_nodes));
            return Ok(children);
        }
        self.build_flow_children(
            parent,
            self.boxes[parent].children().to_vec(),
            parent_style,
            parent_font_size,
            containing_size,
        )
    }

    pub(in crate::layout) fn build_flow_children(
        &mut self,
        parent: BoxId,
        child_ids: Vec<BoxId>,
        parent_style: &ComputedValues,
        parent_font_size: f32,
        containing_size: (Option<f32>, Option<f32>),
    ) -> Result<Vec<AlgorithmNodeId>, LayoutError> {
        let mut children = Vec::new();
        let mut inline_group = Vec::new();
        for child in child_ids {
            if box_is_inline(self.boxes, child)
                || (self.boxes[parent].formatting_context == Some(FormattingContextKind::Inline)
                    && self.boxes[child]
                        .origin
                        .node()
                        .and_then(|node| self.styles.get(node))
                        .is_some_and(|style| {
                            (parent_style.writing_mode.is_vertical()
                                || style.writing_mode.is_vertical())
                                && style.display == CssDisplay::Inline
                                && matches!(
                                    style.position,
                                    CssPosition::Absolute | CssPosition::Fixed
                                )
                        }))
            {
                inline_group.push(child);
                continue;
            }
            if !self.inline_group_is_blank(&inline_group, parent_style) {
                children.push(self.build_inline_group(
                    parent,
                    &inline_group,
                    parent_style,
                    containing_size,
                )?);
                self.build_positioned_inline_descendants(
                    &mut children,
                    &inline_group,
                    parent_style,
                    containing_size,
                )?;
            }
            inline_group.clear();
            if let Some(node) =
                self.build_box(child, Some(parent_style), parent_font_size, containing_size)?
            {
                children.push(node);
            }
        }
        if !self.inline_group_is_blank(&inline_group, parent_style) {
            children.push(self.build_inline_group(
                parent,
                &inline_group,
                parent_style,
                containing_size,
            )?);
            self.build_positioned_inline_descendants(
                &mut children,
                &inline_group,
                parent_style,
                containing_size,
            )?;
        }
        Ok(children)
    }

    pub(in crate::layout) fn build_positioned_inline_descendants(
        &mut self,
        children: &mut Vec<AlgorithmNodeId>,
        roots: &[BoxId],
        parent_style: &ComputedValues,
        containing_size: (Option<f32>, Option<f32>),
    ) -> Result<(), LayoutError> {
        for positioned in positioned_roots_in_inline_group(self.boxes, roots) {
            let parent_font_size = inherited_font_size(self.boxes, self.styles, positioned);
            if let Some(node) = self.build_box(
                positioned,
                Some(parent_style),
                parent_font_size,
                containing_size,
            )? {
                children.push(node);
            }
        }
        Ok(())
    }

    pub(in crate::layout) fn inline_group_is_blank(
        &self,
        roots: &[BoxId],
        _parent_style: &ComputedValues,
    ) -> bool {
        roots.is_empty()
    }

    fn is_lone_outside_marker(&self, roots: &[BoxId]) -> bool {
        let [root] = roots else {
            return false;
        };
        let BoxOrigin::Pseudo {
            owner,
            pseudo: buckram::PseudoElement::Marker,
        } = self.boxes[*root].origin
        else {
            return false;
        };
        let mut item = *root;
        while !matches!(self.boxes[item].origin, BoxOrigin::Element(node) if node == owner) {
            let Some(parent) = self.boxes[item].parent() else {
                return false;
            };
            item = parent;
        }
        let in_flow = self.boxes[item]
            .children()
            .iter()
            .filter(|child| {
                let child = &self.boxes[**child];
                child.float == buckram::FloatSide::None
                    && matches!(
                        child.positioning,
                        PositioningScheme::Static
                            | PositioningScheme::Relative
                            | PositioningScheme::Sticky
                    )
            })
            .count();
        in_flow == 1
            && self.styles.marker_text(owner).is_some_and(|marker| !marker.is_empty())
            && self.styles.get(owner).is_some_and(|style| {
                style.list_style_position == livery::values::ListStylePosition::Outside
            })
    }

    pub(in crate::layout) fn build_inline_group(
        &mut self,
        formatting_owner: BoxId,
        roots: &[BoxId],
        parent_style: &ComputedValues,
        containing_size: (Option<f32>, Option<f32>),
    ) -> Result<AlgorithmNodeId, LayoutError> {
        let prepared =
            self.text_batch
                .collect(self.dom, self.styles, self.boxes, roots, parent_style);
        let line_boxes = prepared
            .atomics()
            .map(|(source, _)| self.build_line_box(source, parent_style, containing_size))
            .collect::<Result<Vec<_>, _>>()?;
        let mut measure = InlineMeasure::lines(
            formatting_owner,
            roots.to_vec(),
            parent_style.clone(),
            AtomicBoxes::new(self.dom, self.boxes, prepared.atomics()),
            Some(Arc::clone(&prepared)),
        );
        measure.fills_columns =
            multicol::fills_columns(self.boxes, parent_style, formatting_owner, roots);
        if self.is_lone_outside_marker(roots) {
            measure.hold_marker_line();
        }
        let flow = self.boxes[formatting_owner].flow;
        let node = self.tree.new_leaf_with_line_boxes(
            BlockStyle::anonymous(flow, flow),
            Style {
                display: Display::Block,
                ..Style::default()
            },
            measure,
            &line_boxes,
            roots
                .iter()
                .copied()
                .filter(|root| self.boxes[*root].positioning.is_in_flow())
                .collect(),
        );
        if prepared.supports_vertical_text() {
            self.tree.enable_vertical_leaf_intrinsics(node);
        }
        Ok(node)
    }

    fn build_line_box(
        &mut self,
        source: BoxId,
        line_style: &ComputedValues,
        containing_size: (Option<f32>, Option<f32>),
    ) -> Result<AlgorithmNodeId, LayoutError> {
        let (boxes, styles) = (self.boxes, self.styles);
        let inherited = std::iter::successors(boxes[source].parent(), |id| boxes[*id].parent())
            .find_map(|id| styles.get(boxes.origin_node(id)?))
            .unwrap_or(line_style);
        self.build_box(
            source,
            Some(inherited),
            inherited_font_size(boxes, styles, source),
            containing_size,
        )?
        .ok_or_else(|| LayoutError::retained_state(format!("a line lost its box {source:?}")))
    }
}
