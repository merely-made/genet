use std::{collections::HashMap, hash::Hash};

#[cfg(test)]
thread_local! {
    static SUMMARY_FOLDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

use buckram::{
    AlgorithmNodeId, BoxId, BoxOrigin, CaptionMinContribution, CollapsedBorderMetrics,
    IntrinsicSizes, ResolvedTableBorderGrid, TableAutomaticColumnMeasureInput,
    TableAutomaticInlineSizingIndefinite, TableAutomaticInlineSizingInput,
    TableAutomaticInlineSizingOutcome, TableBlockLayout, TableCellInlineMeasure, TableDeferral,
    TableFixedInlineSizingInput, TableFixedInlineSizingOutcome, TableGrid,
    TableInlineBorderMetrics, TableInlineSizingError, TableInlineSizingResult,
    TableSeparatedBorderMetrics, TableTrackVisibility, TableTrackVisibilityState,
    measure_automatic_columns, size_automatic_table_inline, size_fixed_table_inline,
};
use livery::{
    ComputedValues,
    values::{BorderCollapse, ComputedColor, TableLayout as CssTableLayout, Visibility},
};

use crate::{
    StylePlane,
    box_tree::GeneratedBoxTree,
    table_block::TableBlockLedger,
    table_sizing::{
        CollapsedBorderLoweringError, automatic_table_track_inputs, collapsed_cell_inline_style,
        collapsed_table_inline_metrics, fixed_table_track_inputs, table_cell_inline_style,
        table_inline_constraints,
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableSizingQuantity {
    ColumnCount,
    ColumnSize(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableSizingDivergence {
    pub table: BoxId,
    pub quantity: TableSizingQuantity,
    pub buckram: f32,
    pub livery: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TableShadowSkip {
    Deferred(TableDeferral),
    AutomaticIncompleteCells,
    AutomaticIndefinite(TableAutomaticInlineSizingIndefinite),
    CollapsedBorder(CollapsedBorderLoweringError),
    Error(TableInlineSizingError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TablePositioningGap {
    Absolute,
    Fixed,
    Sticky,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TablePositioningGapRecord {
    pub table: BoxId,
    pub part: BoxId,
    pub gap: TablePositioningGap,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableShadowLedger {
    pub collapsed_metrics: usize,
    pub assigned: usize,
    pub verified: usize,
    pub honored: usize,
    pub divergences: Vec<TableSizingDivergence>,
    pub skipped: Vec<(BoxId, TableShadowSkip)>,
    pub positioning_gaps: Vec<TablePositioningGapRecord>,
    pub block: TableBlockLedger,
    per_table: HashMap<BoxId, Box<TableShadowLedger>>,
    aggregate: bool,
    unkeyed: Option<Box<TableShadowLedger>>,
}

impl TableShadowLedger {
    pub fn is_silent(&self) -> bool {
        self.divergences.is_empty()
    }

    pub fn merge(&mut self, other: Self) {
        self.merge_deferred(other);
        self.materialize_summary();
    }

    pub(crate) fn merge_deferred(&mut self, mut other: Self) {
        self.begin_aggregate();
        if other.aggregate {
            if let Some(unkeyed) = other.unkeyed.take() {
                self.merge_unkeyed(*unkeyed);
            }
            self.per_table.extend(other.per_table);
        } else if other.has_summary() {
            self.merge_unkeyed(other);
        }
    }

    fn begin_aggregate(&mut self) {
        if !self.aggregate {
            if self.has_summary() {
                let standalone = std::mem::take(self);
                self.unkeyed = Some(Box::new(standalone));
            }
            self.aggregate = true;
        }
    }

    fn merge_unkeyed(&mut self, other: Self) {
        if let Some(unkeyed) = &mut self.unkeyed {
            unkeyed.merge_summary(&other);
        } else {
            self.unkeyed = Some(Box::new(other));
        }
    }

    fn has_summary(&self) -> bool {
        self.collapsed_metrics != 0
            || self.assigned != 0
            || self.verified != 0
            || self.honored != 0
            || !self.divergences.is_empty()
            || !self.skipped.is_empty()
            || !self.positioning_gaps.is_empty()
            || self.block != TableBlockLedger::default()
    }

    pub(crate) fn remap_box_ids(&mut self, mut id_of: impl FnMut(BoxId) -> BoxId) {
        if !self.aggregate {
            self.remap_summary_box_ids(&mut id_of);
            return;
        }
        if let Some(unkeyed) = &mut self.unkeyed {
            unkeyed.remap_summary_box_ids(&mut id_of);
        }
        self.per_table = std::mem::take(&mut self.per_table)
            .into_iter()
            .map(|(table, mut entry)| {
                entry.remap_summary_box_ids(&mut id_of);
                (id_of(table), entry)
            })
            .collect();
        self.materialize_summary();
    }

    fn remap_summary_box_ids(&mut self, id_of: &mut dyn FnMut(BoxId) -> BoxId) {
        for divergence in &mut self.divergences {
            divergence.table = id_of(divergence.table);
        }
        for (table, _) in &mut self.skipped {
            *table = id_of(*table);
        }
        for gap in &mut self.positioning_gaps {
            gap.table = id_of(gap.table);
            gap.part = id_of(gap.part);
        }
        self.block.remap_box_ids(id_of);
    }

    pub(crate) fn record_table(&mut self, table: BoxId, entry: Self) {
        self.begin_aggregate();
        self.per_table.insert(table, Box::new(entry));
    }

    pub(crate) fn take_table(&mut self, table: BoxId) -> Self {
        self.per_table
            .remove(&table)
            .map(|entry| *entry)
            .unwrap_or_default()
    }

    pub(crate) fn can_replace_subtree<Id>(
        &self,
        fresh: &Self,
        boxes: &buckram::CssBoxTree<Id>,
        fresh_boxes: &buckram::CssBoxTree<Id>,
        root: BoxId,
        fresh_root: BoxId,
    ) -> bool
    where
        Id: Copy + Eq + Hash,
    {
        self.per_table
            .keys()
            .any(|table| table_is_descendant_of(boxes, *table, root))
            && fresh
                .per_table
                .keys()
                .any(|table| table_is_descendant_of(fresh_boxes, *table, fresh_root))
    }

    pub(crate) fn replace_subtree_from<Id>(
        &mut self,
        fresh: &Self,
        boxes: &buckram::CssBoxTree<Id>,
        fresh_boxes: &buckram::CssBoxTree<Id>,
        root: BoxId,
        fresh_root: BoxId,
    ) where
        Id: Copy + Eq + Hash,
    {
        self.per_table
            .retain(|table, _| !table_is_descendant_of(boxes, *table, root));
        self.per_table.extend(
            fresh
                .per_table
                .iter()
                .filter(|(table, _)| table_is_descendant_of(fresh_boxes, **table, fresh_root))
                .map(|(table, entry)| (*table, entry.clone())),
        );
        self.materialize_summary();
    }

    pub(crate) fn skip(&mut self, table: BoxId, reason: TableShadowSkip) {
        self.skipped.push((table, reason));
    }

    fn merge_summary(&mut self, other: &Self) {
        #[cfg(test)]
        SUMMARY_FOLDS.with(|folds| folds.set(folds.get() + 1));
        self.collapsed_metrics += other.collapsed_metrics;
        self.assigned += other.assigned;
        self.verified += other.verified;
        self.honored += other.honored;
        self.divergences.extend(other.divergences.iter().copied());
        self.skipped.extend(other.skipped.iter().cloned());
        self.positioning_gaps
            .extend(other.positioning_gaps.iter().copied());
        self.block.merge(other.block.clone());
    }

    pub(crate) fn materialize_summary(&mut self) {
        if !self.aggregate {
            return;
        }
        let mut summary = Self::default();
        if let Some(unkeyed) = &self.unkeyed {
            summary.merge_summary(unkeyed);
        }
        let mut tables = self.per_table.keys().copied().collect::<Vec<_>>();
        tables.sort_unstable();
        for table in tables {
            let entry = &self.per_table[&table];
            summary.merge_summary(entry);
        }
        self.collapsed_metrics = summary.collapsed_metrics;
        self.assigned = summary.assigned;
        self.verified = summary.verified;
        self.honored = summary.honored;
        self.divergences = summary.divergences;
        self.skipped = summary.skipped;
        self.positioning_gaps = summary.positioning_gaps;
        self.block = summary.block;
    }

    fn deferrals(&self) -> impl Iterator<Item = (BoxId, TableDeferral)> + '_ {
        self.skipped.iter().filter_map(|(table, skip)| match skip {
            TableShadowSkip::Deferred(deferral) => Some((*table, *deferral)),
            _ => None,
        })
    }

    pub fn deferral_count(&self, deferral: TableDeferral) -> usize {
        self.deferrals().filter(|(_, one)| *one == deferral).count()
    }
}

fn table_is_descendant_of<Id>(boxes: &buckram::CssBoxTree<Id>, table: BoxId, root: BoxId) -> bool
where
    Id: Copy + Eq + Hash,
{
    let mut current = Some(table);
    while let Some(box_id) = current {
        if box_id == root {
            return true;
        }
        current = boxes[box_id].parent();
    }
    false
}

#[cfg(test)]
mod ledger_tests {
    use super::*;
    use crate::table_block::{TableBlockDivergence, TableBlockQuantity, TableBlockSkip};
    use buckram::{
        BoxOrigin, ContainingBlock, CssBox, CssBoxTree, DisplayRole, FlowAxes, PositioningScheme,
    };

    fn push_box(boxes: &mut CssBoxTree<usize>, node: usize, parent: Option<BoxId>) -> BoxId {
        boxes.push(
            CssBox::new(
                BoxOrigin::Element(node),
                DisplayRole::BLOCK_FLOW,
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Static,
                false,
                None,
                ContainingBlock::Initial,
            ),
            parent,
            true,
        )
    }

    fn detailed_entry(table: BoxId, column: usize) -> TableShadowLedger {
        TableShadowLedger {
            collapsed_metrics: 1,
            assigned: 1,
            verified: 1,
            honored: 0,
            divergences: vec![TableSizingDivergence {
                table,
                quantity: TableSizingQuantity::ColumnSize(column),
                buckram: column as f32,
                livery: column as f32 + 2.0,
            }],
            skipped: vec![(table, TableShadowSkip::AutomaticIncompleteCells)],
            positioning_gaps: vec![TablePositioningGapRecord {
                table,
                part: table,
                gap: TablePositioningGap::Absolute,
            }],
            block: TableBlockLedger {
                laid_out: 1,
                relaid_out: 1,
                verified: 1,
                agreed: 0,
                divergences: vec![TableBlockDivergence {
                    table,
                    cell: table,
                    quantity: TableBlockQuantity::CellBlockSize,
                    buckram: 10.0,
                    livery: 12.0,
                }],
                skipped: vec![(table, TableBlockSkip::IncompleteCells)],
            },
            ..Default::default()
        }
    }

    #[test]
    fn public_merge_publishes_and_empty_sources_clear_old_details() {
        let mut boxes = CssBoxTree::default();
        let table = push_box(&mut boxes, 1, None);
        let mut first = TableShadowLedger::default();
        first.record_table(table, detailed_entry(table, 0));
        first.materialize_summary();
        let mut merged = TableShadowLedger::default();
        merged.merge(first);
        assert_eq!(merged.assigned, 1);
        assert_eq!(merged.divergences.len(), 1);
        merged.take_table(table);
        merged.materialize_summary();
        assert_eq!(merged.assigned, 0);
        assert!(merged.divergences.is_empty());
        assert_eq!(merged.block, TableBlockLedger::default());
        let mut fresh = TableShadowLedger::default();
        fresh.merge(merged);
        assert_eq!(fresh.assigned, 0);
        assert!(fresh.divergences.is_empty());
    }

    #[test]
    fn standalone_contribution_survives_first_keyed_record() {
        let mut boxes = CssBoxTree::default();
        let table = push_box(&mut boxes, 1, None);
        let mut ledger = TableShadowLedger {
            assigned: 3,
            ..Default::default()
        };
        ledger.record_table(table, detailed_entry(table, 0));
        ledger.materialize_summary();
        assert_eq!(ledger.assigned, 4);
        ledger.take_table(table);
        ledger.materialize_summary();
        assert_eq!(ledger.assigned, 3);
        assert!(ledger.divergences.is_empty());
    }

    #[test]
    fn detailed_table_records_fold_once_after_many_takes_and_merges() {
        let mut boxes = CssBoxTree::default();
        let root = push_box(&mut boxes, 0, None);
        let tables = (1..=256)
            .map(|node| push_box(&mut boxes, node, Some(root)))
            .collect::<Vec<_>>();
        let mut ledger = TableShadowLedger::default();
        let mut second = TableShadowLedger::default();
        SUMMARY_FOLDS.with(|folds| folds.set(0));
        for (column, table) in tables.iter().copied().enumerate() {
            let target = if column < 128 {
                &mut ledger
            } else {
                &mut second
            };
            target.record_table(table, detailed_entry(table, column));
        }
        ledger.merge_deferred(second);
        for table in &tables {
            let entry = ledger.take_table(*table);
            ledger.record_table(*table, entry);
        }
        SUMMARY_FOLDS.with(|folds| assert_eq!(folds.get(), 0));

        ledger.materialize_summary();
        SUMMARY_FOLDS.with(|folds| assert_eq!(folds.get(), tables.len()));
        assert_eq!(ledger.assigned, tables.len());
        assert_eq!(ledger.block.laid_out, tables.len());
        assert_eq!(ledger.divergences.len(), tables.len());
        assert_eq!(ledger.block.divergences.len(), tables.len());
        assert_eq!(
            ledger
                .divergences
                .iter()
                .map(|one| one.table)
                .collect::<Vec<_>>(),
            tables,
        );
        assert_eq!(
            ledger
                .block
                .skipped
                .iter()
                .map(|(table, _)| *table)
                .collect::<Vec<_>>(),
            tables,
        );
    }

    #[test]
    fn replacing_and_removing_tables_matches_a_fresh_receipt() {
        let mut boxes = CssBoxTree::default();
        let root = push_box(&mut boxes, 0, None);
        let removed = push_box(&mut boxes, 1, Some(root));
        let replaced = push_box(&mut boxes, 2, Some(root));
        let other_root = push_box(&mut boxes, 3, None);
        let untouched = push_box(&mut boxes, 4, Some(other_root));
        let remapped = push_box(&mut boxes, 5, Some(other_root));

        let mut old = TableShadowLedger::default();
        for (index, table) in [removed, replaced, untouched].into_iter().enumerate() {
            old.record_table(table, detailed_entry(table, index));
        }
        let mut unkeyed = TableShadowLedger::default();
        unkeyed.assigned = 2;
        unkeyed.block.laid_out = 2;
        old.merge(unkeyed.clone());
        old.materialize_summary();

        let mut fresh_subtree = TableShadowLedger::default();
        fresh_subtree.record_table(replaced, detailed_entry(replaced, 20));
        old.replace_subtree_from(&fresh_subtree, &boxes, &boxes, root, root);

        let mut expected = TableShadowLedger::default();
        expected.record_table(replaced, detailed_entry(replaced, 20));
        expected.record_table(untouched, detailed_entry(untouched, 2));
        expected.merge(unkeyed);
        expected.materialize_summary();
        assert_eq!(old, expected);
        assert!(!old.per_table.contains_key(&removed));
        assert_eq!(old.assigned, 4);

        old.remap_box_ids(|id| if id == untouched { remapped } else { id });
        assert!(old.per_table.contains_key(&remapped));
        assert!(!old.per_table.contains_key(&untouched));
        assert_eq!(old.divergences[1].table, remapped);
        assert_eq!(old.block.divergences[1].cell, remapped);
    }

    #[test]
    fn merged_standalone_receipts_survive_later_table_publication() {
        let mut boxes = CssBoxTree::default();
        let table = push_box(&mut boxes, 0, None);
        let mut ledger = TableShadowLedger::default();
        ledger.assigned = 1;
        ledger.block.laid_out = 1;
        let mut additional = TableShadowLedger::default();
        additional.assigned = 2;
        additional.block.laid_out = 2;
        ledger.merge(additional);
        ledger.record_table(table, detailed_entry(table, 0));
        ledger.materialize_summary();
        assert_eq!(ledger.assigned, 4);
        assert_eq!(ledger.block.laid_out, 4);
    }
}

const FRAGMENT_TOLERANCE: f32 = 1.0;

pub(crate) const LIVE_ROOT_FONT_SIZE: f32 = 16.0;

pub struct PendingTable<Id> {
    pub table: BoxId,
    pub node: Option<Id>,
    pub table_style: ComputedValues,
    pub table_node: AlgorithmNodeId,
    pub wrapper: Option<AlgorithmNodeId>,
    pub captions: Vec<(AlgorithmNodeId, f32)>,
    pub grid: TableGrid,
    pub collapsed_borders: Option<ResolvedTableBorderGrid<ComputedColor>>,
    pub collapsed_border_metrics: Option<CollapsedBorderMetrics>,
    pub cell_nodes: Vec<Option<AlgorithmNodeId>>,
    pub out_of_flow_parts: Vec<DetachedTablePart>,
    pub font_size: f32,
    pub containing_width: Option<f32>,
    pub containing_height: Option<f32>,
    pub assigned: Option<TableInlineSizingResult>,
    pub block: Option<TableBlockLayout>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DetachedTablePart {
    pub box_id: BoxId,
    pub node: AlgorithmNodeId,
}

#[expect(clippy::too_many_arguments, reason = "one call site per route")]
pub(crate) fn buckram_table_columns<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    grid: &TableGrid,
    table: BoxId,
    computed: &ComputedValues,
    collapsed_border_metrics: Option<&CollapsedBorderMetrics>,
    font_size: f32,
    containing_width: Option<f32>,
    caption_min: Option<f32>,
    cell_border_box_intrinsics: &[Option<IntrinsicSizes>],
    ledger: &mut TableShadowLedger,
) -> Option<TableInlineSizingResult>
where
    Id: Copy + Eq + Hash,
{
    if computed.border_collapse == BorderCollapse::Collapse && collapsed_border_metrics.is_none() {
        return None;
    }

    if computed.table_layout == CssTableLayout::Fixed {
        let input = match fixed_input(
            boxes,
            styles,
            grid,
            computed,
            collapsed_border_metrics,
            font_size,
            containing_width,
            caption_min,
        ) {
            Ok(input) => input,
            Err(error) => {
                ledger.skip(table, classify(error));
                return None;
            },
        };
        match size_fixed_table_inline(&input) {
            Ok(TableFixedInlineSizingOutcome::Fixed(result)) => {
                ledger.assigned += 1;
                return Some(result);
            },
            Ok(TableFixedInlineSizingOutcome::Automatic(_)) => {},
            Err(error) => {
                ledger.skip(table, classify(error));
                return None;
            },
        }
    }
    automatic_columns(
        boxes,
        styles,
        grid,
        table,
        computed,
        collapsed_border_metrics,
        font_size,
        containing_width,
        caption_min,
        cell_border_box_intrinsics,
        ledger,
    )
}

#[expect(clippy::too_many_arguments, reason = "one call site")]
fn automatic_columns<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    grid: &TableGrid,
    table: BoxId,
    computed: &ComputedValues,
    collapsed_border_metrics: Option<&CollapsedBorderMetrics>,
    font_size: f32,
    containing_width: Option<f32>,
    caption_min: Option<f32>,
    cell_border_box_intrinsics: &[Option<IntrinsicSizes>],
    ledger: &mut TableShadowLedger,
) -> Option<TableInlineSizingResult>
where
    Id: Copy + Eq + Hash,
{
    let sizing = match sizing_input(
        boxes,
        styles,
        grid,
        computed,
        collapsed_border_metrics,
        font_size,
        containing_width,
        caption_min,
    ) {
        Ok(sizing) => sizing,
        Err(error) => {
            ledger.skip(table, classify(error));
            return None;
        },
    };
    let (columns, column_groups) = automatic_table_track_inputs(grid, |source| {
        boxes
            .origin_node(source)
            .and_then(|node| styles.get(node))
            .map_or_else(Default::default, |style| {
                table_inline_constraints(style, font_size, LIVE_ROOT_FONT_SIZE)
            })
    });
    let cells = match lowered_cells(
        boxes,
        styles,
        grid,
        font_size,
        collapsed_border_metrics,
        |index, source, lowered| {
            let raw = cell_border_box_intrinsics
                .get(index)
                .copied()
                .flatten()
                .ok_or(TableInlineSizingError::InvalidResultSize)?;
            if lowered.offsets.needs_percentage_basis() {
                return Err(TableInlineSizingError::Deferral(
                    TableDeferral::PercentagePaddingPendingBasis,
                ));
            }
            let offsets = lowered
                .offsets
                .absolute_total()
                .ok_or(TableInlineSizingError::InvalidOffsets { box_id: source })?;
            IntrinsicSizes::new(
                (raw.min_content - offsets).max(0.0),
                (raw.max_content - offsets).max(0.0),
            )
            .ok_or(TableInlineSizingError::InvalidResultSize)
        },
    ) {
        Ok(cells) => cells,
        Err(TableInlineSizingError::InvalidResultSize) => {
            ledger.skip(table, TableShadowSkip::AutomaticIncompleteCells);
            return None;
        },
        Err(error) => {
            ledger.skip(table, classify(error));
            return None;
        },
    };

    let input = TableAutomaticColumnMeasureInput {
        sizing,
        columns,
        column_groups,
        cells,
    };
    let measures = match measure_automatic_columns(&input) {
        Ok(measures) => measures,
        Err(error) => {
            ledger.skip(table, classify(error));
            return None;
        },
    };
    match size_automatic_table_inline(&TableAutomaticInlineSizingInput {
        sizing: input.sizing,
        measures: &measures,
    }) {
        Ok(TableAutomaticInlineSizingOutcome::Sized(result)) => {
            ledger.assigned += 1;
            Some(result)
        },
        Ok(TableAutomaticInlineSizingOutcome::Indefinite(reason)) => {
            ledger.skip(table, TableShadowSkip::AutomaticIndefinite(reason));
            None
        },
        Err(error) => {
            ledger.skip(table, classify(error));
            None
        },
    }
}

pub(crate) fn verify_assigned_columns(
    table: BoxId,
    assigned: &[f32],
    live: &[Option<f32>],
    ledger: &mut TableShadowLedger,
) {
    if assigned.len() != live.len() {
        ledger.verified += 1;
        ledger.divergences.push(TableSizingDivergence {
            table,
            quantity: TableSizingQuantity::ColumnCount,
            buckram: assigned.len() as f32,
            livery: live.len() as f32,
        });
        return;
    }
    let mut comparable = 0usize;
    let mut honored = true;
    for (index, (one, other)) in assigned.iter().zip(live).enumerate() {
        let Some(other) = other else { continue };
        comparable += 1;
        if (one - other).abs() > FRAGMENT_TOLERANCE {
            honored = false;
            ledger.divergences.push(TableSizingDivergence {
                table,
                quantity: TableSizingQuantity::ColumnSize(index),
                buckram: *one,
                livery: *other,
            });
        }
    }
    if comparable == 0 {
        return;
    }
    ledger.verified += 1;
    if honored {
        ledger.honored += 1;
    }
}

fn classify(error: TableInlineSizingError) -> TableShadowSkip {
    match error {
        TableInlineSizingError::Deferral(deferral) => TableShadowSkip::Deferred(deferral),
        other => TableShadowSkip::Error(other),
    }
}

pub(crate) fn track_visibility<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    grid: &TableGrid,
) -> TableTrackVisibility
where
    Id: Copy + Eq + Hash,
{
    let collapsed = |source: BoxId| {
        boxes
            .origin_node(source)
            .and_then(|node| styles.get(node))
            .is_some_and(|computed| computed.visibility == Visibility::Collapse)
    };
    let mask = |tracks: &[buckram::TableTrack], groups: &[buckram::TableTrackGroup]| {
        let mut states = tracks
            .iter()
            .map(|track| match track.source.is_some_and(&collapsed) {
                true => TableTrackVisibilityState::Collapsed,
                false => TableTrackVisibilityState::Visible,
            })
            .collect::<Vec<_>>();
        for group in groups.iter().filter(|group| collapsed(group.source)) {
            for state in states.iter_mut().skip(group.start).take(group.span) {
                *state = TableTrackVisibilityState::Collapsed;
            }
        }
        states
    };
    TableTrackVisibility {
        rows: mask(&grid.rows, &grid.row_groups),
        columns: mask(&grid.columns, &grid.column_groups),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "the shared lowering both algorithms call; every argument is a               distinct CSS input rather than a group with a name"
)]
fn sizing_input<'a, Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    grid: &'a TableGrid,
    computed: &ComputedValues,
    collapsed_border_metrics: Option<&CollapsedBorderMetrics>,
    font_size: f32,
    containing_width: Option<f32>,
    caption_min: Option<f32>,
) -> Result<buckram::TableInlineSizingInput<'a>, TableInlineSizingError>
where
    Id: Copy + Eq + Hash,
{
    let axes = buckram::FlowAxes::HORIZONTAL_LTR;
    let root_font_size = LIVE_ROOT_FONT_SIZE;
    let border_metrics = match computed.border_collapse {
        BorderCollapse::Collapse => {
            let metrics = collapsed_border_metrics
                .expect("the caller rejects a collapsed table whose winner lowering failed");
            TableInlineBorderMetrics::Collapsed(collapsed_table_inline_metrics(
                computed,
                axes,
                font_size,
                root_font_size,
                metrics,
            )?)
        },
        BorderCollapse::Separate => {
            let spacing = computed.border_spacing.horizontal;
            TableInlineBorderMetrics::Separated(TableSeparatedBorderMetrics {
                table_offsets: table_cell_inline_style(computed, axes, font_size, root_font_size)?
                    .offsets,
                inline_spacing: spacing.unit.to_px(spacing.value, font_size, root_font_size),
            })
        },
    };

    let caption_min = if grid.captions.is_empty() {
        CaptionMinContribution::NoCaption
    } else {
        CaptionMinContribution::Measured(
            caption_min.expect("K4e supplies a caption minimum before Buckram table sizing"),
        )
    };

    Ok(buckram::TableInlineSizingInput {
        grid,
        available_inline_size: containing_width,
        table_constraints: table_inline_constraints(computed, font_size, root_font_size),
        border_metrics,
        caption_min,
        track_visibility: track_visibility(boxes, styles, grid),
    })
}

fn lowered_cells<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    grid: &TableGrid,
    font_size: f32,
    collapsed_border_metrics: Option<&CollapsedBorderMetrics>,
    mut content_for: impl FnMut(
        usize,
        BoxId,
        &buckram::TableCellInlineStyle,
    ) -> Result<IntrinsicSizes, TableInlineSizingError>,
) -> Result<Vec<TableCellInlineMeasure>, TableInlineSizingError>
where
    Id: Copy + Eq + Hash,
{
    let axes = buckram::FlowAxes::HORIZONTAL_LTR;
    let mut cells = Vec::with_capacity(grid.cells.len());
    for (index, cell) in grid.cells.iter().enumerate() {
        let style = match boxes[cell.source].origin {
            BoxOrigin::Anonymous { .. } => ComputedValues::default(),
            _ => boxes
                .origin_node(cell.source)
                .and_then(|node| styles.get(node))
                .cloned()
                .ok_or(TableInlineSizingError::InvalidOffsets {
                    box_id: cell.source,
                })?,
        };
        let lowered = match collapsed_border_metrics {
            Some(metrics) => collapsed_cell_inline_style(
                &style,
                axes,
                font_size,
                LIVE_ROOT_FONT_SIZE,
                metrics,
                cell.source,
            )?,
            None => table_cell_inline_style(&style, axes, font_size, LIVE_ROOT_FONT_SIZE)?,
        };
        cells.push(TableCellInlineMeasure {
            box_id: cell.source,
            content: content_for(index, cell.source, &lowered)?,
            preferred: lowered.constraints.preferred,
            minimum: lowered.constraints.minimum,
            maximum: lowered.constraints.maximum,
            box_sizing: lowered.constraints.box_sizing,
            offsets: lowered.offsets,
        });
    }
    Ok(cells)
}

#[expect(
    clippy::too_many_arguments,
    reason = "lowering takes the whole context"
)]
fn fixed_input<'a, Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    grid: &'a TableGrid,
    computed: &ComputedValues,
    collapsed_border_metrics: Option<&CollapsedBorderMetrics>,
    font_size: f32,
    containing_width: Option<f32>,
    caption_min: Option<f32>,
) -> Result<TableFixedInlineSizingInput<'a>, TableInlineSizingError>
where
    Id: Copy + Eq + Hash,
{
    let root_font_size = LIVE_ROOT_FONT_SIZE;
    let sizing = sizing_input(
        boxes,
        styles,
        grid,
        computed,
        collapsed_border_metrics,
        font_size,
        containing_width,
        caption_min,
    )?;
    let style_of = |source: BoxId| {
        boxes
            .origin_node(source)
            .and_then(|node| styles.get(node))
            .cloned()
    };
    let (columns, column_groups) = fixed_table_track_inputs(grid, |source| {
        style_of(source).map_or_else(Default::default, |style| {
            table_inline_constraints(&style, font_size, root_font_size)
        })
    });
    let cells = lowered_cells(
        boxes,
        styles,
        grid,
        font_size,
        collapsed_border_metrics,
        |_, _, _| IntrinsicSizes::new(0.0, 0.0).ok_or(TableInlineSizingError::InvalidResultSize),
    )?;

    Ok(TableFixedInlineSizingInput {
        sizing,
        columns,
        column_groups,
        cells,
    })
}
