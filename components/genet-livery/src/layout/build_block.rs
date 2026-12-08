// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! The block-level builder: projects the box tree's block, flex, grid and
//! table subtrees into Buckram's algorithm tree.

use super::*;

/// Lower only fully definite horizontal sequential column parameters.
/// Unsupported balancing and cyclic/indefinite inputs remain absent from
/// Buckram's input plane and therefore retain the ordinary fallback.
pub(in crate::layout) fn lower_sequential_multicol(
    computed: &ComputedValues,
    block_style: BlockStyle,
) -> Option<buckram::SequentialMulticolInput> {
    if computed.column_fill != ColumnFill::Auto
        || !block_style.flow.is_horizontal()
        || block_style.position != BuckramBlockPosition::Static
        || block_style.float != FloatSide::None
    {
        return None;
    }
    let absolute = |value: CssLengthPercentage| match value {
        CssLengthPercentage::Zero => Some(0.0),
        CssLengthPercentage::Length(length)
            if length.unit == livery::values::LengthUnit::Px && length.value >= 0.0 =>
        {
            Some(length.value)
        },
        _ => None,
    };
    // Keep admission narrow until the run-side used-size seam resolves the
    // actual content box. These values are validation only and never enter
    // the style-owned input.
    let CssSize::Value(width_value) = computed.width else {
        return None;
    };
    let CssSize::Value(height_value) = computed.height else {
        return None;
    };
    absolute(width_value)?;
    absolute(height_value)?;
    let ColumnCount::Count(column_count) = computed.column_count else {
        return None;
    };
    let gap = match computed.column_gap {
        CssGap::Normal => font_size_px(&computed.font_size, 16.0),
        CssGap::Length(value) => absolute(value)?,
    };
    let column_width = match computed.column_width {
        ColumnWidth::Auto => None,
        ColumnWidth::Length(value) => Some(absolute(value)?),
    };
    buckram::SequentialMulticolInput::new(
        column_count as usize,
        column_width,
        gap,
        buckram::MulticolFill::Auto,
    )
}

pub(in crate::layout) fn lower_sequential_multicol_if_allowed(
    computed: &ComputedValues,
    block_style: BlockStyle,
    nested: bool,
) -> Option<buckram::SequentialMulticolInput> {
    if nested {
        None
    } else {
        lower_sequential_multicol(computed, block_style)
    }
}

pub(in crate::layout) struct PendingTextMeasure {
    node: AlgorithmNodeId,
    source: BoxId,
    style: ComputedValues,
    prepared: std::sync::Arc<crate::text::prepared::PreparedInlineGroup>,
}

pub(in crate::layout) struct BuildState<'a, D: LayoutDom> {
    pub(in crate::layout) dom: &'a D,
    pub(in crate::layout) styles: &'a StylePlane<D::NodeId>,
    pub(in crate::layout) boxes: &'a GeneratedBoxTree<D::NodeId>,
    pub(in crate::layout) tree: AlgorithmTree<TextMeasure, Option<BoxId>>,
    pub(in crate::layout) image_sources: &'a dyn crate::ImageSourceLookup,
    pub(in crate::layout) text: Option<&'a mut TextSystem>,
    pub(in crate::layout) table_shadow: TableShadowLedger,
    pub(in crate::layout) pending_tables: Vec<PendingTable<D::NodeId>>,
    /// An atomic inline root formatted for its contribution: its own
    /// containing-block percentages act as CSS Sizing 3 section 5.2.1 says.
    pub(in crate::layout) contribution_root: Option<D::NodeId>,
    /// An atomic inline root given its shrink-to-fit border-box width, for
    /// the roots Buckram does not size that way itself.
    pub(in crate::layout) width_override: Option<(D::NodeId, f32)>,
    /// The atomic inline root a scratch build formats to measure its
    /// shrink-to-fit width, which it does not measure again.
    pub(in crate::layout) measuring_root: Option<D::NodeId>,
    pub(in crate::layout) pending_text: Vec<PendingTextMeasure>,
}

impl<D> BuildState<'_, D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    pub(in crate::layout) fn prepare_text_measures(&mut self) -> Result<(), LayoutError> {
        if self.pending_text.is_empty() {
            return Ok(());
        }
        let Some(text) = self.text.as_deref_mut() else {
            return Err(LayoutError::retained_state(
                "pending text measures have no text system",
            ));
        };
        static NEXT_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let generation = NEXT_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let fragments = AtomicLayoutPlane::default();
        #[cfg(test)]
        let requests_before_batch = text.shaping_stats().format_requests;
        let mut jobs = Vec::new();
        for (index, pending) in self.pending_text.iter().enumerate() {
            for (width, intrinsic) in [
                (0.01, IntrinsicSizeKind::MinContent),
                (f32::INFINITY, IntrinsicSizeKind::MaxContent),
            ] {
                jobs.push(crate::text::ShapeJob {
                    group: crate::text::InlineGroupId(index),
                    generation,
                    key: text.prepared_shape_key::<D::NodeId, _>(
                        &pending.prepared,
                        &fragments,
                        width,
                        Some(intrinsic),
                        &pending.style,
                    ),
                });
            }
        }
        let results = text.shape_batch(&jobs, generation).map_err(|error| {
            LayoutError::retained_state(format!("text batch rejected: {error:?}"))
        })?;
        #[cfg(test)]
        assert_eq!(
            text.shaping_stats().format_requests,
            requests_before_batch,
            "the ready batch must flush before intrinsic placement"
        );
        let mut replacements = HashMap::new();
        for (index, pending) in self.pending_text.iter().enumerate() {
            let mut measure = self
                .tree
                .context(pending.node)
                .expect("pending text context")
                .clone();
            let roots = [pending.source];
            let request = |width, intrinsic| InlineRequest {
                roots: &roots,
                parent_style: &pending.style,
                width,
                intrinsic_kind: Some(intrinsic),
                line_constraints: None,
            };
            if let Some(layout) = text
                .format_prepared_inline_group::<D::NodeId, _>(
                    &pending.prepared,
                    &fragments,
                    self.dom.quirks_mode(),
                    request(0.01, IntrinsicSizeKind::MinContent),
                    crate::text::Candidates::AtomicNoLate {
                        results: &results[index * 2..index * 2 + 2],
                        generation,
                        group: crate::text::InlineGroupId(index),
                    },
                )
                .expect("atomic formatting cannot fail")
            {
                measure.min_width = layout.size().0;
            }
            if let Some(layout) = text
                .format_prepared_inline_group::<D::NodeId, _>(
                    &pending.prepared,
                    &fragments,
                    self.dom.quirks_mode(),
                    request(f32::INFINITY, IntrinsicSizeKind::MaxContent),
                    crate::text::Candidates::AtomicNoLate {
                        results: &results[index * 2..index * 2 + 2],
                        generation,
                        group: crate::text::InlineGroupId(index),
                    },
                )
                .expect("atomic formatting cannot fail")
            {
                measure.max_width = layout.size().0.max(measure.min_width);
                measure.height = layout.size().1;
                measure.baselines = layout.baselines();
                measure.wrap = Some(Box::new(TextWrap {
                    source: pending.source,
                    parent_style: pending.style.clone(),
                    formatted: Vec::new(),
                    prepared: pending.prepared.clone(),
                    generation,
                    group: crate::text::InlineGroupId(index),
                    results: vec![results[index * 2].clone(), results[index * 2 + 1].clone()],
                }));
            }
            replacements.insert(pending.node, measure);
        }
        self.tree.update_contexts(|node, context| {
            if let Some(replacement) = replacements.remove(&node) {
                *context = replacement;
            }
        });
        self.pending_text.clear();
        Ok(())
    }

    fn has_multicol_ancestor(&self, box_id: BoxId) -> bool {
        let mut ancestor = self.boxes[box_id].parent();
        while let Some(box_id) = ancestor {
            if let Some(node) = self.boxes.origin_node(box_id)
                && self
                    .styles
                    .get(node)
                    .is_some_and(|computed| matches!(computed.column_count, ColumnCount::Count(_)))
            {
                return true;
            }
            ancestor = self.boxes[box_id].parent();
        }
        false
    }

    /// One intrinsic inline query through the same measure contract the main
    /// layout uses. Only sound once painted fragments have been collected,
    /// because it recomputes the subtree's scratch layout.
    pub(in crate::layout) fn measure_intrinsic_width(
        &mut self,
        node: AlgorithmNodeId,
        available: AlgorithmAvailableSpace,
    ) -> f32 {
        self.tree
            .compute_layout_with_measure_excluding_out_of_flow_children(
                node,
                AlgorithmSize::new(available, AlgorithmAvailableSpace::MaxContent),
                |known, available, _, context, _| {
                    let Some(context) = context else {
                        return AlgorithmSize::new(0.0, 0.0);
                    };
                    let available_width = match available.width {
                        AlgorithmAvailableSpace::Definite(width) => width,
                        AlgorithmAvailableSpace::MinContent => context.min_width,
                        AlgorithmAvailableSpace::MaxContent => context.max_width,
                    };
                    AlgorithmSize::new(
                        known
                            .width
                            .unwrap_or(context.max_width.min(available_width.max(0.0))),
                        known.height.unwrap_or(context.height),
                    )
                },
            );
        self.tree.layout(node).width
    }

    /// Measure one cell's border-box intrinsic pair through the live measure
    /// contract. The cell's own width sizing is neutralized for the query,
    /// because Buckram applies those constraints itself, and restored
    /// afterwards so the main layout pass sees the real style.
    pub(in crate::layout) fn measure_cell_intrinsics(
        &mut self,
        cell_node: AlgorithmNodeId,
        nested_tables: &HashMap<AlgorithmNodeId, IntrinsicTableWrapper>,
    ) -> Option<IntrinsicSizes> {
        let nested_tables = nested_table_wrappers_in_cell(&self.tree, cell_node, nested_tables);
        let style = self.tree.style_mut(cell_node);
        let saved = (style.size.width, style.min_size.width, style.max_size.width);
        style.size.width = Dimension::auto();
        style.min_size.width = LengthPercentageAuto::auto();
        style.max_size.width = LengthPercentageAuto::auto();
        let direct_child_width = |tree: &AlgorithmTree<TextMeasure, Option<BoxId>>| {
            tree.children(cell_node)
                .iter()
                .filter(|child| !tree.block_style(**child).is_out_of_flow())
                .map(|child| tree.unrounded_layout(*child).width)
                .reduce(f32::max)
                .unwrap_or_else(|| tree.unrounded_layout(cell_node).width)
        };
        for table in &nested_tables {
            set_query_table_wrapper_width(&mut self.tree, table.node, table.sizes.min_content);
        }
        self.measure_intrinsic_width(cell_node, AlgorithmAvailableSpace::MinContent);
        let min = direct_child_width(&self.tree);
        for table in &nested_tables {
            set_query_table_wrapper_width(&mut self.tree, table.node, table.sizes.max_content);
        }
        self.measure_intrinsic_width(cell_node, AlgorithmAvailableSpace::MaxContent);
        let max = direct_child_width(&self.tree);
        for table in &nested_tables {
            set_query_table_wrapper_width(&mut self.tree, table.node, table.used);
        }
        let style = self.tree.style_mut(cell_node);
        (style.size.width, style.min_size.width, style.max_size.width) = saved;
        IntrinsicSizes::new(min, max.max(min))
    }

    /// The floor a caption puts under the table's inline size.
    ///
    /// Its own min-content width plus its horizontal margins, which is what
    /// C5 and C6 of the K4e1 interop matrix pin. Unlike a cell measurement
    /// this does *not* neutralize the caption's own `width`: C7 shows a
    /// specified caption width participating like any other box, so a
    /// `width: 300px` caption puts a floor of 300 under the table. Several
    /// captions each put their own floor down and the widest one wins.
    pub(in crate::layout) fn measure_caption_min(
        &mut self,
        captions: &[(AlgorithmNodeId, f32)],
    ) -> Option<f32> {
        captions
            .iter()
            .map(|(caption, margins)| {
                self.measure_intrinsic_width(*caption, AlgorithmAvailableSpace::MinContent)
                    + margins
            })
            .reduce(f32::max)
            .filter(|minimum| minimum.is_finite() && *minimum >= 0.0)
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
        let font_size = font_size_px(&computed.font_size, parent_font_size);
        let child_containing_size =
            resolved_child_containing_size(&computed, font_size, containing_size);
        let table = build_table_grid(self.boxes, self.dom, box_id);
        let mut cell_nodes = Vec::with_capacity(table.cells.len());
        let mut children = Vec::with_capacity(table.cells.len());
        for cell in &table.cells {
            let built = self.build_box(
                cell.source,
                Some(&computed),
                font_size,
                child_containing_size,
            )?;
            cell_nodes.push(built);
            if let Some(node) = built {
                children.push(node);
            }
        }
        let mut out_of_flow_parts = Vec::with_capacity(table.out_of_flow_parts.len());
        for part in &table.out_of_flow_parts {
            let Some(node) =
                self.build_box(*part, Some(&computed), font_size, child_containing_size)?
            else {
                continue;
            };
            out_of_flow_parts.push(DetachedTablePart {
                box_id: *part,
                node,
            });
        }
        let taffy_style = to_taffy_style(&computed, font_size);
        let block_style = to_block_style(self.boxes, self.styles, box_id, &computed, font_size);
        let kind = algorithm_kind(&self.boxes[box_id], children.is_empty());
        let node = self.tree.new_with_children_and_block_style(
            kind,
            block_style,
            taffy_style,
            &children,
            Some(box_id),
        );
        enable_flex_grid_static_position_provider(
            &mut self.tree,
            self.styles,
            self.boxes,
            box_id,
            node,
        );
        self.pending_tables.push(PendingTable {
            table: box_id,
            node: None,
            table_style,
            table_node: node,
            wrapper: None,
            captions: Vec::new(),
            grid: table,
            collapsed_borders: None,
            collapsed_border_metrics: None,
            cell_nodes,
            out_of_flow_parts,
            font_size,
            containing_width: containing_size.0,
            containing_height: containing_size.1,
            assigned: None,
            block: None,
        });
        Ok(Some(node))
    }

    /// K4c5b and K4d6b: compute Buckram's columns for every noted table and
    /// pin them as explicit grid tracks, then lay out the block axis. Runs
    /// after the tree is built and before the main layout pass; the queries
    /// only scribble on scratch layout state that the main pass recomputes.
    pub(in crate::layout) fn apply_buckram_table_layout(&mut self) {
        if !crate::TABLE_LAYOUT {
            return;
        }
        let mut pendings = std::mem::take(&mut self.pending_tables);
        let mut aggregate = std::mem::take(&mut self.table_shadow);
        let mut intrinsic_wrappers = HashMap::new();
        for pending in &mut pendings {
            self.table_shadow = TableShadowLedger::default();
            {
                let computed = pending.table_style.clone();
                pending.collapsed_border_metrics = None;
                pending.collapsed_borders = if computed.border_collapse == BorderCollapse::Collapse
                {
                    match collapsed_table_borders(
                        self.boxes,
                        self.styles,
                        &pending.grid,
                        pending.table,
                        &computed,
                        pending.font_size,
                    ) {
                        Ok(borders) => {
                            pending.collapsed_border_metrics = Some(borders.metrics);
                            self.table_shadow.collapsed_metrics += 1;
                            Some(borders.winners)
                        },
                        Err(error) => {
                            self.table_shadow.skip(
                                pending.table,
                                crate::table_shadow::TableShadowSkip::CollapsedBorder(error),
                            );
                            None
                        },
                    }
                } else {
                    None
                };
                let intrinsics = pending
                    .cell_nodes
                    .clone()
                    .into_iter()
                    .map(|cell_node| {
                        cell_node.and_then(|node| {
                            self.measure_cell_intrinsics(node, &intrinsic_wrappers)
                        })
                    })
                    .collect::<Vec<_>>();
                let caption_min = self.measure_caption_min(&pending.captions.clone());
                let columns = buckram_table_columns(
                    self.boxes,
                    self.styles,
                    &pending.grid,
                    pending.table,
                    &computed,
                    pending.collapsed_border_metrics.as_ref(),
                    pending.font_size,
                    pending.containing_width,
                    caption_min,
                    &intrinsics,
                    &mut self.table_shadow,
                );
                pending.assigned = columns;
                self.size_wrapper_from_grid(pending);
                if matches!(pending.table_style.width, CssSize::Auto)
                    && let (Some(wrapper), Some(inline)) =
                        (pending.wrapper, pending.assigned.as_ref())
                    && let Some(sizes) = inline.wrapper_intrinsic_sizes
                {
                    intrinsic_wrappers.insert(
                        wrapper,
                        IntrinsicTableWrapper {
                            node: wrapper,
                            sizes,
                            used: inline.used_grid_inline_size,
                        },
                    );
                }
            }
            self.apply_buckram_table_rows(std::slice::from_mut(pending));
            aggregate.record_table(pending.table, std::mem::take(&mut self.table_shadow));
        }
        self.table_shadow = aggregate;
        self.pending_tables = pendings;
    }

    /// Give the wrapper the grid's border-edge width, which is CSS Tables 3
    /// section 2.2.1: "the width of the table wrapper box is the border-edge
    /// width of the table grid box inside it."
    ///
    /// Buckram's table inline sizing has just produced that width, so the rule
    /// is an assignment rather than a measurement, and an `auto` table width is
    /// no harder than a specified one - the shrink-wrapping already happened,
    /// inside the table algorithm that owns it.
    ///
    /// A table Buckram deferred has no such width. Its wrapper falls back to
    /// the `float: left` shrink-to-fit that stood in for this rule before
    /// K4e2, whose domain is now exactly the deferral set.
    pub(in crate::layout) fn size_wrapper_from_grid(&mut self, pending: &PendingTable<D::NodeId>) {
        let (Some(wrapper), Some(inline)) = (pending.wrapper, pending.assigned.as_ref()) else {
            return;
        };
        // The fallback float was applied when the tree was built, before this
        // width existed. Retire it here rather than leaving both in play - but
        // only where it was this route that put it there, never where the
        // author wrote `float` on the table and K4e1 migrated it.
        let authored_float = pending
            .node
            .and_then(|node| self.styles.get(node))
            .is_some_and(|computed| computed.float != CssFloat::None);
        let style = self.tree.style_mut(wrapper);
        style.size.width = Dimension::length(inline.used_grid_inline_size);
        if !authored_float {
            style.float = TaffyFloat::None;
        }
        self.tree
            .set_table_wrapper_inline_size(wrapper, inline.used_grid_inline_size);
    }

    /// Run Buckram's block pipeline for every table whose columns it assigned.
    pub(in crate::layout) fn apply_buckram_table_rows(
        &mut self,
        pendings: &mut [PendingTable<D::NodeId>],
    ) {
        if !crate::TABLE_LAYOUT {
            return;
        }
        let mut ledger = std::mem::take(&mut self.table_shadow.block);
        let Self {
            tree,
            styles,
            boxes,
            table_shadow,
            ..
        } = self;
        for pending in pendings {
            let Some(inline) = pending.assigned.as_ref() else {
                continue;
            };
            let computed = &pending.table_style;
            let Some(inputs) = table_block_inputs(
                boxes,
                styles,
                &pending.grid,
                pending.table,
                computed,
                pending.collapsed_border_metrics.as_ref(),
                pending.font_size,
                pending.containing_height,
                &mut ledger,
            ) else {
                continue;
            };
            let mut formatter = CellFormatter(|request: TableCellLayoutInput| {
                let index = pending
                    .grid
                    .cells
                    .iter()
                    .position(|cell| cell.source == request.box_id)
                    .ok_or(TableRowLayoutError::InvalidCellOutput {
                        box_id: request.box_id,
                    })?;
                let node =
                    pending.cell_nodes[index].ok_or(TableRowLayoutError::InvalidCellOutput {
                        box_id: request.box_id,
                    })?;
                Ok(format_table_cell(
                    tree,
                    node,
                    request,
                    &inputs.cells[index],
                    |context: &mut TextMeasure, geometry| {
                        (
                            context.max_width.min(geometry.width.max(0.0)),
                            context.height,
                        )
                    },
                    text_baselines,
                ))
            });
            pending.block = buckram_table_block(
                &pending.grid,
                pending.table,
                inline,
                &inputs,
                pending.containing_height,
                &mut formatter,
                &mut ledger,
            );
            if let Some(block) = &mut pending.block {
                apply_relative_table_part_offsets(
                    block,
                    pending.table,
                    boxes,
                    styles,
                    pending.font_size,
                    inline.used_grid_inline_size,
                    &mut table_shadow.positioning_gaps,
                );
                commit_table_block(tree, pending.table_node, block, inline, |box_id| {
                    pending
                        .grid
                        .cells
                        .iter()
                        .position(|cell| cell.source == box_id)
                        .and_then(|index| pending.cell_nodes[index])
                });
            }
        }
        table_shadow.block = ledger;
    }

    /// The retained structural paint model for every table Buckram laid out.
    pub(in crate::layout) fn table_paint_plane(&self) -> TablePaintPlane {
        table_paint_plane(&self.pending_tables, self.boxes, self.styles)
    }

    /// Assert the painted fragments honored every assigned column vector, and
    /// record how far the painted cells sit from Buckram's block rectangles.
    /// Runs after fragment collection.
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

    /// Format each detached table part only after K4d has emitted its
    /// in-flow structural parent. The parent fragment is the zero-track
    /// static-position source; the local root itself never joins the table
    /// algorithm tree or changes a row/column measurement.
    pub(in crate::layout) fn collect_out_of_flow_table_parts(
        &mut self,
        fragments: &mut FragmentTree,
        tables: &TableFragmentPlane,
    ) -> Result<(), LayoutError> {
        if !crate::TABLE_LAYOUT {
            return Ok(());
        }
        let parts = self
            .pending_tables
            .iter()
            .flat_map(|table| table.out_of_flow_parts.iter().copied())
            .collect::<Vec<_>>();
        for part in parts {
            let Some(parent_box) = self.boxes[part.box_id].parent() else {
                continue;
            };
            let Some(parent) = fragments.fragment_ids_for_box(parent_box).last().copied() else {
                continue;
            };
            let Some(containing) = fragments.get(parent).map(TreeFragment::physical_rect) else {
                continue;
            };
            self.tree.compute_layout_with_measure(
                part.node,
                AlgorithmSize::new(
                    AlgorithmAvailableSpace::Definite(containing.width),
                    AlgorithmAvailableSpace::Definite(containing.height),
                ),
                |known, available, _, context, _| {
                    measure_text_algorithm_node(known, available, context)
                },
            );
            let mut output = FragmentOutput {
                fragments,
                column: None,
            };
            collect_fragments(
                &self.tree,
                self.boxes,
                part.node,
                FragmentCursor {
                    origin: Point {
                        x: containing.x,
                        y: containing.y,
                    },
                    containing,
                    parent: Some(parent),
                },
                tables,
                &mut output,
            )?;
        }
        Ok(())
    }

    /// The single entry every nesting level of the block descent passes
    /// through, so it is where the descent buys stack. `build_box` ->
    /// `build_children` -> `build_flow_children` -> `build_box` is the cycle;
    /// the other two are unreachable except through this one, so guarding here
    /// covers the whole loop with one check per level.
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

    /// `node`'s shrink-to-fit border-box width against `containing_size`,
    /// measured on a scratch build of its box, when Buckram does not size it
    /// that way itself (`fallback_shrink_to_fit_width`).
    fn measured_shrink_to_fit_width(
        &self,
        box_id: BoxId,
        node: D::NodeId,
        inherited: Option<&ComputedValues>,
        parent_font_size: f32,
        containing_size: (Option<f32>, Option<f32>),
    ) -> Result<Option<f32>, LayoutError> {
        let Some(basis_width) = containing_size.0 else {
            return Ok(None);
        };
        let mut scratch = BuildState {
            dom: self.dom,
            styles: self.styles,
            boxes: self.boxes,
            tree: {
                let mut tree = AlgorithmTree::new();
                tree.set_calc_resolver(resolve_taffy_calc);
                tree
            },
            image_sources: self.image_sources,
            text: None,
            table_shadow: TableShadowLedger::default(),
            pending_tables: Vec::new(),
            contribution_root: None,
            width_override: None,
            measuring_root: Some(node),
            pending_text: Vec::new(),
        };
        let Some(root) = scratch.build_box(box_id, inherited, parent_font_size, containing_size)?
        else {
            return Ok(None);
        };
        scratch.prepare_text_measures()?;
        Ok(fallback_shrink_to_fit_width(
            &mut scratch,
            root,
            node,
            basis_width,
        ))
    }

    fn build_box_on_this_stack(
        &mut self,
        box_id: BoxId,
        inherited: Option<&ComputedValues>,
        parent_font_size: f32,
        containing_size: (Option<f32>, Option<f32>),
    ) -> Result<Option<AlgorithmNodeId>, LayoutError> {
        match self.boxes[box_id].origin {
            BoxOrigin::Element(node) => {
                let mut computed = self
                    .styles
                    .get(node)
                    .cloned()
                    .unwrap_or_else(|| self.styles.initial_style());
                if self.contribution_root == Some(node) {
                    contribution_style(&mut computed);
                }
                // The one-shot entry has no atomic pass, so an atomic root
                // Buckram does not shrink to fit takes that pass's fallback
                // here, against its real containing block.
                let width = match self.width_override {
                    Some((target, width)) if target == node => Some(width),
                    _ if self.text.is_none()
                        && computed.width == CssSize::Auto
                        && computed.display != CssDisplay::InlineTable
                        && self.measuring_root != Some(node)
                        && self.boxes.principal_box(node) == Some(box_id)
                        && self.boxes[box_id].display.outside == Some(DisplayOutside::Inline)
                        && is_atomic_inline_box(self.dom, self.styles, node)
                        && !is_replaced_element(self.dom, node)
                        && !has_atomic_inline_ancestor(self.dom, self.styles, self.boxes, node) =>
                    {
                        self.measured_shrink_to_fit_width(
                            box_id,
                            node,
                            inherited,
                            parent_font_size,
                            containing_size,
                        )?
                    },
                    _ => None,
                };
                if let Some(width) = width {
                    computed.width = CssSize::Value(CssLengthPercentage::Length(Length {
                        value: width,
                        unit: livery::values::LengthUnit::Px,
                    }));
                    computed.box_sizing = CssBoxSizing::BorderBox;
                }
                // K4e1: the wrapper above this grid took the properties
                // CSS 2.1 section 17.4 assigns to it; the grid sees them unset.
                let (computed, table_style) =
                    if self.boxes[box_id].display.internal_table == Some(InternalTableRole::Grid) {
                        (grid_style(&computed, containing_size), Some(computed))
                    } else {
                        (computed, None)
                    };
                let font_size = font_size_px(&computed.font_size, parent_font_size);
                let mut child_containing_size =
                    resolved_child_containing_size(&computed, font_size, containing_size);
                if self
                    .dom
                    .parent(node)
                    .is_some_and(|parent| self.dom.kind(parent) == NodeKind::Document)
                {
                    // The root element's containing block is the initial
                    // containing block. Preserve its definite block size for
                    // percentage-height descendants even when the root's own
                    // height is auto.
                    child_containing_size.1 = child_containing_size.1.or(containing_size.1);
                }
                // A `display: table` box takes its flattened cells directly,
                // so the row-group and row boxes never enter the tree.
                let table = (crate::TABLE_LAYOUT
                    && matches!(
                        computed.display,
                        CssDisplay::Table | CssDisplay::InlineTable
                    ))
                .then(|| build_table_grid(self.boxes, self.dom, box_id));
                let mut table_cell_nodes = Vec::new();
                let mut table_out_of_flow_parts = Vec::new();
                let projected_textarea = self.dom.form_control_state(node).is_some()
                    && self.dom.element_name(node).is_some_and(|name| {
                        name.ns.as_str() == "http://www.w3.org/1999/xhtml"
                            && name.local.as_str().eq_ignore_ascii_case("textarea")
                    });
                let children = if projected_textarea {
                    Vec::new()
                } else if let Some(table) = table.as_ref() {
                    let mut children = Vec::with_capacity(table.cells.len());
                    for cell in &table.cells {
                        let built = self.build_box(
                            cell.source,
                            Some(&computed),
                            font_size,
                            child_containing_size,
                        )?;
                        table_cell_nodes.push(built);
                        let Some(taffy_node) = built else {
                            continue;
                        };
                        children.push(taffy_node);
                    }
                    for part in &table.out_of_flow_parts {
                        let Some(node) = self.build_box(
                            *part,
                            Some(&computed),
                            font_size,
                            child_containing_size,
                        )?
                        else {
                            continue;
                        };
                        table_out_of_flow_parts.push(DetachedTablePart {
                            box_id: *part,
                            node,
                        });
                    }
                    children
                } else {
                    self.boxes[box_id]
                        .children()
                        .iter()
                        .filter_map(|child| {
                            self.build_box(
                                *child,
                                Some(&computed),
                                font_size,
                                child_containing_size,
                            )
                            .transpose()
                        })
                        .collect::<Result<Vec<_>, _>>()?
                };
                let mut taffy_style = to_taffy_style(&computed, font_size);
                taffy_style.size.width =
                    dimension_with_basis(computed.width, font_size, containing_size.0);
                taffy_style.size.height =
                    dimension_with_basis(computed.height, font_size, containing_size.1);
                taffy_style.min_size.width =
                    size_limit_with_basis(computed.min_width, font_size, containing_size.0);
                taffy_style.min_size.height =
                    size_limit_with_basis(computed.min_height, font_size, containing_size.1);
                taffy_style.max_size.width =
                    size_limit_with_basis(computed.max_width, font_size, containing_size.0);
                taffy_style.max_size.height =
                    size_limit_with_basis(computed.max_height, font_size, containing_size.1);
                let replaced_size = apply_replaced_intrinsic_style(
                    &mut taffy_style,
                    self.dom,
                    node,
                    &computed,
                    self.image_sources,
                    font_size,
                    matches!(
                        self.boxes[box_id].display.outside,
                        Some(buckram::DisplayOutside::Block)
                    ) && !stretched_by_ancestor_context(self.boxes, box_id),
                    // Percentage padding against an indefinite basis is zero.
                    containing_size.0.unwrap_or(0.0),
                )
                .or_else(|| {
                    apply_form_control_intrinsic_style(
                        &mut taffy_style,
                        self.dom,
                        node,
                        &computed,
                        font_size,
                        containing_size.0.unwrap_or(0.0),
                    )
                });
                // Taffy exempts a compressible replaced element from block
                // stretch-sizing (CSS 2.1 10.3.4) and from grid `normal`
                // stretching (css-grid-1 6.2). Two conditions narrow it.
                //
                // It is armed only for a box that actually becomes a measured
                // leaf, where the natural content size is available.
                //
                // And only under `content-box`. Arming it for a border-box
                // replaced element changes which path applies CSS 2.1 10.4's
                // ratio-preserving min/max clamp, and box-sizing-replaced-001,
                // -002 and -003 fail when it does. The cost is named: a
                // border-box replaced element still stretches, in a block
                // container and as a grid item alike.
                // Since taffy's block path stopped reading this flag, arming it
                // reaches only the grid `normal` exemption, so border-box leaves
                // are safe to include: a border-box replaced grid item no longer
                // stretches either.
                taffy_style.item_is_replaced = replaced_size.is_some() && children.is_empty();
                let block_style =
                    to_block_style(self.boxes, self.styles, box_id, &computed, font_size);
                let kind = algorithm_kind(&self.boxes[box_id], children.is_empty());
                let dom_node = node;
                let node =
                    if let Some((width, height)) = replaced_size.filter(|_| children.is_empty()) {
                        self.tree.new_leaf_with_context_and_block_style(
                            block_style,
                            taffy_style,
                            TextMeasure {
                                min_width: width,
                                max_width: width,
                                height,
                                baselines: None,
                                wrap: None,
                                vertical: false,
                            },
                            Some(box_id),
                        )
                    } else {
                        self.tree.new_with_children_and_block_style(
                            kind,
                            block_style,
                            taffy_style,
                            &children,
                            Some(box_id),
                        )
                    };
                if let Some(input) = lower_sequential_multicol_if_allowed(
                    &computed,
                    block_style,
                    self.has_multicol_ancestor(box_id),
                ) {
                    self.tree.set_sequential_multicol(node, input);
                }
                enable_flex_grid_static_position_provider(
                    &mut self.tree,
                    self.styles,
                    self.boxes,
                    box_id,
                    node,
                );
                // K4c5b: Buckram owns this table's columns. They are computed
                // before the main layout pass, once the whole tree exists and
                // intrinsic queries can run, and pinned as explicit tracks.
                if let Some(grid) = table {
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
                        cell_nodes: std::mem::take(&mut table_cell_nodes),
                        out_of_flow_parts: std::mem::take(&mut table_out_of_flow_parts),
                        font_size,
                        containing_width: containing_size.0,
                        containing_height: containing_size.1,
                        assigned: None,
                        block: None,
                    });
                }
                if supports_nested_float_state(&self.boxes[box_id], block_style, kind) {
                    self.tree.enable_nested_float_state(node);
                }
                if block_style.float != FloatSide::None
                    && self.boxes[box_id].float_context == FloatContextProvenance::Inline
                {
                    self.tree.mark_inline_context_float(node);
                }
                if supports_float_avoidance(&self.boxes[box_id], block_style, kind) {
                    self.tree.enable_float_avoidance(node);
                }
                if supports_intrinsic_shrink_to_fit(
                    &self.tree,
                    node,
                    self.boxes,
                    box_id,
                    &computed,
                    block_style,
                    kind,
                ) {
                    self.tree.enable_intrinsic_shrink_to_fit(node);
                }
                Ok(Some(node))
            },
            BoxOrigin::Text(node) => {
                let text = self.dom.text(node).unwrap_or("");
                let preserves_whitespace = inherited.is_some_and(|style| {
                    matches!(
                        style.white_space_collapse,
                        WhiteSpaceCollapse::Preserve | WhiteSpaceCollapse::BreakSpaces
                    )
                });
                if text.is_empty() || (!preserves_whitespace && is_collapsible_whitespace(text)) {
                    return Ok(None);
                }
                let font_size = parent_font_size;
                let line_height = inherited
                    .map(|style| line_height_px(&style.line_height, font_size))
                    .unwrap_or(font_size * 1.2);
                let min_width = if preserves_whitespace {
                    text.lines()
                        .map(|line| line.chars().count())
                        .max()
                        .unwrap_or(0)
                } else {
                    collapsed_word_width(text)
                } as f32
                    * font_size
                    * 0.6;
                let max_width = if preserves_whitespace {
                    min_width
                } else {
                    collapsed_text_width(text) as f32 * font_size * 0.6
                };
                let line_count = if preserves_whitespace {
                    text.lines().count().max(1)
                } else {
                    1
                };
                let height = line_count as f32 * line_height;
                let baselines = None;
                let wrap = None;
                let prepared = self
                    .text
                    .as_deref_mut()
                    .zip(inherited)
                    .map(|(text, style)| {
                        (
                            style.clone(),
                            std::sync::Arc::new(text.prepare_inline_group(
                                self.dom,
                                self.styles,
                                self.boxes,
                                &[box_id],
                                style,
                            )),
                        )
                    });
                // Vertical lines measure their inline size on the height axis.
                let vertical = prepared
                    .as_ref()
                    .is_some_and(|(_, prepared)| prepared.supports_vertical_text());
                let node = self.tree.new_leaf_with_context_and_block_style(
                    anonymous_block_style(self.boxes, box_id),
                    Style {
                        display: Display::Block,
                        ..Style::default()
                    },
                    TextMeasure {
                        min_width,
                        max_width,
                        height,
                        baselines,
                        wrap,
                        vertical,
                    },
                    Some(box_id),
                );
                if vertical {
                    self.tree.enable_vertical_leaf_intrinsics(node);
                }
                if let Some((style, prepared)) = prepared {
                    self.pending_text.push(PendingTextMeasure {
                        node,
                        source: box_id,
                        style,
                        prepared,
                    });
                }
                Ok(Some(node))
            },
            BoxOrigin::Pseudo {
                owner,
                pseudo: buckram::PseudoElement::Marker,
            } => {
                let marker_only_inline_run = self.boxes[box_id].parent().is_some_and(|parent| {
                    matches!(self.boxes[parent].origin, BoxOrigin::Anonymous { .. })
                        && self.boxes[parent].formatting_context
                            == Some(FormattingContextKind::Inline)
                        && self.boxes[parent].children() == [box_id]
                });
                if !marker_only_inline_run {
                    return Ok(None);
                }
                let Some(style) = self.styles.get(owner) else {
                    return Ok(None);
                };
                let Some(marker) =
                    crate::text::inside_marker_text(self.dom, self.styles, owner, style)
                else {
                    return Ok(None);
                };
                let font_size = font_size_px(&style.font_size, parent_font_size);
                let line_height = line_height_px(&style.line_height, font_size);
                // Marker strings preserve repeated authored spaces.
                let marker_width = marker.chars().count() as f32 * font_size * 0.6;
                let min_width = marker_width;
                let max_width = marker_width;
                let node = self.tree.new_leaf_with_context_and_block_style(
                    anonymous_block_style(self.boxes, box_id),
                    Style {
                        display: Display::Block,
                        ..Style::default()
                    },
                    TextMeasure {
                        min_width,
                        max_width: max_width.max(min_width),
                        height: line_height,
                        baselines: None,
                        wrap: None,
                        vertical: false,
                    },
                    Some(box_id),
                );
                Ok(Some(node))
            },
            BoxOrigin::Pseudo { owner, pseudo }
                if generated_image::is_generated_image(&self.boxes[box_id]) =>
            {
                self.build_generated_image(box_id, owner, pseudo, parent_font_size, containing_size)
            },
            BoxOrigin::Pseudo { .. } | BoxOrigin::Anonymous { .. } => {
                if let Some(grid) = (self.boxes[box_id].display.internal_table
                    == Some(InternalTableRole::Wrapper))
                .then(|| wrapped_table_grid(self.boxes, box_id))
                .flatten()
                {
                    // See InlineBuildState's corresponding K4e1 wrapper.
                    let table = match legacy_origin_node(self.boxes, grid) {
                        Some(element) => self
                            .styles
                            .get(element)
                            .cloned()
                            .unwrap_or_else(|| self.styles.initial_style()),
                        None => anonymous_table_style(inherited, || self.styles.initial_style()),
                    };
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
                    let mut taffy_style = to_taffy_style(&computed, font_size);
                    let logical_wrapper =
                        wrapper_uses_logical_block_axis(&mut taffy_style, self.boxes[box_id].flow);
                    if wrapper_needs_float_fallback(self.boxes, box_id, &taffy_style) {
                        taffy_style.float = TaffyFloat::Left;
                    }
                    let wrapper_grid_width = wrapper_width_from_grid(&to_taffy_style(
                        &grid_style(&table, containing_size),
                        font_size,
                    ));
                    if let Some(width) = wrapper_grid_width {
                        taffy_style.size.width = width;
                    }
                    let block_style =
                        to_block_style(self.boxes, self.styles, box_id, &computed, font_size);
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
                        Some(box_id),
                    );
                    if let Some(width) = wrapper_grid_width.and_then(Dimension::into_option) {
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
                let children = self.boxes[box_id]
                    .children()
                    .iter()
                    .filter_map(|child| {
                        self.build_box(*child, Some(&computed), parent_font_size, containing_size)
                            .transpose()
                    })
                    .collect::<Result<Vec<_>, _>>()?;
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
                    Some(box_id),
                );
                enable_flex_grid_static_position_provider(
                    &mut self.tree,
                    self.styles,
                    self.boxes,
                    box_id,
                    node,
                );
                if supports_nested_float_state(&self.boxes[box_id], block_style, kind) {
                    self.tree.enable_nested_float_state(node);
                }
                Ok(Some(node))
            },
        }
    }
}
