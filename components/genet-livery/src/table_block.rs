use std::hash::Hash;

use buckram::{
    AlgorithmKind, AlgorithmLayout, AlgorithmNodeId, AlgorithmTree, BoxId, TableBlockLayout,
    TableColumns, TableGrid,
};
use livery::values::Size;

use crate::{StylePlane, box_tree::GeneratedBoxTree};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableBlockQuantity {
    CellBlockStart,
    CellBlockSize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableBlockDivergence {
    pub table: BoxId,
    pub cell: BoxId,
    pub quantity: TableBlockQuantity,
    pub buckram: f32,
    pub livery: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableBlockLedger {
    pub laid_out: usize,
    pub relaid_out: usize,
    pub verified: usize,
    pub agreed: usize,
    pub divergences: Vec<TableBlockDivergence>,
}

impl TableBlockLedger {
    pub fn merge(&mut self, other: Self) {
        self.laid_out += other.laid_out;
        self.relaid_out += other.relaid_out;
        self.verified += other.verified;
        self.agreed += other.agreed;
        self.divergences.extend(other.divergences);
    }

    pub(crate) fn remap_box_ids(&mut self, mut id_of: impl FnMut(BoxId) -> BoxId) {
        for divergence in &mut self.divergences {
            divergence.table = id_of(divergence.table);
            divergence.cell = id_of(divergence.cell);
        }
    }
}

pub(crate) fn has_percentage_heights<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    cell: BoxId,
) -> bool
where
    Id: Copy + Eq + Hash,
{
    let mut stack = boxes[cell].children().to_vec();
    while let Some(box_id) = stack.pop() {
        if let Some(style) = styles.of_box(&boxes[box_id])
            && [style.height, style.min_height, style.max_height]
                .iter()
                .any(|size| match size {
                    Size::Value(value) => value.has_percentage(),
                    size => *size == Size::Stretch,
                })
        {
            return true;
        }
        stack.extend_from_slice(boxes[box_id].children());
    }
    false
}

pub(crate) fn commit_table_block<Context, Source>(
    tree: &mut AlgorithmTree<Context, Source>,
    table_node: AlgorithmNodeId,
    layout: &TableBlockLayout,
    columns: &TableColumns,
    cell_nodes: &[Option<AlgorithmNodeId>],
) {
    for (placement, node) in layout.cells.iter().zip(cell_nodes) {
        let Some(node) = *node else {
            continue;
        };
        tree.set_layout(
            node,
            AlgorithmLayout {
                x: placement.rect.inline_start,
                y: placement.rect.block_start,
                width: placement.rect.inline_size,
                height: placement.rect.block_size,
            },
        );
        if placement.content_offset.abs() > f32::EPSILON {
            for child in tree.children(node).to_vec() {
                let mut child_layout = tree.unrounded_layout(child);
                child_layout.y += placement.content_offset;
                tree.set_layout(child, child_layout);
            }
        }
    }
    tree.set_table_column_rows(table_node, layout);
    let position = tree.unrounded_layout(table_node);
    tree.set_layout(
        table_node,
        AlgorithmLayout {
            x: position.x,
            y: position.y,
            width: columns.used_inline_size,
            height: layout.used_block_size,
        },
    );
    tree.set_baselines(table_node, layout.baselines);
    tree.set_kind(table_node, AlgorithmKind::Table);
}

const FRAGMENT_TOLERANCE: f32 = 1.0;

pub(crate) fn verify_table_block(
    table: BoxId,
    grid: &TableGrid,
    layout: &TableBlockLayout,
    live_cell: impl Fn(BoxId) -> Option<(f32, f32)>,
    ledger: &mut TableBlockLedger,
) {
    let mut comparable = 0usize;
    let mut agreed = true;
    for (placement, cell) in layout.cells.iter().zip(&grid.cells) {
        let Some((block_start, block_size)) = live_cell(cell.source) else {
            continue;
        };
        comparable += 1;
        for (quantity, buckram, livery) in [
            (
                TableBlockQuantity::CellBlockStart,
                placement.rect.block_start,
                block_start,
            ),
            (
                TableBlockQuantity::CellBlockSize,
                placement.rect.block_size,
                block_size,
            ),
        ] {
            if (buckram - livery).abs() > FRAGMENT_TOLERANCE {
                agreed = false;
                ledger.divergences.push(TableBlockDivergence {
                    table,
                    cell: cell.source,
                    quantity,
                    buckram,
                    livery,
                });
            }
        }
    }
    if comparable == 0 {
        return;
    }
    ledger.verified += 1;
    if agreed {
        ledger.agreed += 1;
    }
}
