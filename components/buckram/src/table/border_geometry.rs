use std::{cmp::Ordering, collections::BTreeMap};

use crate::{BoxId, LogicalRect, LogicalSize};

use super::{
    GridEdgeOrientation, ResolvedTableBorderGrid, TableBlockLayout, TableBorderCandidate,
    TableBorderStyle, TableColumns, TableGridEdge, TableTrackSpan, TableTracks,
};

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq)]
pub struct TableGridLines {
    pub inline: Vec<f32>,
    pub block: Vec<f32>,
}

impl TableGridLines {
    pub fn of(columns: &TableColumns, block: &TableBlockLayout) -> Self {
        let lines = |tracks: &TableTracks, whole: f32| match tracks.iter().next() {
            Some(first) => std::iter::once(first.start)
                .chain(tracks.iter().map(TableTrackSpan::end))
                .collect(),
            None => vec![0.0, whole],
        };
        Self {
            inline: lines(&columns.tracks, columns.used_inline_size),
            block: lines(&block.rows, block.used_block_size),
        }
    }

    fn validate(&self) -> Result<(), CollapsedBorderGeometryError> {
        validate_lines(&self.inline, GridEdgeOrientation::BlockRunning)?;
        validate_lines(&self.block, GridEdgeOrientation::InlineRunning)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CollapsedBorderPaintSegment<Color> {
    pub table: BoxId,
    pub edge: TableGridEdge,
    pub winner: BoxId,
    pub style: TableBorderStyle,
    pub color: Color,
    pub rect: LogicalRect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CollapsedBorderGeometry<Color> {
    pub table: BoxId,
    pub segments: Vec<CollapsedBorderPaintSegment<Color>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CollapsedBorderGeometryError {
    InvalidGridLine {
        orientation: GridEdgeOrientation,
        index: usize,
    },
    DecreasingGridLine {
        orientation: GridEdgeOrientation,
        index: usize,
    },
    InvalidEdge {
        edge: TableGridEdge,
    },
    DuplicateEdge {
        edge: TableGridEdge,
    },
    InvalidWinnerWidth {
        edge: TableGridEdge,
    },
}

pub fn resolve_collapsed_border_geometry<Color: Clone>(
    table: BoxId,
    lines: &TableGridLines,
    resolved: &ResolvedTableBorderGrid<Color>,
) -> Result<CollapsedBorderGeometry<Color>, CollapsedBorderGeometryError> {
    lines.validate()?;
    let mut edges = DrawnEdges(BTreeMap::new());
    for resolved in &resolved.segments {
        let edge = resolved.edge;
        let Some(winner) = resolved.winner.as_ref() else {
            continue;
        };
        if resolved.suppressed_by_hidden || winner.style.draws_nothing() || winner.width == 0.0 {
            continue;
        }
        if !winner.width.is_finite() || winner.width < 0.0 {
            return Err(CollapsedBorderGeometryError::InvalidWinnerWidth { edge });
        }
        if edges.0.insert(edge, winner).is_some() {
            return Err(CollapsedBorderGeometryError::DuplicateEdge { edge });
        }
    }

    let mut segments = Vec::with_capacity(edges.0.len());
    for (&edge, winner) in &edges.0 {
        let rect = edges.rect(edge, winner, lines)?;
        if rect.inline_size <= 0.0 || rect.block_size <= 0.0 {
            continue;
        }
        segments.push(CollapsedBorderPaintSegment {
            table,
            edge,
            winner: winner.source,
            style: winner.style.collapsed_paint_style(),
            color: winner.color.clone(),
            rect,
        });
    }
    Ok(CollapsedBorderGeometry { table, segments })
}

struct Joint<'a, Color> {
    size: LogicalSize,
    owner: Option<(TableGridEdge, &'a TableBorderCandidate<Color>)>,
}

impl<Color> Joint<'_, Color> {
    fn lets_through(&self, edge: TableGridEdge, border: &TableBorderCandidate<Color>) -> bool {
        self.owner.is_some_and(|(owner, strongest)| {
            let styles = [border.style, strongest.style];
            owner == edge
                || styles == [TableBorderStyle::Double; 2]
                    && border.width == strongest.width
                    && border.source == strongest.source
        })
    }
}

fn joint_order<Color>(
    left: &TableBorderCandidate<Color>,
    right: &TableBorderCandidate<Color>,
) -> Ordering {
    left.width
        .total_cmp(&right.width)
        .then(right.style.cmp(&left.style))
        .then(right.origin.cmp(&left.origin))
        .then(right.order.cmp(&left.order))
}

struct DrawnEdges<'a, Color>(BTreeMap<TableGridEdge, &'a TableBorderCandidate<Color>>);

impl<'a, Color> DrawnEdges<'a, Color> {
    fn joint(&self, block_line: usize, inline_line: usize) -> Joint<'a, Color> {
        let pair = |orientation, line, after: usize| {
            [after.checked_sub(1), Some(after)].map(|segment| {
                let edge = TableGridEdge {
                    orientation,
                    line,
                    segment: segment?,
                };
                self.0.get(&edge).map(|winner| (edge, *winner))
            })
        };
        let along = pair(GridEdgeOrientation::InlineRunning, block_line, inline_line);
        let across = pair(GridEdgeOrientation::BlockRunning, inline_line, block_line);
        let widest = |edges: [Option<(_, &TableBorderCandidate<Color>)>; 2]| {
            let widths = edges.into_iter().flatten().map(|(_, winner)| winner.width);
            widths.fold(0.0, f32::max)
        };
        let owner = along
            .into_iter()
            .chain(across)
            .flatten()
            .reduce(|first, next| {
                if joint_order(next.1, first.1).is_gt() {
                    next
                } else {
                    first
                }
            });
        Joint {
            size: LogicalSize {
                inline: widest(across),
                block: widest(along),
            },
            owner,
        }
    }

    fn rect(
        &self,
        edge: TableGridEdge,
        border: &TableBorderCandidate<Color>,
        lines: &TableGridLines,
    ) -> Result<LogicalRect, CollapsedBorderGeometryError> {
        let line = |lines: &[f32], index: usize| {
            let line = lines.get(index).copied();
            line.ok_or(CollapsedBorderGeometryError::InvalidEdge { edge })
        };
        let is_inline = edge.orientation == GridEdgeOrientation::InlineRunning;
        let (along, across) = if is_inline {
            (&lines.inline, &lines.block)
        } else {
            (&lines.block, &lines.inline)
        };
        let reach = |end: usize| {
            let (joint, half) = if is_inline {
                let joint = self.joint(edge.line, end);
                let half = 0.5 * joint.size.inline;
                (joint, half)
            } else {
                let joint = self.joint(end, edge.line);
                let half = 0.5 * joint.size.block;
                (joint, half)
            };
            if joint.lets_through(edge, border) {
                half
            } else {
                -half
            }
        };
        let start = line(along, edge.segment)? - reach(edge.segment);
        let end = line(along, edge.segment + 1)? + reach(edge.segment + 1);
        let width = border.width;
        let side = line(across, edge.line)? - 0.5 * width;
        Ok(if is_inline {
            LogicalRect {
                inline_start: start,
                block_start: side,
                inline_size: end - start,
                block_size: width,
            }
        } else {
            LogicalRect {
                inline_start: side,
                block_start: start,
                inline_size: width,
                block_size: end - start,
            }
        })
    }
}

fn validate_lines(
    lines: &[f32],
    orientation: GridEdgeOrientation,
) -> Result<(), CollapsedBorderGeometryError> {
    for (index, line) in lines.iter().copied().enumerate() {
        if !line.is_finite() {
            return Err(CollapsedBorderGeometryError::InvalidGridLine { orientation, index });
        }
        if index > 0 && line < lines[index - 1] {
            return Err(CollapsedBorderGeometryError::DecreasingGridLine { orientation, index });
        }
    }
    Ok(())
}
