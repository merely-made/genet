use crate::{BoxId, LogicalRect};

use super::{
    TableCellPlacement, TableColumns, TableGrid, TableTrackGroupKind, TableTrackSpan,
    rows::TableRows,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableFragmentRole {
    Grid,
    RowGroup(TableTrackGroupKind),
    Row,
    ColumnGroup,
    Column,
    Cell,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableFragment {
    pub box_id: BoxId,
    pub role: TableFragmentRole,
    pub rect: LogicalRect,
    pub parent: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CellFragment {
    fragment: usize,
    column: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableFragments {
    fragments: Vec<TableFragment>,
    cells: Vec<CellFragment>,
}

impl TableFragments {
    pub fn fragments(&self) -> &[TableFragment] {
        &self.fragments
    }

    pub fn grid(&self) -> Option<&TableFragment> {
        self.fragments.first()
    }

    pub fn cell(&self, index: usize) -> Option<&TableFragment> {
        self.cells
            .get(index)
            .and_then(|cell| self.fragments.get(cell.fragment))
    }

    pub fn cells_by_track(&self) -> Vec<Vec<usize>> {
        let parent = |at: usize| self.fragments[at].parent;
        let mut cells = vec![Vec::new(); self.fragments.len()];
        for cell in &self.cells {
            for first in [cell.column, parent(cell.fragment)] {
                let mut track = first;
                while let Some((at, around)) = track.and_then(|at| Some((at, parent(at)?))) {
                    cells[at].push(cell.fragment);
                    track = Some(around);
                }
            }
        }
        cells
    }

    pub fn len(&self) -> usize {
        self.fragments.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fragments.is_empty()
    }

    pub fn remap_box_ids(&mut self, mut id_of: impl FnMut(BoxId) -> BoxId) {
        for fragment in &mut self.fragments {
            fragment.box_id = id_of(fragment.box_id);
        }
    }

    pub fn with_role(&self, role: TableFragmentRole) -> impl Iterator<Item = &TableFragment> {
        self.fragments
            .iter()
            .filter(move |fragment| fragment.role == role)
    }

    pub fn apply_relative_offsets(
        &mut self,
        mut offset_of: impl FnMut(BoxId) -> (f32, f32),
    ) -> Vec<(BoxId, (f32, f32))> {
        let mut cumulative = vec![(0.0, 0.0); self.fragments.len()];
        for index in 0..self.fragments.len() {
            let parent_offset = self.fragments[index]
                .parent
                .and_then(|parent| cumulative.get(parent).copied())
                .unwrap_or((0.0, 0.0));
            let own_offset = offset_of(self.fragments[index].box_id);
            let offset = (
                parent_offset.0 + own_offset.0,
                parent_offset.1 + own_offset.1,
            );
            cumulative[index] = offset;
            let fragment = &mut self.fragments[index];
            fragment.rect.inline_start += offset.0;
            fragment.rect.block_start += offset.1;
        }

        self.fragments
            .iter()
            .zip(cumulative)
            .map(|(fragment, offset)| (fragment.box_id, offset))
            .collect()
    }
}

pub(super) fn table_fragments(
    grid: &TableGrid,
    columns: &TableColumns,
    rows: &TableRows,
    cells: &[TableCellPlacement],
) -> TableFragments {
    let mut fragments = Vec::new();
    let mut add = |box_id, role, rect, parent| {
        fragments.push(TableFragment {
            box_id,
            role,
            rect,
            parent,
        });
        fragments.len() - 1
    };
    let across = |columns: TableTrackSpan, rows: TableTrackSpan| LogicalRect {
        inline_start: columns.start,
        block_start: rows.start,
        inline_size: columns.size,
        block_size: rows.size,
    };
    let every_row = rows.tracks.whole();
    let whole = LogicalRect {
        inline_start: 0.0,
        block_start: 0.0,
        inline_size: columns.used_inline_size,
        block_size: rows.used_block_size,
    };
    let table = add(grid.grid, TableFragmentRole::Grid, whole, None);

    let mut row_parents = vec![table; grid.rows.len()];
    for (group, span) in grid.row_groups.iter().zip(&rows.groups) {
        let rect = across(columns.rows, *span);
        let role = TableFragmentRole::RowGroup(group.kind);
        let id = add(group.source, role, rect, Some(table));
        row_parents[group.start..group.start + group.span].fill(id);
    }
    let row_ids = grid
        .rows
        .iter()
        .zip(rows.tracks.iter())
        .zip(row_parents)
        .map(|((row, track), parent)| {
            let rect = across(columns.rows, track);
            row.source.map_or(parent, |source| {
                add(source, TableFragmentRole::Row, rect, Some(parent))
            })
        })
        .collect::<Vec<_>>();

    let group_ids = grid
        .column_groups
        .iter()
        .map(|group| {
            let rect = across(columns.tracks.span(group.start, group.span), every_row);
            add(
                group.source,
                TableFragmentRole::ColumnGroup,
                rect,
                Some(table),
            )
        })
        .collect::<Vec<_>>();
    let mut column_ids = vec![None; grid.columns.len()];
    for tracks in grid
        .columns
        .chunk_by(|left, right| left.source == right.source)
    {
        let first = &tracks[0];
        let group = first
            .group
            .map(|group| (grid.column_groups[group].source, group_ids[group]));
        let own = first
            .source
            .filter(|source| group.is_none_or(|(group, _)| group != *source))
            .map(|source| {
                let rect = across(columns.tracks.span(first.index, tracks.len()), every_row);
                let parent = group.map_or(table, |(_, id)| id);
                add(source, TableFragmentRole::Column, rect, Some(parent))
            });
        column_ids[first.index..first.index + tracks.len()].fill(own.or(group.map(|(_, id)| id)));
    }

    let cells = grid
        .cells
        .iter()
        .zip(cells)
        .map(|(cell, placed)| CellFragment {
            fragment: add(
                cell.source,
                TableFragmentRole::Cell,
                placed.rect,
                Some(row_ids[cell.row]),
            ),
            column: column_ids[cell.column],
        })
        .collect();

    TableFragments { fragments, cells }
}
