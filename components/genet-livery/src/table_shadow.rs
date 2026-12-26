use std::{collections::HashMap, hash::Hash};

#[cfg(test)]
thread_local! {
    static SUMMARY_FOLDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

use buckram::{
    AlgorithmNodeId, BoxId, CollapsedBorderMetrics, ResolvedTableBorderGrid, TableBlockLayout,
    TableColumns, TableGrid, TableStyles,
};
use livery::{ComputedValues, values::ComputedColor};

use crate::{table_block::TableBlockLedger, table_borders::CollapsedBorderLoweringError};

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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableShadowLedger {
    pub collapsed_metrics: usize,
    pub assigned: usize,
    pub verified: usize,
    pub honored: usize,
    pub divergences: Vec<TableSizingDivergence>,
    pub skipped: Vec<(BoxId, CollapsedBorderLoweringError)>,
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

    pub(crate) fn skip(&mut self, table: BoxId, reason: CollapsedBorderLoweringError) {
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
        self.block = summary.block;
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
mod tests;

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
    pub font_size: f32,
    pub containing_width: Option<f32>,
    pub containing_height: Option<f32>,
    pub styles: TableStyles,
    pub columns: Option<TableColumns>,
    pub block: Option<TableBlockLayout>,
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
