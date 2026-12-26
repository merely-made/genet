use super::*;
use crate::table_block::{TableBlockDivergence, TableBlockQuantity};
use buckram::{
    BoxOrigin, ContainingBlock, CssBox, CssBoxTree, DisplayRole, FlowAxes, PositioningScheme,
    TableBorderError,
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
        skipped: vec![(
            table,
            CollapsedBorderLoweringError::Candidates(TableBorderError::InvalidWidth {
                source: table,
            }),
        )],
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
    let unkeyed = counted(2);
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

fn counted(tables: usize) -> TableShadowLedger {
    let mut ledger = TableShadowLedger::default();
    (ledger.assigned, ledger.block.laid_out) = (tables, tables);
    ledger
}

#[test]
fn merged_standalone_receipts_survive_later_table_publication() {
    let mut boxes = CssBoxTree::default();
    let table = push_box(&mut boxes, 0, None);
    let mut ledger = counted(1);
    ledger.merge(counted(2));
    ledger.record_table(table, detailed_entry(table, 0));
    ledger.materialize_summary();
    assert_eq!(ledger.assigned, 4);
    assert_eq!(ledger.block.laid_out, 4);
}
