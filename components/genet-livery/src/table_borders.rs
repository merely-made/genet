use buckram::{
    CollapsedBorderMetricError, CollapsedBorderMetrics, FlowAxes, PhysicalSide,
    ResolvedTableBorderGrid, TableBorderError, TableBorderOrderKey, TableBorderOrigin,
    TableBorderResolutionError, TableBorderSides, TableBorderSource, TableBorderSources,
    TableBorderStyle, TableCellAlignment, TableGrid, collect_table_border_candidates,
    project_collapsed_border_metrics,
};
use livery::{
    ComputedValues,
    values::{BorderStyle, ComputedColor, ContentPosition, VerticalAlign},
};

use crate::{box_tree::GeneratedBoxTree, layout::border_width_px, style::StylePlane};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CollapsedTableBorders {
    pub winners: ResolvedTableBorderGrid<ComputedColor>,
    pub metrics: CollapsedBorderMetrics,
}

pub(crate) fn collapsed_table_borders<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    grid: &TableGrid,
    table: buckram::BoxId,
    table_computed: &ComputedValues,
    font_size: f32,
) -> Result<CollapsedTableBorders, CollapsedBorderLoweringError>
where
    Id: Copy + Eq + std::hash::Hash,
{
    let axes = boxes[table].flow;
    let default = ComputedValues::default();
    let source = |source, origin, order, computed: &ComputedValues| TableBorderSource {
        source,
        origin,
        sides: table_border_sides(computed, axes, font_size),
        order,
    };
    let part = |id: Option<buckram::BoxId>, origin, (row, column)| {
        let computed = id.and_then(|id| styles.of_box(&boxes[id]));
        source(
            id.unwrap_or(grid.grid),
            origin,
            table_border_order(grid, axes, row, column),
            computed.unwrap_or(&default),
        )
    };
    let row_groups = grid
        .row_groups
        .iter()
        .map(|group| {
            part(
                Some(group.source),
                TableBorderOrigin::RowGroup,
                (group.start, 0),
            )
        })
        .collect();
    let rows = grid
        .rows
        .iter()
        .map(|row| part(row.source, TableBorderOrigin::Row, (row.index, 0)))
        .collect();
    let column_groups = grid
        .column_groups
        .iter()
        .map(|group| {
            part(
                Some(group.source),
                TableBorderOrigin::ColumnGroup,
                (0, group.start),
            )
        })
        .collect();
    let columns = grid
        .columns
        .iter()
        .map(|column| part(column.source, TableBorderOrigin::Column, (0, column.index)))
        .collect();
    let cells = grid
        .cells
        .iter()
        .map(|cell| {
            part(
                Some(cell.source),
                TableBorderOrigin::Cell,
                (cell.row, cell.column),
            )
        })
        .collect();
    let candidates = collect_table_border_candidates(
        grid,
        TableBorderSources {
            table: source(
                table,
                TableBorderOrigin::Table,
                TableBorderOrderKey(0),
                table_computed,
            ),
            row_groups,
            rows,
            column_groups,
            columns,
            cells,
        },
    )?;
    let winners = candidates.resolve()?;
    let metrics = project_collapsed_border_metrics(grid, &winners)?;
    Ok(CollapsedTableBorders { winners, metrics })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CollapsedBorderLoweringError {
    Candidates(TableBorderError),
    Resolution(TableBorderResolutionError),
    Metrics(CollapsedBorderMetricError),
}

impl From<TableBorderError> for CollapsedBorderLoweringError {
    fn from(error: TableBorderError) -> Self {
        Self::Candidates(error)
    }
}

impl From<TableBorderResolutionError> for CollapsedBorderLoweringError {
    fn from(error: TableBorderResolutionError) -> Self {
        Self::Resolution(error)
    }
}

impl From<CollapsedBorderMetricError> for CollapsedBorderLoweringError {
    fn from(error: CollapsedBorderMetricError) -> Self {
        Self::Metrics(error)
    }
}

fn table_border_sides(
    computed: &ComputedValues,
    axes: FlowAxes,
    font_size: f32,
) -> TableBorderSides<ComputedColor> {
    TableBorderSides {
        inline_start: physical_table_border(computed, axes.inline_start(), font_size),
        inline_end: physical_table_border(computed, axes.inline_end(), font_size),
        block_start: physical_table_border(computed, axes.block_start(), font_size),
        block_end: physical_table_border(computed, axes.block_end(), font_size),
    }
}

fn physical_table_border(
    computed: &ComputedValues,
    side: PhysicalSide,
    font_size: f32,
) -> (TableBorderStyle, f32, ComputedColor) {
    let (style, width, color) = match side {
        PhysicalSide::Top => (
            computed.border_top_style,
            computed.border_top_width,
            computed.border_top_color.clone(),
        ),
        PhysicalSide::Right => (
            computed.border_right_style,
            computed.border_right_width,
            computed.border_right_color.clone(),
        ),
        PhysicalSide::Bottom => (
            computed.border_bottom_style,
            computed.border_bottom_width,
            computed.border_bottom_color.clone(),
        ),
        PhysicalSide::Left => (
            computed.border_left_style,
            computed.border_left_width,
            computed.border_left_color.clone(),
        ),
    };
    (
        table_border_style(style),
        border_width_px(style, width, font_size),
        color,
    )
}

fn table_border_style(style: BorderStyle) -> TableBorderStyle {
    match style {
        BorderStyle::None => TableBorderStyle::None,
        BorderStyle::Hidden => TableBorderStyle::Hidden,
        BorderStyle::Dotted => TableBorderStyle::Dotted,
        BorderStyle::Dashed => TableBorderStyle::Dashed,
        BorderStyle::Solid => TableBorderStyle::Solid,
        BorderStyle::Double => TableBorderStyle::Double,
        BorderStyle::Groove => TableBorderStyle::Groove,
        BorderStyle::Ridge => TableBorderStyle::Ridge,
        BorderStyle::Inset => TableBorderStyle::Inset,
        BorderStyle::Outset => TableBorderStyle::Outset,
    }
}

fn table_border_order(
    grid: &TableGrid,
    axes: FlowAxes,
    row: usize,
    column: usize,
) -> TableBorderOrderKey {
    let columns = grid.columns.len().max(1);
    let inline = match axes.direction {
        buckram::Direction::Ltr => column,
        buckram::Direction::Rtl => columns.saturating_sub(1).saturating_sub(column),
    };
    let order = row.saturating_mul(columns).saturating_add(inline);
    TableBorderOrderKey(u32::try_from(order).unwrap_or(u32::MAX))
}

pub(crate) fn table_cell_alignment(computed: &ComputedValues) -> TableCellAlignment {
    match computed.align_content.0.position {
        ContentPosition::Normal => {},
        ContentPosition::Baseline => return TableCellAlignment::Baseline,
        ContentPosition::Center | ContentPosition::SpaceAround | ContentPosition::SpaceEvenly => {
            return TableCellAlignment::Middle;
        },
        ContentPosition::End
        | ContentPosition::FlowEnd
        | ContentPosition::FlexEnd
        | ContentPosition::LastBaseline => return TableCellAlignment::Bottom,
        _ => return TableCellAlignment::Top,
    }
    match computed.vertical_align {
        VerticalAlign::Top => TableCellAlignment::Top,
        VerticalAlign::Middle => TableCellAlignment::Middle,
        VerticalAlign::Bottom => TableCellAlignment::Bottom,
        VerticalAlign::Baseline
        | VerticalAlign::Sub
        | VerticalAlign::Super
        | VerticalAlign::TextTop
        | VerticalAlign::TextBottom
        | VerticalAlign::MiddleWithBaseline
        | VerticalAlign::Length(_) => TableCellAlignment::Baseline,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use buckram::{
        BoxGeneration, BoxOrigin, BoxTreeInput, CssBoxTree, Direction, DisplayInside,
        DisplayOutside, DisplayRole, InternalTableRole, PositioningScheme, TableGridInputs,
        WritingMode, generate_box_tree,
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

    fn k4b_grid() -> TableGrid {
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
            vec![
                node(
                    2,
                    InternalTableRole::ColumnGroup,
                    vec![
                        node(3, InternalTableRole::Column, vec![]),
                        node(4, InternalTableRole::Column, vec![]),
                    ],
                ),
                node(
                    5,
                    InternalTableRole::RowGroup,
                    vec![node(
                        6,
                        InternalTableRole::Row,
                        vec![
                            node(7, InternalTableRole::Cell, vec![]),
                            node(8, InternalTableRole::Cell, vec![]),
                        ],
                    )],
                ),
            ],
        )]);
        let table = tree.principal_box(1).expect("table grid");
        TableGrid::from_box_tree(&tree, table, &TableGridInputs::default())
    }

    #[test]
    fn collapsed_border_lowering_maps_physical_sides_once_and_reverses_only_the_rtl_tie() {
        let mut computed = ComputedValues::default();
        computed.border_top_style = BorderStyle::Dotted;
        computed.border_top_width = "1px".parse().expect("top width");
        computed.border_top_color = "red".parse().expect("top color");
        computed.border_right_style = BorderStyle::Dashed;
        computed.border_right_width = "2px".parse().expect("right width");
        computed.border_right_color = "green".parse().expect("right color");
        computed.border_bottom_style = BorderStyle::Double;
        computed.border_bottom_width = "3px".parse().expect("bottom width");
        computed.border_bottom_color = "blue".parse().expect("bottom color");
        computed.border_left_style = BorderStyle::Solid;
        computed.border_left_width = "4px".parse().expect("left width");
        computed.border_left_color = "black".parse().expect("left color");

        let horizontal = table_border_sides(&computed, FlowAxes::HORIZONTAL_LTR, 16.0);
        assert_eq!(horizontal.inline_start.0, TableBorderStyle::Solid);
        assert_eq!(horizontal.inline_start.1, 4.0);
        assert_eq!(horizontal.inline_start.2.to_srgb8(), Some((0, 0, 0, 255)));
        assert_eq!(horizontal.block_start.0, TableBorderStyle::Dotted);

        let vertical = table_border_sides(
            &computed,
            FlowAxes::new(WritingMode::VerticalRl, Direction::Ltr),
            16.0,
        );
        assert_eq!(vertical.inline_start.0, TableBorderStyle::Dotted);
        assert_eq!(vertical.block_start.0, TableBorderStyle::Dashed);

        let grid = k4b_grid();
        let order = |axes, column| table_border_order(&grid, axes, 0, column);
        let ltr = FlowAxes::HORIZONTAL_LTR;
        let rtl = FlowAxes::new(WritingMode::HorizontalTb, Direction::Rtl);
        assert!(order(ltr, 0) < order(ltr, 1));
        assert!(order(rtl, 1) < order(rtl, 0));
    }

    #[test]
    fn vertical_align_collapses_to_the_four_table_cell_behaviors() {
        let mut computed = ComputedValues::default();
        for (value, expected) in [
            ("top", TableCellAlignment::Top),
            ("middle", TableCellAlignment::Middle),
            ("bottom", TableCellAlignment::Bottom),
            ("baseline", TableCellAlignment::Baseline),
            ("sub", TableCellAlignment::Baseline),
            ("super", TableCellAlignment::Baseline),
            ("text-top", TableCellAlignment::Baseline),
            ("text-bottom", TableCellAlignment::Baseline),
            ("12px", TableCellAlignment::Baseline),
            ("40%", TableCellAlignment::Baseline),
        ] {
            computed.vertical_align = value.parse().expect(value);
            assert_eq!(table_cell_alignment(&computed), expected, "{value}");
        }
    }
}
