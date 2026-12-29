use std::{cmp::Ordering, collections::BTreeMap};

use crate::{BoxId, LogicalSides};

use super::TableGrid;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TableBorderOrigin {
    Cell,
    Row,
    RowGroup,
    Column,
    ColumnGroup,
    Table,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum GridEdgeOrientation {
    InlineRunning,
    BlockRunning,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct TableGridEdge {
    pub orientation: GridEdgeOrientation,
    pub line: usize,
    pub segment: usize,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TableBorderStyle {
    Hidden,
    Double,
    Solid,
    Dashed,
    Dotted,
    Ridge,
    Outset,
    Groove,
    Inset,
    None,
}

impl TableBorderStyle {
    pub fn suppresses(self) -> bool {
        self == Self::Hidden
    }

    pub fn draws_nothing(self) -> bool {
        matches!(self, Self::None | Self::Hidden)
    }

    pub fn collapsed_paint_style(self) -> Self {
        match self {
            Self::Inset => Self::Ridge,
            Self::Outset => Self::Groove,
            other => other,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct TableBorderOrderKey(pub u32);

#[derive(Clone, Debug, PartialEq)]
pub struct TableBorderCandidate<Color> {
    pub edge: TableGridEdge,
    pub source: BoxId,
    pub source_side: TableBorderSide,
    pub origin: TableBorderOrigin,
    pub style: TableBorderStyle,
    pub width: f32,
    pub color: Color,
    pub order: TableBorderOrderKey,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TableBorderSide {
    InlineStart,
    InlineEnd,
    BlockStart,
    BlockEnd,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableBorderSides<Color> {
    pub inline_start: (TableBorderStyle, f32, Color),
    pub inline_end: (TableBorderStyle, f32, Color),
    pub block_start: (TableBorderStyle, f32, Color),
    pub block_end: (TableBorderStyle, f32, Color),
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableBorderSource<Color> {
    pub source: BoxId,
    pub origin: TableBorderOrigin,
    pub sides: TableBorderSides<Color>,
    pub order: TableBorderOrderKey,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableBorderSources<Color> {
    pub table: TableBorderSource<Color>,
    pub row_groups: Vec<TableBorderSource<Color>>,
    pub rows: Vec<TableBorderSource<Color>>,
    pub column_groups: Vec<TableBorderSource<Color>>,
    pub columns: Vec<TableBorderSource<Color>>,
    pub cells: Vec<TableBorderSource<Color>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableBorderError {
    InvalidWidth {
        source: BoxId,
    },
    TrackOutOfRange {
        source: BoxId,
        start: usize,
        span: usize,
    },
    SourceShape {
        origin: TableBorderOrigin,
        expected: usize,
        actual: usize,
    },
    Resolution(TableBorderResolutionError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableBorderPrecedence {
    Hidden,
    None,
    Width,
    Style,
    Origin,
    Order,
    SourceIdentity,
    SourceSide,
    DuplicateIdentity,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableBorderDisposition {
    Winner,
    OmittedNone,
    Lost {
        winner: BoxId,
        at: TableBorderPrecedence,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableBorderLedgerEntry<Color> {
    pub candidate: TableBorderCandidate<Color>,
    pub disposition: TableBorderDisposition,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedTableBorder<Color> {
    pub edge: TableGridEdge,
    pub winner: Option<TableBorderCandidate<Color>>,
    pub suppressed_by_hidden: bool,
    pub ledger: Vec<TableBorderLedgerEntry<Color>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedTableBorderGrid<Color> {
    pub segments: Vec<ResolvedTableBorder<Color>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollapsedBorderSegmentMetric {
    pub edge: TableGridEdge,
    pub winner: Option<BoxId>,
    pub winner_side: Option<TableBorderSide>,
    pub winner_style: Option<TableBorderStyle>,
    pub used_width: f32,
    pub suppressed_by_hidden: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CollapsedBorderSideMetrics {
    pub segments: Vec<CollapsedBorderSegmentMetric>,
    pub projected_half_width: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CellCollapsedBorderMetrics {
    pub cell: BoxId,
    pub sides: LogicalSides<CollapsedBorderSideMetrics>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CollapsedBorderProjection {
    MaximumHalfPerCellSide,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CollapsedBorderInteropDeferral {
    FirefoxOrderDependentSpanningSide,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CollapsedBorderMetrics {
    pub cell_offsets: Vec<CellCollapsedBorderMetrics>,
    pub table_outer_segments: LogicalSides<Vec<CollapsedBorderSegmentMetric>>,
    pub table_outer: LogicalSides<f32>,
    pub projection: CollapsedBorderProjection,
    pub interop_deferral: Option<CollapsedBorderInteropDeferral>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CollapsedBorderMetricError {
    DuplicateSegment { edge: TableGridEdge },
    MissingSegment { edge: TableGridEdge },
    InvalidWinnerWidth { edge: TableGridEdge },
    SuppressionWithoutWinner { edge: TableGridEdge },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableBorderResolutionError {
    IndistinguishableCandidates {
        edge: TableGridEdge,
        source: BoxId,
        side: TableBorderSide,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableBorderCandidates<Color> {
    pub candidates: Vec<TableBorderCandidate<Color>>,
    pub inline_running_lines: usize,
    pub block_running_lines: usize,
}

impl<Color> TableBorderCandidates<Color> {
    pub fn at(&self, edge: TableGridEdge) -> impl Iterator<Item = &TableBorderCandidate<Color>> {
        self.candidates
            .iter()
            .filter(move |candidate| candidate.edge == edge)
    }

    pub fn len(&self) -> usize {
        self.candidates.len()
    }

    pub fn is_empty(&self) -> bool {
        self.candidates.is_empty()
    }

    pub fn resolve(&self) -> Result<ResolvedTableBorderGrid<Color>, TableBorderResolutionError>
    where
        Color: Clone + PartialEq,
    {
        resolve_table_border_candidates(self)
    }
}

pub fn compare_table_border_candidates<Color>(
    left: &TableBorderCandidate<Color>,
    right: &TableBorderCandidate<Color>,
) -> (Ordering, Option<TableBorderPrecedence>) {
    let compare_style = |style: TableBorderStyle| match style {
        TableBorderStyle::Hidden => 2u8,
        TableBorderStyle::None => 0,
        _ => 1,
    };
    let hidden = compare_style(left.style).cmp(&compare_style(right.style));
    if hidden != Ordering::Equal
        && (left.style == TableBorderStyle::Hidden || right.style == TableBorderStyle::Hidden)
    {
        return (hidden, Some(TableBorderPrecedence::Hidden));
    }
    if hidden != Ordering::Equal {
        return (hidden, Some(TableBorderPrecedence::None));
    }

    let width = left.width.total_cmp(&right.width);
    if width != Ordering::Equal {
        return (width, Some(TableBorderPrecedence::Width));
    }
    let style = right.style.cmp(&left.style);
    if style != Ordering::Equal {
        return (style, Some(TableBorderPrecedence::Style));
    }
    let origin = right.origin.cmp(&left.origin);
    if origin != Ordering::Equal {
        return (origin, Some(TableBorderPrecedence::Origin));
    }
    let order = right.order.cmp(&left.order);
    if order != Ordering::Equal {
        return (order, Some(TableBorderPrecedence::Order));
    }
    let source = right.source.cmp(&left.source);
    if source != Ordering::Equal {
        return (source, Some(TableBorderPrecedence::SourceIdentity));
    }
    let side = right.source_side.cmp(&left.source_side);
    if side != Ordering::Equal {
        return (side, Some(TableBorderPrecedence::SourceSide));
    }
    (Ordering::Equal, None)
}

pub fn resolve_table_border_candidates<Color>(
    candidates: &TableBorderCandidates<Color>,
) -> Result<ResolvedTableBorderGrid<Color>, TableBorderResolutionError>
where
    Color: Clone + PartialEq,
{
    let edges = EdgeIndex {
        rows: candidates.inline_running_lines.saturating_sub(1),
        columns: candidates.block_running_lines.saturating_sub(1),
    };
    let mut buckets = vec![Vec::new(); edges.len()];
    for candidate in &candidates.candidates {
        if let Some(index) = edges.index(candidate.edge) {
            buckets[index].push(candidate);
        }
    }
    let segments = edges
        .keys()
        .zip(buckets)
        .map(|(edge, bucket)| resolve_edge(edge, bucket.into_iter()))
        .collect::<Result<_, _>>()?;
    Ok(ResolvedTableBorderGrid { segments })
}

#[derive(Clone, Copy)]
struct EdgeIndex {
    rows: usize,
    columns: usize,
}

impl EdgeIndex {
    fn len(self) -> usize {
        (self.rows + 1) * self.columns + (self.columns + 1) * self.rows
    }

    fn index(self, edge: TableGridEdge) -> Option<usize> {
        let TableGridEdge {
            orientation,
            line,
            segment,
        } = edge;
        match orientation {
            GridEdgeOrientation::InlineRunning if line <= self.rows && segment < self.columns => {
                Some(line * self.columns + segment)
            },
            GridEdgeOrientation::BlockRunning if line <= self.columns && segment < self.rows => {
                Some((self.rows + 1) * self.columns + line * self.rows + segment)
            },
            _ => None,
        }
    }

    fn keys(self) -> impl Iterator<Item = TableGridEdge> {
        let lines = |orientation, count, length| {
            (0..count).flat_map(move |line| {
                (0..length).map(move |segment| TableGridEdge {
                    orientation,
                    line,
                    segment,
                })
            })
        };
        lines(
            GridEdgeOrientation::InlineRunning,
            self.rows + 1,
            self.columns,
        )
        .chain(lines(
            GridEdgeOrientation::BlockRunning,
            self.columns + 1,
            self.rows,
        ))
    }
}

pub fn resolve_table_borders<Color: Clone + PartialEq>(
    grid: &TableGrid,
    sources: TableBorderSources<Color>,
) -> Result<ResolvedTableBorderGrid<Color>, TableBorderError> {
    let edges = EdgeIndex {
        rows: grid.rows.len(),
        columns: grid.columns.len(),
    };
    let mut winners = vec![None; edges.len()];
    visit_table_borders(grid, sources, |candidate| {
        if candidate.style == TableBorderStyle::None {
            return Ok(());
        }
        let index = edges.index(candidate.edge).expect("a projected table edge");
        let winner = &mut winners[index];
        if let Some(current) = winner {
            match compare_table_border_candidates(&candidate, current).0 {
                Ordering::Less => return Ok(()),
                Ordering::Equal if candidate.color == current.color => return Ok(()),
                Ordering::Equal => {
                    return Err(TableBorderError::Resolution(
                        TableBorderResolutionError::IndistinguishableCandidates {
                            edge: candidate.edge,
                            source: candidate.source,
                            side: candidate.source_side,
                        },
                    ));
                },
                Ordering::Greater => {},
            }
        }
        *winner = Some(candidate);
        Ok(())
    })?;
    let segments = edges
        .keys()
        .zip(winners)
        .map(|(edge, winner)| ResolvedTableBorder {
            edge,
            suppressed_by_hidden: winner
                .as_ref()
                .is_some_and(|border| border.style.suppresses()),
            winner,
            ledger: Vec::new(),
        })
        .collect();
    Ok(ResolvedTableBorderGrid { segments })
}

pub fn project_collapsed_border_metrics<Color>(
    grid: &TableGrid,
    resolved: &ResolvedTableBorderGrid<Color>,
) -> Result<CollapsedBorderMetrics, CollapsedBorderMetricError> {
    let mut by_edge = BTreeMap::new();
    for segment in &resolved.segments {
        if by_edge.insert(segment.edge, segment).is_some() {
            return Err(CollapsedBorderMetricError::DuplicateSegment { edge: segment.edge });
        }
    }

    let mut cell_offsets = Vec::with_capacity(grid.cells.len());
    for cell in &grid.cells {
        let sides = LogicalSides {
            inline_start: collapsed_side_metrics(
                (cell.row..cell.row + cell.row_span).map(|segment| TableGridEdge {
                    orientation: GridEdgeOrientation::BlockRunning,
                    line: cell.column,
                    segment,
                }),
                &by_edge,
            )?,
            inline_end: collapsed_side_metrics(
                (cell.row..cell.row + cell.row_span).map(|segment| TableGridEdge {
                    orientation: GridEdgeOrientation::BlockRunning,
                    line: cell.column + cell.column_span,
                    segment,
                }),
                &by_edge,
            )?,
            block_start: collapsed_side_metrics(
                (cell.column..cell.column + cell.column_span).map(|segment| TableGridEdge {
                    orientation: GridEdgeOrientation::InlineRunning,
                    line: cell.row,
                    segment,
                }),
                &by_edge,
            )?,
            block_end: collapsed_side_metrics(
                (cell.column..cell.column + cell.column_span).map(|segment| TableGridEdge {
                    orientation: GridEdgeOrientation::InlineRunning,
                    line: cell.row + cell.row_span,
                    segment,
                }),
                &by_edge,
            )?,
        };
        cell_offsets.push(CellCollapsedBorderMetrics {
            cell: cell.source,
            sides,
        });
    }

    let outer_sides = LogicalSides {
        inline_start: collapsed_side_metrics(
            (0..grid.rows.len()).map(|segment| TableGridEdge {
                orientation: GridEdgeOrientation::BlockRunning,
                line: 0,
                segment,
            }),
            &by_edge,
        )?,
        inline_end: collapsed_side_metrics(
            (0..grid.rows.len()).map(|segment| TableGridEdge {
                orientation: GridEdgeOrientation::BlockRunning,
                line: grid.columns.len(),
                segment,
            }),
            &by_edge,
        )?,
        block_start: collapsed_side_metrics(
            (0..grid.columns.len()).map(|segment| TableGridEdge {
                orientation: GridEdgeOrientation::InlineRunning,
                line: 0,
                segment,
            }),
            &by_edge,
        )?,
        block_end: collapsed_side_metrics(
            (0..grid.columns.len()).map(|segment| TableGridEdge {
                orientation: GridEdgeOrientation::InlineRunning,
                line: grid.rows.len(),
                segment,
            }),
            &by_edge,
        )?,
    };
    let table_outer = LogicalSides {
        inline_start: outer_sides.inline_start.projected_half_width,
        inline_end: outer_sides.inline_end.projected_half_width,
        block_start: outer_sides.block_start.projected_half_width,
        block_end: outer_sides.block_end.projected_half_width,
    };
    let table_outer_segments = LogicalSides {
        inline_start: outer_sides.inline_start.segments,
        inline_end: outer_sides.inline_end.segments,
        block_start: outer_sides.block_start.segments,
        block_end: outer_sides.block_end.segments,
    };
    Ok(CollapsedBorderMetrics {
        cell_offsets,
        table_outer_segments,
        table_outer,
        projection: CollapsedBorderProjection::MaximumHalfPerCellSide,
        interop_deferral: Some(CollapsedBorderInteropDeferral::FirefoxOrderDependentSpanningSide),
    })
}

fn collapsed_side_metrics<Color>(
    edges: impl Iterator<Item = TableGridEdge>,
    resolved: &BTreeMap<TableGridEdge, &ResolvedTableBorder<Color>>,
) -> Result<CollapsedBorderSideMetrics, CollapsedBorderMetricError> {
    let mut segments = Vec::new();
    for edge in edges {
        let resolved = resolved
            .get(&edge)
            .copied()
            .ok_or(CollapsedBorderMetricError::MissingSegment { edge })?;
        let metric = match resolved.winner.as_ref() {
            Some(winner) => {
                if !winner.width.is_finite() || winner.width < 0.0 {
                    return Err(CollapsedBorderMetricError::InvalidWinnerWidth { edge });
                }
                let suppressed_by_hidden =
                    resolved.suppressed_by_hidden || winner.style.suppresses();
                CollapsedBorderSegmentMetric {
                    edge,
                    winner: Some(winner.source),
                    winner_side: Some(winner.source_side),
                    winner_style: Some(winner.style),
                    used_width: if suppressed_by_hidden {
                        0.0
                    } else {
                        winner.width
                    },
                    suppressed_by_hidden,
                }
            },
            None if resolved.suppressed_by_hidden => {
                return Err(CollapsedBorderMetricError::SuppressionWithoutWinner { edge });
            },
            None => CollapsedBorderSegmentMetric {
                edge,
                winner: None,
                winner_side: None,
                winner_style: None,
                used_width: 0.0,
                suppressed_by_hidden: false,
            },
        };
        segments.push(metric);
    }
    let projected_half_width = segments
        .iter()
        .map(|segment| segment.used_width)
        .fold(0.0, f32::max)
        / 2.0;
    Ok(CollapsedBorderSideMetrics {
        segments,
        projected_half_width,
    })
}

fn resolve_edge<'a, Color>(
    edge: TableGridEdge,
    candidates: impl Iterator<Item = &'a TableBorderCandidate<Color>>,
) -> Result<ResolvedTableBorder<Color>, TableBorderResolutionError>
where
    Color: Clone + PartialEq + 'a,
{
    let candidates = candidates.collect::<Vec<_>>();
    let Some(_) = candidates.first() else {
        return Ok(ResolvedTableBorder {
            edge,
            winner: None,
            suppressed_by_hidden: false,
            ledger: Vec::new(),
        });
    };

    let mut winner_index = 0;
    for (index, candidate) in candidates.iter().enumerate().skip(1) {
        let winner = candidates[winner_index];
        let (ordering, _) = compare_table_border_candidates(candidate, winner);
        match ordering {
            Ordering::Greater => winner_index = index,
            Ordering::Less => {},
            Ordering::Equal if candidate.color != winner.color => {
                return Err(TableBorderResolutionError::IndistinguishableCandidates {
                    edge,
                    source: candidate.source,
                    side: candidate.source_side,
                });
            },
            Ordering::Equal => {},
        }
    }

    let all_none = candidates
        .iter()
        .all(|candidate| candidate.style == TableBorderStyle::None);
    let winner = candidates[winner_index];
    let ledger = candidates
        .iter()
        .enumerate()
        .map(|(index, candidate)| {
            let disposition = if all_none {
                TableBorderDisposition::OmittedNone
            } else if index == winner_index {
                TableBorderDisposition::Winner
            } else {
                let (ordering, at) = compare_table_border_candidates(candidate, winner);
                match ordering {
                    Ordering::Equal => TableBorderDisposition::Lost {
                        winner: winner.source,
                        at: TableBorderPrecedence::DuplicateIdentity,
                    },
                    Ordering::Less => TableBorderDisposition::Lost {
                        winner: winner.source,
                        at: at.expect("a non-equal border comparison names its rule"),
                    },
                    Ordering::Greater => {
                        unreachable!("the selected winner outranks every candidate")
                    },
                }
            };
            TableBorderLedgerEntry {
                candidate: (*candidate).clone(),
                disposition,
            }
        })
        .collect();
    let suppressed_by_hidden = winner.style.suppresses();
    Ok(ResolvedTableBorder {
        edge,
        winner: (!all_none).then(|| winner.clone()),
        suppressed_by_hidden,
        ledger,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TrackRange {
    row: usize,
    row_span: usize,
    column: usize,
    column_span: usize,
}

impl TrackRange {
    fn validate(self, source: BoxId, grid: &TableGrid) -> Result<Self, TableBorderError> {
        let rows_fit = self
            .row
            .checked_add(self.row_span)
            .is_some_and(|end| end <= grid.rows.len());
        let columns_fit = self
            .column
            .checked_add(self.column_span)
            .is_some_and(|end| end <= grid.columns.len());
        if !rows_fit {
            return Err(TableBorderError::TrackOutOfRange {
                source,
                start: self.row,
                span: self.row_span,
            });
        }
        if !columns_fit {
            return Err(TableBorderError::TrackOutOfRange {
                source,
                start: self.column,
                span: self.column_span,
            });
        }
        Ok(self)
    }
}

pub fn collect_table_border_candidates<Color: Clone>(
    grid: &TableGrid,
    sources: TableBorderSources<Color>,
) -> Result<TableBorderCandidates<Color>, TableBorderError> {
    let mut found = TableBorderCandidates {
        candidates: Vec::new(),
        inline_running_lines: grid.rows.len() + 1,
        block_running_lines: grid.columns.len() + 1,
    };
    visit_table_borders(grid, sources, |candidate| {
        found.candidates.push(candidate);
        Ok(())
    })?;
    Ok(found)
}

fn visit_table_borders<Color: Clone>(
    grid: &TableGrid,
    sources: TableBorderSources<Color>,
    mut visit: impl FnMut(TableBorderCandidate<Color>) -> Result<(), TableBorderError>,
) -> Result<(), TableBorderError> {
    let TableBorderSources {
        table,
        row_groups,
        rows,
        column_groups,
        columns,
        cells,
    } = sources;
    for (origin, expected, actual) in [
        (
            TableBorderOrigin::RowGroup,
            grid.row_groups.len(),
            row_groups.len(),
        ),
        (TableBorderOrigin::Row, grid.rows.len(), rows.len()),
        (
            TableBorderOrigin::ColumnGroup,
            grid.column_groups.len(),
            column_groups.len(),
        ),
        (TableBorderOrigin::Column, grid.columns.len(), columns.len()),
        (TableBorderOrigin::Cell, grid.cells.len(), cells.len()),
    ] {
        if expected != actual {
            return Err(TableBorderError::SourceShape {
                origin,
                expected,
                actual,
            });
        }
    }
    if grid.rows.is_empty() || grid.columns.is_empty() {
        return Ok(());
    }
    for (cell, source) in grid.cells.iter().zip(cells) {
        project(
            &mut visit,
            grid,
            source,
            TrackRange {
                row: cell.row,
                row_span: cell.row_span,
                column: cell.column,
                column_span: cell.column_span,
            },
        )?;
    }

    for (index, row) in rows.into_iter().enumerate() {
        project(
            &mut visit,
            grid,
            row,
            TrackRange {
                row: index,
                row_span: 1,
                column: 0,
                column_span: grid.columns.len(),
            },
        )?;
    }
    for (group, source) in grid.row_groups.iter().zip(row_groups) {
        let range = TrackRange {
            row: group.start,
            row_span: group.span,
            column: 0,
            column_span: grid.columns.len(),
        };
        project(&mut visit, grid, source, range)?;
    }
    for (index, column) in columns.into_iter().enumerate() {
        project(
            &mut visit,
            grid,
            column,
            TrackRange {
                row: 0,
                row_span: grid.rows.len(),
                column: index,
                column_span: 1,
            },
        )?;
    }
    for (group, source) in grid.column_groups.iter().zip(column_groups) {
        let range = TrackRange {
            row: 0,
            row_span: grid.rows.len(),
            column: group.start,
            column_span: group.span,
        };
        project(&mut visit, grid, source, range)?;
    }

    project(
        &mut visit,
        grid,
        table,
        TrackRange {
            row: 0,
            row_span: grid.rows.len(),
            column: 0,
            column_span: grid.columns.len(),
        },
    )
}

fn project<Color: Clone>(
    visit: &mut impl FnMut(TableBorderCandidate<Color>) -> Result<(), TableBorderError>,
    grid: &TableGrid,
    source: TableBorderSource<Color>,
    range: TrackRange,
) -> Result<(), TableBorderError> {
    let range = range.validate(source.source, grid)?;
    let sides = [
        (
            TableBorderSide::BlockStart,
            source.sides.block_start,
            GridEdgeOrientation::InlineRunning,
            range.row,
        ),
        (
            TableBorderSide::BlockEnd,
            source.sides.block_end,
            GridEdgeOrientation::InlineRunning,
            range.row + range.row_span,
        ),
        (
            TableBorderSide::InlineStart,
            source.sides.inline_start,
            GridEdgeOrientation::BlockRunning,
            range.column,
        ),
        (
            TableBorderSide::InlineEnd,
            source.sides.inline_end,
            GridEdgeOrientation::BlockRunning,
            range.column + range.column_span,
        ),
    ];
    for (side, (style, width, color), orientation, line) in sides {
        if !width.is_finite() || width < 0.0 {
            return Err(TableBorderError::InvalidWidth {
                source: source.source,
            });
        }
        let segments = match orientation {
            GridEdgeOrientation::InlineRunning => range.column..range.column + range.column_span,
            GridEdgeOrientation::BlockRunning => range.row..range.row + range.row_span,
        };
        for segment in segments {
            visit(TableBorderCandidate {
                edge: TableGridEdge {
                    orientation,
                    line,
                    segment,
                },
                source: source.source,
                source_side: side,
                origin: source.origin,
                style,
                width,
                color: color.clone(),
                order: source.order,
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        BoxGeneration, BoxOrigin, BoxTreeInput, CssBoxTree, DisplayInside, DisplayOutside,
        DisplayRole, FlowAxes, InternalTableRole, PositioningScheme, TableCellInput, TableGrid,
        TableGridInputs, TableRowSpan, generate_box_tree,
    };

    fn table_role(role: InternalTableRole) -> DisplayRole {
        DisplayRole {
            generation: BoxGeneration::Normal,
            outside: None,
            inside: None,
            list_item: false,
            internal_table: Some(role),
        }
    }

    fn node(id: u8, role: InternalTableRole, children: Vec<BoxTreeInput<u8>>) -> BoxTreeInput<u8> {
        BoxTreeInput::new(
            BoxOrigin::Element(id),
            table_role(role),
            FlowAxes::HORIZONTAL_LTR,
            PositioningScheme::Static,
            false,
            children,
        )
    }

    fn table_2x2(spans: &[(u8, TableCellInput)]) -> TableGrid {
        let cell = |id| node(id, InternalTableRole::Cell, vec![]);
        let tree: CssBoxTree<u8> = generate_box_tree([BoxTreeInput::new(
            BoxOrigin::Element(1),
            DisplayRole {
                generation: BoxGeneration::Normal,
                outside: Some(DisplayOutside::Block),
                inside: Some(DisplayInside::Table),
                list_item: false,
                internal_table: None,
            },
            FlowAxes::HORIZONTAL_LTR,
            PositioningScheme::Static,
            false,
            vec![node(
                2,
                InternalTableRole::RowGroup,
                vec![
                    node(3, InternalTableRole::Row, vec![cell(10), cell(11)]),
                    node(4, InternalTableRole::Row, vec![cell(12), cell(13)]),
                ],
            )],
        )]);
        let mut inputs = TableGridInputs::default();
        for (id, input) in spans {
            inputs.set_cell(tree.principal_box(*id).expect("cell"), *input);
        }
        TableGrid::from_box_tree(&tree, tree.principal_box(1).expect("grid"), &inputs)
    }

    fn sides(style: TableBorderStyle, width: f32) -> TableBorderSides<u8> {
        TableBorderSides {
            inline_start: (style, width, 0),
            inline_end: (style, width, 0),
            block_start: (style, width, 0),
            block_end: (style, width, 0),
        }
    }

    fn source(id: BoxId, origin: TableBorderOrigin, width: f32) -> TableBorderSource<u8> {
        TableBorderSource {
            source: id,
            origin,
            sides: sides(TableBorderStyle::Solid, width),
            order: TableBorderOrderKey(id.index() as u32),
        }
    }

    struct Scene {
        table: TableBorderSource<u8>,
        row_groups: Vec<TableBorderSource<u8>>,
        rows: Vec<TableBorderSource<u8>>,
        column_groups: Vec<TableBorderSource<u8>>,
        columns: Vec<TableBorderSource<u8>>,
        cells: Vec<TableBorderSource<u8>>,
    }

    fn scene(grid: &TableGrid) -> Scene {
        let track = |track: &crate::TableTrack, origin| {
            source(track.source.unwrap_or(grid.grid), origin, 1.0)
        };
        Scene {
            table: source(grid.grid, TableBorderOrigin::Table, 1.0),
            row_groups: grid
                .row_groups
                .iter()
                .map(|group| source(group.source, TableBorderOrigin::RowGroup, 1.0))
                .collect(),
            rows: grid
                .rows
                .iter()
                .map(|row| track(row, TableBorderOrigin::Row))
                .collect(),
            column_groups: grid
                .column_groups
                .iter()
                .map(|group| source(group.source, TableBorderOrigin::ColumnGroup, 1.0))
                .collect(),
            columns: grid
                .columns
                .iter()
                .map(|column| track(column, TableBorderOrigin::Column))
                .collect(),
            cells: grid
                .cells
                .iter()
                .map(|cell| source(cell.source, TableBorderOrigin::Cell, 2.0))
                .collect(),
        }
    }

    impl Scene {
        fn collect(&self, grid: &TableGrid) -> TableBorderCandidates<u8> {
            self.try_collect(grid).expect("candidates")
        }

        fn try_collect(
            &self,
            grid: &TableGrid,
        ) -> Result<TableBorderCandidates<u8>, TableBorderError> {
            collect_table_border_candidates(
                grid,
                TableBorderSources {
                    table: self.table.clone(),
                    row_groups: self.row_groups.clone(),
                    rows: self.rows.clone(),
                    column_groups: self.column_groups.clone(),
                    columns: self.columns.clone(),
                    cells: self.cells.clone(),
                },
            )
        }
    }

    #[test]
    fn every_atomic_segment_of_an_interior_line_is_reached() {
        let grid = table_2x2(&[]);
        let candidates = scene(&grid).collect(&grid);

        for segment in 0..2 {
            let edge = TableGridEdge {
                orientation: GridEdgeOrientation::InlineRunning,
                line: 1,
                segment,
            };
            let origins = candidates
                .at(edge)
                .map(|candidate| candidate.origin)
                .collect::<Vec<_>>();
            let count = |origin| origins.iter().filter(|each| **each == origin).count();
            assert_eq!(
                count(TableBorderOrigin::Cell),
                2,
                "both cells meet the interior line at segment {segment}: {origins:?}"
            );
            assert_eq!(
                count(TableBorderOrigin::Row),
                2,
                "both rows meet it too: {origins:?}"
            );
        }
    }

    #[test]
    fn a_spanning_cells_side_reaches_one_segment_per_track() {
        let grid = table_2x2(&[(
            10,
            TableCellInput {
                column_span: 2,
                ..TableCellInput::default()
            },
        )]);
        assert_eq!(grid.cells[0].column_span, 2);
        let spanning = grid.cells[0].source;
        let candidates = scene(&grid).collect(&grid);

        let along = candidates
            .candidates
            .iter()
            .filter(|candidate| candidate.source == spanning)
            .filter(|candidate| candidate.source_side == TableBorderSide::BlockEnd)
            .collect::<Vec<_>>();
        assert_eq!(along.len(), 2, "one per column it spans: {along:?}");
        assert_eq!(along[0].edge.segment, 0);
        assert_eq!(along[1].edge.segment, 1);
        assert!(along.iter().all(|candidate| candidate.edge.line == 1));
    }

    #[test]
    fn hidden_and_none_survive_collection() {
        let grid = table_2x2(&[]);
        let mut scene = scene(&grid);
        scene.cells[0].sides.block_start = (TableBorderStyle::Hidden, 0.0, 0);
        scene.cells[1].sides.block_start = (TableBorderStyle::None, 0.0, 0);
        let candidates = scene.collect(&grid);

        let style_of = |source: BoxId| {
            candidates
                .candidates
                .iter()
                .find(|candidate| {
                    candidate.source == source
                        && candidate.source_side == TableBorderSide::BlockStart
                })
                .map(|candidate| candidate.style)
        };
        assert_eq!(
            style_of(grid.cells[0].source),
            Some(TableBorderStyle::Hidden)
        );
        assert_eq!(style_of(grid.cells[1].source), Some(TableBorderStyle::None));
    }

    #[test]
    fn a_row_group_projects_over_exactly_its_range() {
        let grid = table_2x2(&[]);
        let group = grid.row_groups[0].source;
        assert_eq!(grid.row_groups[0].span, 2);
        let candidates = scene(&grid).collect(&grid);

        let lines = candidates
            .candidates
            .iter()
            .filter(|candidate| candidate.source == group)
            .filter(|candidate| candidate.edge.orientation == GridEdgeOrientation::InlineRunning)
            .map(|candidate| candidate.edge.line)
            .collect::<Vec<_>>();
        assert!(lines.contains(&0) && lines.contains(&2), "{lines:?}");
        assert!(
            !lines.contains(&1),
            "an interior line is not a group edge: {lines:?}"
        );
    }

    #[test]
    fn a_negative_border_width_is_rejected_rather_than_clamped() {
        let grid = table_2x2(&[]);
        let mut scene = scene(&grid);
        scene.cells[2].sides.inline_start = (TableBorderStyle::Solid, -1.0, 0);
        assert_eq!(
            scene.try_collect(&grid),
            Err(TableBorderError::InvalidWidth {
                source: grid.cells[2].source
            })
        );
    }

    #[test]
    fn precedence_order_is_the_enum_order() {
        assert!(TableBorderOrigin::Cell < TableBorderOrigin::Table);
        assert!(TableBorderOrigin::Row < TableBorderOrigin::RowGroup);
        assert!(TableBorderStyle::Hidden < TableBorderStyle::Double);
        assert!(TableBorderStyle::Double < TableBorderStyle::Solid);
        assert!(TableBorderStyle::Inset < TableBorderStyle::None);
        assert!(TableBorderStyle::Hidden.suppresses());
        assert!(TableBorderStyle::None.draws_nothing());
        assert!(!TableBorderStyle::None.suppresses());
    }

    fn candidate(
        _grid: &TableGrid,
        source: BoxId,
        style: TableBorderStyle,
        width: f32,
        origin: TableBorderOrigin,
        order: u32,
    ) -> TableBorderCandidate<u8> {
        TableBorderCandidate {
            edge: TableGridEdge {
                orientation: GridEdgeOrientation::InlineRunning,
                line: 1,
                segment: 0,
            },
            source,
            source_side: TableBorderSide::BlockEnd,
            origin,
            style,
            width,
            color: source.index() as u8,
            order: TableBorderOrderKey(order),
        }
    }

    fn resolved(candidates: Vec<TableBorderCandidate<u8>>) -> ResolvedTableBorder<u8> {
        let edge = candidates[0].edge;
        let grid = TableBorderCandidates {
            candidates,
            inline_running_lines: 2,
            block_running_lines: 2,
        }
        .resolve()
        .expect("resolves");
        grid.segments
            .into_iter()
            .find(|segment| segment.edge == edge)
            .expect("edge result")
    }

    fn projected_metrics(grid: &TableGrid, scene: &Scene) -> CollapsedBorderMetrics {
        let winners = scene.collect(grid).resolve().expect("winners");
        project_collapsed_border_metrics(grid, &winners).expect("metrics")
    }

    fn source_mut(scene: &mut Scene, source: BoxId) -> &mut TableBorderSource<u8> {
        scene
            .cells
            .iter_mut()
            .find(|candidate| candidate.source == source)
            .expect("cell source")
    }

    fn make_none(scene: &mut Scene) {
        let none = sides(TableBorderStyle::None, 0.0);
        scene.table.sides = none.clone();
        for source in scene
            .row_groups
            .iter_mut()
            .chain(scene.rows.iter_mut())
            .chain(scene.column_groups.iter_mut())
            .chain(scene.columns.iter_mut())
            .chain(scene.cells.iter_mut())
        {
            source.sides = none.clone();
        }
    }

    #[test]
    fn final_geometry_uses_one_visible_winner_per_atomic_segment() {
        let grid = table_2x2(&[]);
        let mut scene = scene(&grid);
        make_none(&mut scene);
        scene.cells[0].sides.block_start = (TableBorderStyle::Solid, 5.0, 10);
        scene.cells[1].sides.block_start = (TableBorderStyle::Outset, 3.0, 20);
        let winners = scene.collect(&grid).resolve().expect("winners");
        let geometry = crate::resolve_collapsed_border_geometry(
            grid.grid,
            &crate::TableGridLines {
                inline: vec![0.0, 40.0, 100.0],
                block: vec![0.0, 25.0, 75.0],
            },
            &winners,
        )
        .expect("final geometry");

        assert_eq!(geometry.segments.len(), 2);
        assert_eq!(
            geometry.segments[0].edge,
            TableGridEdge {
                orientation: GridEdgeOrientation::InlineRunning,
                line: 0,
                segment: 0,
            }
        );
        assert_eq!(geometry.segments[0].style, TableBorderStyle::Solid);
        assert_eq!(geometry.segments[0].color, 10);
        assert_eq!(
            geometry.segments[0].rect,
            crate::LogicalRect {
                inline_start: 0.0,
                block_start: -2.5,
                inline_size: 40.0,
                block_size: 5.0,
            }
        );
        assert_eq!(
            geometry.segments[1].edge,
            TableGridEdge {
                orientation: GridEdgeOrientation::InlineRunning,
                line: 0,
                segment: 1,
            }
        );
        assert_eq!(geometry.segments[1].style, TableBorderStyle::Groove);
        assert_eq!(geometry.segments[1].color, 20);
        assert_eq!(
            geometry.segments[1].rect,
            crate::LogicalRect {
                inline_start: 40.0,
                block_start: -1.5,
                inline_size: 60.0,
                block_size: 3.0,
            }
        );
    }

    #[test]
    fn final_geometry_omits_a_hidden_winner_without_reselecting_another() {
        let grid = table_2x2(&[]);
        let mut scene = scene(&grid);
        make_none(&mut scene);
        scene.cells[0].sides.block_start = (TableBorderStyle::Hidden, 0.0, 10);
        scene.cells[1].sides.block_start = (TableBorderStyle::Solid, 3.0, 20);
        let winners = scene.collect(&grid).resolve().expect("winners");
        let geometry = crate::resolve_collapsed_border_geometry(
            grid.grid,
            &crate::TableGridLines {
                inline: vec![0.0, 40.0, 100.0],
                block: vec![0.0, 25.0, 75.0],
            },
            &winners,
        )
        .expect("final geometry");

        assert_eq!(geometry.segments.len(), 1);
        assert_eq!(geometry.segments[0].edge.segment, 1);
        assert_eq!(geometry.segments[0].color, 20);
    }

    #[test]
    fn css2_comparator_checks_hidden_none_width_style_origin_and_order_in_order() {
        let grid = table_2x2(&[]);
        let cell = grid.cells[0].source;
        let row = grid.rows[0].source.expect("row source");
        let left = candidate(
            &grid,
            cell,
            TableBorderStyle::Solid,
            1.0,
            TableBorderOrigin::Cell,
            2,
        );
        let mut right = candidate(
            &grid,
            row,
            TableBorderStyle::Solid,
            9.0,
            TableBorderOrigin::Row,
            1,
        );

        right.style = TableBorderStyle::Hidden;
        assert_eq!(
            compare_table_border_candidates(&right, &left),
            (Ordering::Greater, Some(TableBorderPrecedence::Hidden))
        );
        right.style = TableBorderStyle::None;
        assert_eq!(
            compare_table_border_candidates(&left, &right),
            (Ordering::Greater, Some(TableBorderPrecedence::None))
        );
        right.style = TableBorderStyle::Solid;
        assert_eq!(
            compare_table_border_candidates(&right, &left),
            (Ordering::Greater, Some(TableBorderPrecedence::Width))
        );
        right.width = left.width;
        right.style = TableBorderStyle::Double;
        assert_eq!(
            compare_table_border_candidates(&right, &left),
            (Ordering::Greater, Some(TableBorderPrecedence::Style))
        );
        right.style = left.style;
        assert_eq!(
            compare_table_border_candidates(&left, &right),
            (Ordering::Greater, Some(TableBorderPrecedence::Origin))
        );
        right.origin = left.origin;
        assert_eq!(
            compare_table_border_candidates(&right, &left),
            (Ordering::Greater, Some(TableBorderPrecedence::Order))
        );
    }

    #[test]
    fn resolution_is_permutation_invariant_and_its_ledger_names_the_loss() {
        let grid = table_2x2(&[]);
        let cell = grid.cells[0].source;
        let row = grid.rows[0].source.expect("row source");
        let table = grid.grid;
        let candidates = vec![
            candidate(
                &grid,
                table,
                TableBorderStyle::Solid,
                3.0,
                TableBorderOrigin::Table,
                3,
            ),
            candidate(
                &grid,
                row,
                TableBorderStyle::Solid,
                3.0,
                TableBorderOrigin::Row,
                2,
            ),
            candidate(
                &grid,
                cell,
                TableBorderStyle::Solid,
                4.0,
                TableBorderOrigin::Cell,
                1,
            ),
        ];
        let winner = resolved(candidates.clone());
        let mut reversed = candidates;
        reversed.reverse();
        let permuted = resolved(reversed);
        assert_eq!(winner.winner, permuted.winner);
        assert_eq!(
            winner.winner.as_ref().map(|winner| winner.source),
            Some(cell)
        );
        assert!(winner.ledger.iter().any(|entry| {
            entry.candidate.source == row
                && entry.disposition
                    == TableBorderDisposition::Lost {
                        winner: cell,
                        at: TableBorderPrecedence::Width,
                    }
        }));
    }

    #[test]
    fn an_exact_duplicate_has_one_winner_and_a_diagnostic_loss() {
        let grid = table_2x2(&[]);
        let candidate = candidate(
            &grid,
            grid.cells[0].source,
            TableBorderStyle::Solid,
            3.0,
            TableBorderOrigin::Cell,
            0,
        );
        let resolved = resolved(vec![candidate.clone(), candidate]);
        assert_eq!(
            resolved
                .ledger
                .iter()
                .filter(|entry| entry.disposition == TableBorderDisposition::Winner)
                .count(),
            1
        );
        assert!(resolved.ledger.iter().any(|entry| {
            entry.disposition
                == TableBorderDisposition::Lost {
                    winner: grid.cells[0].source,
                    at: TableBorderPrecedence::DuplicateIdentity,
                }
        }));
    }

    #[test]
    fn hidden_and_all_none_have_distinct_resolved_results() {
        let grid = table_2x2(&[]);
        let cell = grid.cells[0].source;
        let row = grid.rows[0].source.expect("row source");
        let hidden = resolved(vec![
            candidate(
                &grid,
                cell,
                TableBorderStyle::Hidden,
                0.0,
                TableBorderOrigin::Cell,
                1,
            ),
            candidate(
                &grid,
                row,
                TableBorderStyle::Double,
                12.0,
                TableBorderOrigin::Row,
                0,
            ),
        ]);
        assert!(hidden.suppressed_by_hidden);
        assert_eq!(
            hidden.winner.as_ref().map(|winner| winner.style),
            Some(TableBorderStyle::Hidden)
        );

        let none = resolved(vec![
            candidate(
                &grid,
                cell,
                TableBorderStyle::None,
                0.0,
                TableBorderOrigin::Cell,
                1,
            ),
            candidate(
                &grid,
                row,
                TableBorderStyle::None,
                3.0,
                TableBorderOrigin::Row,
                0,
            ),
        ]);
        assert!(!none.suppressed_by_hidden);
        assert_eq!(none.winner, None);
        assert!(
            none.ledger
                .iter()
                .all(|entry| entry.disposition == TableBorderDisposition::OmittedNone)
        );
    }

    #[test]
    fn collapsed_paint_style_keeps_the_diagnostic_winner_but_maps_relief_styles() {
        assert_eq!(
            TableBorderStyle::Inset.collapsed_paint_style(),
            TableBorderStyle::Ridge
        );
        assert_eq!(
            TableBorderStyle::Outset.collapsed_paint_style(),
            TableBorderStyle::Groove
        );
        assert_eq!(
            TableBorderStyle::Double.collapsed_paint_style(),
            TableBorderStyle::Double
        );
    }

    #[test]
    fn group_sources_supply_their_own_candidate_sides() {
        let grid = table_2x2(&[]);
        let mut scene = scene(&grid);
        scene.row_groups[0].sides.block_start = (TableBorderStyle::Dotted, 7.0, 9);
        let candidates = scene.collect(&grid);
        assert!(candidates.candidates.iter().any(|candidate| {
            candidate.source == grid.row_groups[0].source
                && candidate.source_side == TableBorderSide::BlockStart
                && candidate.style == TableBorderStyle::Dotted
                && candidate.width == 7.0
                && candidate.color == 9
        }));
    }

    #[test]
    fn a_spanning_side_keeps_each_winner_and_projects_chromes_maximum_half() {
        let grid = table_2x2(&[(
            10,
            TableCellInput {
                column_span: 2,
                row_span: TableRowSpan::Count(1),
                ..TableCellInput::default()
            },
        )]);
        let span = grid
            .cells
            .iter()
            .find(|cell| cell.source == grid.cells[0].source && cell.column_span == 2)
            .expect("spanning cell");
        let lower = grid
            .cells
            .iter()
            .filter(|cell| cell.row == 1)
            .collect::<Vec<_>>();
        assert_eq!(lower.len(), 2);

        let mut scene = scene(&grid);
        source_mut(&mut scene, span.source).sides.block_end = (TableBorderStyle::Solid, 0.0, 0);
        source_mut(&mut scene, lower[0].source).sides.block_start =
            (TableBorderStyle::Solid, 2.0, 0);
        source_mut(&mut scene, lower[1].source).sides.block_start =
            (TableBorderStyle::Solid, 10.0, 0);

        let metrics = projected_metrics(&grid, &scene);
        let span_metrics = metrics
            .cell_offsets
            .iter()
            .find(|metrics| metrics.cell == span.source)
            .expect("span metrics");
        assert_eq!(
            span_metrics
                .sides
                .block_end
                .segments
                .iter()
                .map(|segment| segment.used_width)
                .collect::<Vec<_>>(),
            vec![2.0, 10.0]
        );
        assert_eq!(span_metrics.sides.block_end.projected_half_width, 5.0);
        assert_eq!(
            metrics.projection,
            CollapsedBorderProjection::MaximumHalfPerCellSide
        );
        assert_eq!(
            metrics.interop_deferral,
            Some(CollapsedBorderInteropDeferral::FirefoxOrderDependentSpanningSide)
        );
        assert_eq!(
            span_metrics
                .sides
                .block_end
                .segments
                .iter()
                .map(|segment| segment.winner)
                .collect::<Vec<_>>(),
            vec![Some(lower[0].source), Some(lower[1].source)]
        );
    }

    #[test]
    fn outer_metrics_keep_later_row_spill_distinct_and_unsnapped() {
        let grid = table_2x2(&[]);
        let first = grid
            .cells
            .iter()
            .find(|cell| cell.row == 0 && cell.column == 0)
            .expect("first outer cell");
        let later = grid
            .cells
            .iter()
            .find(|cell| cell.row == 1 && cell.column == 0)
            .expect("later outer cell");
        let mut scene = scene(&grid);
        source_mut(&mut scene, first.source).sides.inline_start = (TableBorderStyle::Solid, 5.0, 0);
        source_mut(&mut scene, later.source).sides.inline_start = (TableBorderStyle::Solid, 9.0, 0);

        let metrics = projected_metrics(&grid, &scene);
        assert_eq!(metrics.table_outer.inline_start, 4.5);
        assert_eq!(
            metrics
                .table_outer_segments
                .inline_start
                .iter()
                .map(|segment| segment.used_width)
                .collect::<Vec<_>>(),
            vec![5.0, 9.0]
        );
    }

    #[test]
    fn group_winners_remain_traceable_in_outer_metrics() {
        let grid = table_2x2(&[]);
        let group = grid.row_groups[0].source;
        let mut scene = scene(&grid);
        scene.row_groups[0].sides.block_start = (TableBorderStyle::Dotted, 7.0, 0);

        let metrics = projected_metrics(&grid, &scene);
        assert_eq!(metrics.table_outer.block_start, 3.5);
        assert!(
            metrics
                .table_outer_segments
                .block_start
                .iter()
                .all(|segment| {
                    segment.winner == Some(group)
                        && segment.winner_style == Some(TableBorderStyle::Dotted)
                        && segment.used_width == 7.0
                })
        );
    }

    #[test]
    fn hidden_and_none_remain_distinct_zero_width_metrics() {
        let grid = table_2x2(&[]);
        let first = grid.cells[0].source;
        let mut hidden = scene(&grid);
        source_mut(&mut hidden, first).sides.inline_start = (TableBorderStyle::Hidden, 99.0, 0);
        let hidden_metrics = projected_metrics(&grid, &hidden);
        let hidden_segment = &hidden_metrics
            .cell_offsets
            .iter()
            .find(|metrics| metrics.cell == first)
            .expect("hidden cell")
            .sides
            .inline_start
            .segments[0];
        assert_eq!(hidden_segment.winner_style, Some(TableBorderStyle::Hidden));
        assert!(hidden_segment.suppressed_by_hidden);
        assert_eq!(hidden_segment.used_width, 0.0);

        let mut none = scene(&grid);
        make_none(&mut none);
        let none_metrics = projected_metrics(&grid, &none);
        let none_segment = &none_metrics.cell_offsets[0].sides.inline_start.segments[0];
        assert_eq!(none_segment.winner, None);
        assert!(!none_segment.suppressed_by_hidden);
        assert_eq!(none_segment.used_width, 0.0);
    }

    #[test]
    fn metric_projection_rejects_duplicate_atomic_segments() {
        let grid = table_2x2(&[]);
        let mut winners = scene(&grid).collect(&grid).resolve().expect("winners");
        let duplicate = winners.segments[0].clone();
        winners.segments.push(duplicate.clone());
        assert_eq!(
            project_collapsed_border_metrics(&grid, &winners),
            Err(CollapsedBorderMetricError::DuplicateSegment {
                edge: duplicate.edge,
            })
        );
    }
}
