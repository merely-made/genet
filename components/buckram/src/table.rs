use std::{collections::HashMap, hash::Hash};

use crate::{BoxId, CssBoxTree, InternalTableRole};

mod border_geometry;
mod borders;
mod cells;
mod columns;
mod fragments;
mod pipeline;
mod rows;
#[cfg(test)]
mod sample;
mod styles;
#[cfg(test)]
mod tests;
mod tracks;

pub use border_geometry::{
    CollapsedBorderGeometry, CollapsedBorderGeometryError, CollapsedBorderPaintSegment,
    TableGridLines, resolve_collapsed_border_geometry,
};
pub use borders::{
    CellCollapsedBorderMetrics, CollapsedBorderInteropDeferral, CollapsedBorderMetricError,
    CollapsedBorderMetrics, CollapsedBorderProjection, CollapsedBorderSegmentMetric,
    CollapsedBorderSideMetrics, GridEdgeOrientation, ResolvedTableBorder, ResolvedTableBorderGrid,
    TableBorderCandidate, TableBorderCandidates, TableBorderDisposition, TableBorderError,
    TableBorderLedgerEntry, TableBorderOrderKey, TableBorderOrigin, TableBorderPrecedence,
    TableBorderResolutionError, TableBorderSide, TableBorderSides, TableBorderSource,
    TableBorderSources, TableBorderStyle, TableGridEdge, collect_table_border_candidates,
    compare_table_border_candidates, project_collapsed_border_metrics,
    resolve_table_border_candidates, resolve_table_borders,
};
pub use cells::{TableCellOutput, TableCellPlacement, TableCellRequest};
pub use columns::{TableColumns, size_table_columns};
pub use fragments::{TableFragment, TableFragmentRole, TableFragments};
pub use pipeline::{TableBlockLayout, layout_table_block};
pub use styles::{
    CollapsedTracks, TableAxisStyle, TableCellAlignment, TableCellStyle, TableStyles,
};
pub use tracks::{TableTrackSpan, TableTracks};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TableGrid {
    pub wrapper: Option<BoxId>,
    pub grid: BoxId,
    pub row_groups: Vec<TableTrackGroup>,
    pub column_groups: Vec<TableTrackGroup>,
    pub rows: Vec<TableTrack>,
    pub columns: Vec<TableTrack>,
    pub cells: Vec<TableCell>,
    pub captions: Vec<BoxId>,
    pub slots: Vec<TableSlot>,
    pub errors: Vec<TableGridError>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TableTrack {
    pub source: Option<BoxId>,
    pub index: usize,
    pub group: Option<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TableTrackGroup {
    pub source: BoxId,
    pub kind: TableTrackGroupKind,
    pub start: usize,
    pub span: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableTrackGroupKind {
    Header,
    Body,
    Footer,
    Column,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TableCell {
    pub source: BoxId,
    pub row: usize,
    pub row_span: usize,
    pub column: usize,
    pub column_span: usize,
    pub keeps_width: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TableSlot {
    pub row: usize,
    pub column: usize,
    pub cell: Option<usize>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableRowSpan {
    Count(usize),
    ToEndOfGroup,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TableCellInput {
    pub column_span: usize,
    pub row_span: TableRowSpan,
    pub keeps_width: bool,
}

impl Default for TableCellInput {
    fn default() -> Self {
        Self {
            column_span: 1,
            row_span: TableRowSpan::Count(1),
            keeps_width: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TableTrackInput {
    pub span: usize,
}

impl Default for TableTrackInput {
    fn default() -> Self {
        Self { span: 1 }
    }
}

type Inputs<T> = HashMap<BoxId, (T, usize)>;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TableGridInputs {
    cells: Inputs<TableCellInput>,
    columns: Inputs<TableTrackInput>,
    column_groups: Inputs<TableTrackInput>,
}

impl TableGridInputs {
    pub fn set_cell(&mut self, source: BoxId, input: TableCellInput) {
        set_input(&mut self.cells, source, input);
    }

    pub fn set_column(&mut self, source: BoxId, input: TableTrackInput) {
        set_input(&mut self.columns, source, input);
    }

    pub fn set_column_group(&mut self, source: BoxId, input: TableTrackInput) {
        set_input(&mut self.column_groups, source, input);
    }

    fn cell(&self, source: BoxId, errors: &mut Vec<TableGridError>) -> TableCellInput {
        lookup_input(&self.cells, source, errors)
    }

    fn column(&self, source: BoxId, errors: &mut Vec<TableGridError>) -> TableTrackInput {
        lookup_input(&self.columns, source, errors)
    }

    fn column_group(&self, source: BoxId, errors: &mut Vec<TableGridError>) -> TableTrackInput {
        lookup_input(&self.column_groups, source, errors)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TableGridError {
    NotAGrid {
        source: BoxId,
    },
    InvalidSpan {
        source: BoxId,
    },
    OverlappingCellInput {
        source: BoxId,
    },
    SlotOverlap {
        row: usize,
        column: usize,
        existing: usize,
        incoming: usize,
    },
}

#[derive(Clone, Copy)]
struct PendingCell {
    source: BoxId,
    row: usize,
    group: usize,
}

impl TableGrid {
    pub fn from_box_tree<Id>(boxes: &CssBoxTree<Id>, grid: BoxId, inputs: &TableGridInputs) -> Self
    where
        Id: Copy + Eq + Hash,
    {
        let mut table = Self {
            wrapper: boxes[grid].parent().filter(|parent| {
                boxes[*parent].display.internal_table == Some(InternalTableRole::Wrapper)
            }),
            grid,
            row_groups: Vec::new(),
            column_groups: Vec::new(),
            rows: Vec::new(),
            columns: Vec::new(),
            cells: Vec::new(),
            captions: Vec::new(),
            slots: Vec::new(),
            errors: Vec::new(),
        };

        if boxes[grid].display.internal_table != Some(InternalTableRole::Grid) {
            table.errors.push(TableGridError::NotAGrid { source: grid });
            return table;
        }

        if let Some(wrapper) = table.wrapper {
            table
                .captions
                .extend(boxes[wrapper].children().iter().copied().filter(|child| {
                    boxes[*child].display.internal_table == Some(InternalTableRole::Caption)
                }));
        }

        let mut header = None;
        let mut bodies = Vec::new();
        let mut footer = None;
        for child in boxes[grid].children().iter().copied() {
            match boxes[child].display.internal_table {
                Some(InternalTableRole::Caption) => table.captions.push(child),
                Some(InternalTableRole::ColumnGroup) => {
                    table.add_column_group(boxes, child, inputs);
                },
                Some(InternalTableRole::Column) => {
                    let span = inputs.column(child, &mut table.errors).span;
                    table.add_columns(child, None, span);
                },
                Some(
                    role @ (InternalTableRole::HeaderGroup
                    | InternalTableRole::RowGroup
                    | InternalTableRole::FooterGroup),
                ) => match role {
                    InternalTableRole::HeaderGroup if header.is_none() => header = Some(child),
                    InternalTableRole::FooterGroup if footer.is_none() => footer = Some(child),
                    _ => bodies.push(child),
                },
                _ => {},
            }
        }

        let mut pending = Vec::new();
        let groups = header
            .map(|group| (group, TableTrackGroupKind::Header))
            .into_iter()
            .chain(
                bodies
                    .into_iter()
                    .map(|group| (group, TableTrackGroupKind::Body)),
            )
            .chain(footer.map(|group| (group, TableTrackGroupKind::Footer)));
        for (group, kind) in groups {
            table.add_row_group(boxes, group, kind, &mut pending);
        }
        table.place_cells(inputs, pending);
        table
    }

    fn add_column_group<Id>(
        &mut self,
        boxes: &CssBoxTree<Id>,
        group: BoxId,
        inputs: &TableGridInputs,
    ) where
        Id: Copy + Eq + Hash,
    {
        let index = self.column_groups.len();
        let start = self.columns.len();
        let columns = boxes[group]
            .children()
            .iter()
            .copied()
            .filter(|child| boxes[*child].display.internal_table == Some(InternalTableRole::Column))
            .collect::<Vec<_>>();
        if columns.is_empty() {
            let span = inputs.column_group(group, &mut self.errors).span;
            self.add_columns(group, Some(index), span);
        } else {
            for column in columns {
                let span = inputs.column(column, &mut self.errors).span;
                self.add_columns(column, Some(index), span);
            }
        }
        self.column_groups.push(TableTrackGroup {
            source: group,
            kind: TableTrackGroupKind::Column,
            start,
            span: self.columns.len() - start,
        });
    }

    fn add_columns(&mut self, source: BoxId, group: Option<usize>, span: usize) {
        let span = self.valid_span(source, span);
        for _ in 0..span {
            let index = self.columns.len();
            self.columns.push(TableTrack {
                source: Some(source),
                index,
                group,
            });
        }
    }

    fn add_row_group<Id>(
        &mut self,
        boxes: &CssBoxTree<Id>,
        group: BoxId,
        kind: TableTrackGroupKind,
        pending: &mut Vec<PendingCell>,
    ) where
        Id: Copy + Eq + Hash,
    {
        let group_index = self.row_groups.len();
        let start = self.rows.len();
        let rows =
            boxes[group].children().iter().copied().filter(|child| {
                boxes[*child].display.internal_table == Some(InternalTableRole::Row)
            });
        for row in rows {
            let index = self.rows.len();
            self.rows.push(TableTrack {
                source: Some(row),
                index,
                group: Some(group_index),
            });
            pending.extend(
                boxes[row]
                    .children()
                    .iter()
                    .copied()
                    .filter(|child| {
                        boxes[*child].display.internal_table == Some(InternalTableRole::Cell)
                    })
                    .map(|source| PendingCell {
                        source,
                        row: index,
                        group: group_index,
                    }),
            );
        }
        self.row_groups.push(TableTrackGroup {
            source: group,
            kind,
            start,
            span: self.rows.len() - start,
        });
    }

    fn place_cells(&mut self, inputs: &TableGridInputs, pending: Vec<PendingCell>) {
        let mut occupancy = vec![vec![None; self.columns.len()]; self.rows.len()];
        let (mut current_row, mut column) = (0, 0);
        for pending in pending {
            let input = inputs.cell(pending.source, &mut self.errors);
            let row_span = match input.row_span {
                TableRowSpan::Count(span) => self.valid_span(pending.source, span),
                TableRowSpan::ToEndOfGroup => self.row_groups[pending.group]
                    .start
                    .saturating_add(self.row_groups[pending.group].span)
                    .saturating_sub(pending.row)
                    .max(1),
            };
            let group_end =
                self.row_groups[pending.group].start + self.row_groups[pending.group].span;
            let row_span = row_span.min(group_end.saturating_sub(pending.row).max(1));
            let column_span = self.valid_span(pending.source, input.column_span);
            if pending.row != current_row {
                (current_row, column) = (pending.row, 0);
            }
            while matches!(occupancy[current_row].get(column), Some(Some(_))) {
                column += 1;
            }
            self.ensure_columns(&mut occupancy, column + column_span);

            let cell_index = self.cells.len();
            for (row, slots) in occupancy
                .iter_mut()
                .enumerate()
                .skip(pending.row)
                .take(row_span)
            {
                for (slot_column, slot) in
                    slots.iter_mut().enumerate().skip(column).take(column_span)
                {
                    if let Some(existing) = slot.replace(cell_index) {
                        self.errors.push(TableGridError::SlotOverlap {
                            row,
                            column: slot_column,
                            existing,
                            incoming: cell_index,
                        });
                    }
                }
            }
            self.cells.push(TableCell {
                source: pending.source,
                row: pending.row,
                row_span,
                column,
                column_span,
                keeps_width: input.keeps_width,
            });
            column += column_span;
        }

        self.slots = occupancy
            .into_iter()
            .enumerate()
            .flat_map(|(row, columns)| {
                columns
                    .into_iter()
                    .enumerate()
                    .map(move |(column, cell)| TableSlot { row, column, cell })
            })
            .collect();
    }

    fn ensure_columns(&mut self, occupancy: &mut [Vec<Option<usize>>], count: usize) {
        if count <= self.columns.len() {
            return;
        }
        for index in self.columns.len()..count {
            self.columns.push(TableTrack {
                source: None,
                index,
                group: None,
            });
        }
        for row in occupancy {
            row.resize(count, None);
        }
    }

    fn valid_span(&mut self, source: BoxId, span: usize) -> usize {
        if span == 0 {
            self.errors.push(TableGridError::InvalidSpan { source });
            1
        } else {
            span
        }
    }
}

fn set_input<T>(inputs: &mut Inputs<T>, source: BoxId, input: T) {
    inputs
        .entry(source)
        .and_modify(|(_, count)| *count += 1)
        .or_insert((input, 1));
}

fn lookup_input<T: Copy + Default>(
    inputs: &Inputs<T>,
    source: BoxId,
    errors: &mut Vec<TableGridError>,
) -> T {
    let Some((input, count)) = inputs.get(&source) else {
        return T::default();
    };
    if *count > 1 {
        errors.push(TableGridError::OverlappingCellInput { source });
    }
    *input
}
