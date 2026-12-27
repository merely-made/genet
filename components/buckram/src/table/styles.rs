use css_flow::LogicalAxis;

use crate::{BlockBoxSizing, BlockSizeValue, BlockStyle, FlowAxes, FlowLength, LinePair, PerAxis};

use super::{TableCell, TableGrid};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TableAxisStyle {
    pub preferred: BlockSizeValue,
    pub minimum: BlockSizeValue,
    pub maximum: BlockSizeValue,
    pub box_sizing: BlockBoxSizing,
    pub padding: LinePair<FlowLength>,
    pub border: LinePair<f32>,
}

impl TableAxisStyle {
    pub fn of(style: &BlockStyle, flow: FlowAxes) -> PerAxis<Self> {
        let size = |value| match value {
            BlockSizeValue::Length(length)
                if length.has_percentage()
                    && (length.only_percentage().is_none() || style.has_nonlinear_lengths) =>
            {
                BlockSizeValue::Auto
            },
            value => value,
        };
        let padding = flow.logical_sides(style.padding);
        let border = flow.logical_sides(style.border);
        let widths = [style.size.width, style.min_size.width, style.max_size.width];
        let heights = [
            style.size.height,
            style.min_size.height,
            style.max_size.height,
        ];
        let (inline, block) = if flow.is_horizontal() {
            (widths, heights)
        } else {
            (heights, widths)
        };
        let axis = |[preferred, minimum, maximum]: [BlockSizeValue; 3], padding, border| Self {
            preferred: size(preferred),
            minimum: size(minimum),
            maximum: size(maximum),
            box_sizing: style.box_sizing,
            padding,
            border,
        };
        PerAxis::new(
            axis(
                inline,
                LinePair::new(padding.inline_start, padding.inline_end),
                LinePair::new(border.inline_start, border.inline_end),
            ),
            axis(
                block,
                LinePair::new(padding.block_start, padding.block_end),
                LinePair::new(border.block_start, border.block_end),
            ),
        )
    }

    pub fn track(
        preferred: BlockSizeValue,
        minimum: BlockSizeValue,
        maximum: BlockSizeValue,
    ) -> Self {
        Self {
            preferred,
            minimum,
            maximum,
            ..Self::default()
        }
    }

    pub fn edge(&self, basis: f32) -> LinePair<f32> {
        let edge = |padding: FlowLength, border: f32| padding.resolve(basis).max(0.0) + border;
        LinePair::new(
            edge(self.padding.start, self.border.start),
            edge(self.padding.end, self.border.end),
        )
    }

    pub fn edges(&self, basis: f32) -> f32 {
        let LinePair { start, end } = self.edge(basis);
        start + end
    }

    pub(super) fn border_box(
        &self,
        value: BlockSizeValue,
        basis: Option<f32>,
        edges: f32,
    ) -> Option<f32> {
        value
            .resolve_definite(basis)
            .map(|size| match self.box_sizing {
                BlockBoxSizing::ContentBox => size.max(0.0) + edges,
                BlockBoxSizing::BorderBox => size.max(edges),
            })
    }
}

pub(super) fn percentage(value: BlockSizeValue) -> Option<f32> {
    match value {
        BlockSizeValue::Length(length) => length.only_percentage().filter(|share| *share > 0.0),
        _ => None,
    }
}

pub(super) fn cap_percentages<'a>(percentages: impl Iterator<Item = &'a mut f32>) {
    let mut left = 1.0_f32;
    for percentage in percentages {
        *percentage = percentage.min(left);
        left -= *percentage;
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TableCellAlignment {
    #[default]
    Baseline,
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TableCellStyle {
    pub sizes: PerAxis<TableAxisStyle>,
    pub alignment: TableCellAlignment,
    pub is_unsafe: bool,
    pub contents_follow_height: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CollapsedTracks {
    pub rows: Vec<bool>,
    pub columns: Vec<bool>,
}

impl CollapsedTracks {
    pub fn none(grid: &TableGrid) -> Self {
        Self {
            rows: vec![false; grid.rows.len()],
            columns: vec![false; grid.columns.len()],
        }
    }

    pub fn clip(&self, cell: &TableCell) -> bool {
        let clips = |tracks: &[bool]| tracks.contains(&true) && tracks.contains(&false);
        clips(&self.rows[cell.row..cell.row + cell.row_span])
            || clips(&self.columns[cell.column..cell.column + cell.column_span])
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableStyles {
    pub table: PerAxis<TableAxisStyle>,
    pub margins: PerAxis<LinePair<FlowLength>>,
    pub spacing: PerAxis<f32>,
    pub is_fixed: bool,
    pub percentages_widen: bool,
    pub columns: Vec<TableAxisStyle>,
    pub column_groups: Vec<TableAxisStyle>,
    pub rows: Vec<TableAxisStyle>,
    pub row_groups: Vec<TableAxisStyle>,
    pub cells: Vec<TableCellStyle>,
    pub collapsed: CollapsedTracks,
}

impl TableStyles {
    pub(super) fn border_box(
        &self,
        axis: LogicalAxis,
        value: BlockSizeValue,
        containing: PerAxis<Option<f32>>,
        edges: f32,
    ) -> Option<f32> {
        let basis = containing.copied(axis);
        if value != BlockSizeValue::Stretch {
            return self.table.get(axis).border_box(value, basis, edges);
        }
        let margins = self.outside(axis, containing.inline.unwrap_or(0.0));
        basis.map(|basis| (basis - margins).max(edges))
    }

    pub(super) fn outside(&self, axis: LogicalAxis, containing: f32) -> f32 {
        let margins = self.margins.get(axis);
        margins.start.resolve(containing) + margins.end.resolve(containing)
    }

    pub(super) fn sizes_by_first_row(&self) -> bool {
        self.is_fixed
            && !matches!(
                self.table.inline.preferred,
                BlockSizeValue::Auto | BlockSizeValue::None | BlockSizeValue::MaxContent
            )
    }
}
