use crate::{
    BoxId,
    table::{
        TableAlignment, TableBlockConstraint, TableBlockSizingInput, TableCellBlockStyle,
        TableCellFormatter, TableCellLayoutOutput, TableFragments, TableRowLayoutError,
        TableRowSizing, align_table_cells, apply_baseline_row_minima, emit_table_fragments,
        format_table_cells, measure_single_span_rows, resolve_percentage_block_sizes,
        size_table_rows,
    },
};

#[derive(Clone, Debug, PartialEq)]
pub struct TableBlockLayout {
    pub sizing: TableRowSizing,
    pub alignment: TableAlignment,
    pub cell_outputs: Vec<(BoxId, TableCellLayoutOutput)>,
    pub relaid_out: Vec<BoxId>,
    pub fragments: TableFragments,
}

pub fn layout_table_block(
    input: &TableBlockSizingInput<'_>,
    cell_styles: &[TableCellBlockStyle],
    row_constraints: &[TableBlockConstraint],
    inline_spacing: f32,
    resolved_offsets_of: impl FnMut(usize, BoxId) -> f32,
    formatter: &mut impl TableCellFormatter,
) -> Result<TableBlockLayout, TableRowLayoutError> {
    let mut cell_outputs =
        format_table_cells(input, inline_spacing, resolved_offsets_of, formatter)?;
    let mut measures =
        measure_single_span_rows(input, cell_styles, &cell_outputs, row_constraints)?;
    apply_baseline_row_minima(input, cell_styles, &cell_outputs, &mut measures)?;
    let first_pass = size_table_rows(input, &measures, cell_styles, &cell_outputs)?;
    let percentage = resolve_percentage_block_sizes(
        input,
        &first_pass,
        &measures,
        cell_styles,
        &mut cell_outputs,
        row_constraints,
        formatter,
    )?;
    let alignment = align_table_cells(
        input,
        &percentage.sizing,
        cell_styles,
        &cell_outputs,
        inline_spacing,
    )?;
    let fragments = emit_table_fragments(
        input,
        &percentage.sizing,
        &alignment,
        &cell_outputs,
        inline_spacing,
    )?;
    Ok(TableBlockLayout {
        sizing: percentage.sizing,
        alignment,
        cell_outputs,
        relaid_out: percentage.relaid_out,
        fragments,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Baselines, BoxGeneration, BoxOrigin, BoxTreeInput, CssBoxTree, DisplayInside,
        DisplayOutside, DisplayRole, FlowAxes, InternalTableRole, IntrinsicSizes, LogicalRect,
        PositioningScheme, generate_box_tree,
        table::{
            AffineLengthPercentage, CaptionMinContribution, FragmentDraftTree,
            TableBlockBorderMetrics, TableCellAlignment, TableCellLayoutInput, TableCellLayoutPass,
            TableFragmentRole, TableGrid, TableGridInputs, TableInlineBorderMetrics,
            TableInlineConstraints, TableInlineSizingInput, TableInlineSizingResult,
            TableSeparatedBlockMetrics, TableSeparatedBorderMetrics, TableTrackVisibility,
        },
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

    fn leaf(id: u8, role: InternalTableRole) -> BoxTreeInput<u8> {
        BoxTreeInput::new(
            BoxOrigin::Element(id),
            table_role(role),
            FlowAxes::HORIZONTAL_LTR,
            PositioningScheme::Static,
            false,
            vec![],
        )
    }

    fn grid(rows: &[&[u8]]) -> TableGrid {
        let row_inputs = rows
            .iter()
            .enumerate()
            .map(|(index, cells)| {
                BoxTreeInput::new(
                    BoxOrigin::Element(100 + index as u8),
                    table_role(InternalTableRole::Row),
                    FlowAxes::HORIZONTAL_LTR,
                    PositioningScheme::Static,
                    false,
                    cells
                        .iter()
                        .map(|id| leaf(*id, InternalTableRole::Cell))
                        .collect(),
                )
            })
            .collect::<Vec<_>>();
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
            vec![BoxTreeInput::new(
                BoxOrigin::Element(90),
                table_role(InternalTableRole::RowGroup),
                FlowAxes::HORIZONTAL_LTR,
                PositioningScheme::Static,
                false,
                row_inputs,
            )],
        )]);
        TableGrid::from_box_tree(
            &tree,
            tree.principal_box(1).expect("table grid"),
            &TableGridInputs::default(),
        )
    }

    fn inline_result(grid: &TableGrid, columns: Vec<f32>) -> TableInlineSizingResult {
        let total: f32 = columns.iter().sum();
        let sizing = TableInlineSizingInput {
            grid,
            available_inline_size: Some(total),
            table_constraints: TableInlineConstraints::default(),
            border_metrics: TableInlineBorderMetrics::Separated(
                TableSeparatedBorderMetrics::default(),
            ),
            caption_min: CaptionMinContribution::NoCaption,
            track_visibility: TableTrackVisibility::all_visible(grid),
        };
        TableInlineSizingResult::new(
            &sizing,
            IntrinsicSizes::new(total, total).expect("intrinsic pair"),
            total,
            total,
            columns,
        )
        .expect("reconciled inline result")
    }

    fn px(value: f32) -> TableBlockConstraint {
        TableBlockConstraint::Value(AffineLengthPercentage::px(value))
    }

    fn percent(fraction: f32) -> TableBlockConstraint {
        TableBlockConstraint::Value(
            AffineLengthPercentage::new(0.0, fraction).expect("percentage constraint"),
        )
    }

    struct ScriptedFormatter {
        cells: Vec<(f32, Option<f32>)>,
        second_pass: f32,
        requests: Vec<TableCellLayoutInput>,
    }

    impl TableCellFormatter for ScriptedFormatter {
        fn format_cell(
            &mut self,
            input: TableCellLayoutInput,
        ) -> Result<TableCellLayoutOutput, TableRowLayoutError> {
            self.requests.push(input);
            let index = self
                .requests
                .iter()
                .filter(|request| request.pass == TableCellLayoutPass::Measure)
                .position(|request| request.box_id == input.box_id)
                .unwrap_or(0);
            let (content, baseline) = self.cells.get(index).copied().unwrap_or((10.0, None));
            let content = match input.pass {
                TableCellLayoutPass::Measure => content,
                TableCellLayoutPass::ResolvePercentages { .. } => self.second_pass,
            };
            Ok(TableCellLayoutOutput {
                content_block_size: content,
                border_box_min_block_size: 0.0,
                baselines: Baselines::new(baseline, baseline)
                    .unwrap_or(Baselines::synthesized_from_block_end(content)),
                overflow: LogicalRect::default(),
                fragments: FragmentDraftTree::default(),
            })
        }
    }

    struct Case {
        grid: TableGrid,
        inline: TableInlineSizingResult,
    }

    impl Case {
        fn new(rows: &[&[u8]], columns: Vec<f32>) -> Self {
            let grid = grid(rows);
            let inline = inline_result(&grid, columns);
            Self { grid, inline }
        }

        fn input(&self, table_constraint: TableBlockConstraint) -> TableBlockSizingInput<'_> {
            TableBlockSizingInput {
                grid: &self.grid,
                inline: &self.inline,
                table_constraint,
                table_box_sizing: crate::TableBoxSizing::BorderBox,
                row_group_constraints: &[],
                border_metrics: TableBlockBorderMetrics::Separated(
                    TableSeparatedBlockMetrics::default(),
                ),
                available_block_size: None,
                track_visibility: TableTrackVisibility::all_visible(&self.grid),
            }
        }
    }

    #[test]
    fn baseline_minima_reach_row_sizing() {
        let case = Case::new(&[&[3, 4]], vec![100.0, 100.0]);
        let input = case.input(TableBlockConstraint::Auto);
        let styles = vec![TableCellBlockStyle::default(); 2];
        let mut formatter = ScriptedFormatter {
            cells: vec![(50.0, Some(10.0)), (40.0, Some(30.0))],
            second_pass: 0.0,
            requests: Vec::new(),
        };
        let layout = layout_table_block(
            &input,
            &styles,
            &[TableBlockConstraint::Auto],
            0.0,
            |_, _| 0.0,
            &mut formatter,
        )
        .expect("table block layout");

        assert!(
            (layout.sizing.row_sizes[0] - 70.0).abs() < 0.05,
            "{layout:?}"
        );
        assert!((layout.alignment.rows[0].baseline - 30.0).abs() < 0.05);
        let row = layout
            .fragments
            .with_role(TableFragmentRole::Row)
            .next()
            .expect("row fragment");
        assert!((row.rect.block_size - 70.0).abs() < 0.05, "{row:?}");
    }

    #[test]
    fn alignment_and_fragments_read_the_percentage_pass() {
        let case = Case::new(&[&[3], &[4]], vec![100.0]);
        let input = case.input(px(300.0));
        let styles = vec![
            TableCellBlockStyle {
                alignment: TableCellAlignment::Bottom,
                ..TableCellBlockStyle::default()
            };
            2
        ];
        let mut formatter = ScriptedFormatter {
            cells: vec![(10.0, None), (10.0, None)],
            second_pass: 10.0,
            requests: Vec::new(),
        };
        let layout = layout_table_block(
            &input,
            &styles,
            &[percent(0.6), TableBlockConstraint::Auto],
            0.0,
            |_, _| 0.0,
            &mut formatter,
        )
        .expect("table block layout");

        assert!(
            (layout.sizing.row_sizes[0] - 180.0).abs() < 0.05,
            "{:?}",
            layout.sizing
        );
        assert!(
            (layout.alignment.cells[0].content_block_offset - 170.0).abs() < 0.05,
            "{:?}",
            layout.alignment.cells[0]
        );
        let row = layout
            .fragments
            .with_role(TableFragmentRole::Row)
            .next()
            .expect("row fragment");
        assert!((row.rect.block_size - 180.0).abs() < 0.05, "{row:?}");
    }

    #[test]
    fn a_relaid_out_cell_returns_its_second_pass_output() {
        let case = Case::new(&[&[3]], vec![100.0]);
        let input = case.input(px(200.0));
        let styles = vec![TableCellBlockStyle {
            percentage_dependent_contents: true,
            ..TableCellBlockStyle::default()
        }];
        let mut formatter = ScriptedFormatter {
            cells: vec![(10.0, None)],
            second_pass: 40.0,
            requests: Vec::new(),
        };
        let layout = layout_table_block(
            &input,
            &styles,
            &[TableBlockConstraint::Auto],
            0.0,
            |_, _| 0.0,
            &mut formatter,
        )
        .expect("table block layout");

        assert_eq!(layout.relaid_out.len(), 1);
        assert!(
            (layout.cell_outputs[0].1.content_block_size - 40.0).abs() < 0.05,
            "the first-pass output must be replaced: {:?}",
            layout.cell_outputs[0].1
        );
        assert!((layout.sizing.used_table_block_size - 200.0).abs() < 0.05);
    }

    fn interop_case(
        table: TableBlockConstraint,
        block_spacing: f32,
        rows: &[(TableBlockConstraint, TableBlockConstraint, f32)],
    ) -> (Vec<f32>, f32) {
        let ids = (0..rows.len())
            .map(|i| vec![3u8 + i as u8])
            .collect::<Vec<_>>();
        let refs = ids.iter().map(Vec::as_slice).collect::<Vec<_>>();
        let case = Case::new(&refs, vec![100.0]);
        let mut input = case.input(table);
        input.border_metrics = TableBlockBorderMetrics::Separated(TableSeparatedBlockMetrics {
            table_offset_start: 0.0,
            table_offset_end: 0.0,
            block_spacing,
        });
        let styles = rows
            .iter()
            .map(|(_, cell, _)| TableCellBlockStyle {
                specified: *cell,
                ..TableCellBlockStyle::default()
            })
            .collect::<Vec<_>>();
        let constraints = rows.iter().map(|(row, _, _)| *row).collect::<Vec<_>>();
        let mut formatter = ScriptedFormatter {
            cells: rows
                .iter()
                .map(|(_, _, content)| (*content, None))
                .collect(),
            second_pass: 0.0,
            requests: Vec::new(),
        };
        let layout = layout_table_block(
            &input,
            &styles,
            &constraints,
            0.0,
            |_, _| 0.0,
            &mut formatter,
        )
        .expect("table block layout");
        (layout.sizing.row_sizes, layout.sizing.used_table_block_size)
    }

    #[test]
    fn percentage_growth_fits_back_into_a_definite_table_height() {
        let auto = TableBlockConstraint::Auto;

        let (rows, table) = interop_case(
            px(100.0),
            0.0,
            &[(px(50.0), percent(1.0), 0.0), (px(50.0), percent(1.0), 0.0)],
        );
        assert_eq!(rows, vec![50.0, 50.0], "Q1");
        assert_eq!(table, 100.0, "Q1 table");

        let (rows, _) = interop_case(px(300.0), 0.0, &[(px(50.0), percent(1.0), 0.0)]);
        assert_eq!(rows, vec![300.0], "Q2");

        let (rows, _) = interop_case(auto, 0.0, &[(px(80.0), percent(0.5), 0.0)]);
        assert_eq!(rows, vec![80.0], "Q3");

        let (rows, _) = interop_case(
            px(300.0),
            0.0,
            &[(auto, percent(0.5), 20.0), (auto, auto, 40.0)],
        );
        assert_eq!(rows, vec![150.0, 150.0], "Q4");

        let (rows, _) = interop_case(
            px(400.0),
            0.0,
            &[(px(20.0), percent(0.5), 0.0), (auto, auto, 30.0)],
        );
        assert_eq!(rows, vec![200.0, 200.0], "Q5");

        let (rows, _) = interop_case(
            px(200.0),
            0.0,
            &[(percent(0.25), percent(1.0), 0.0), (auto, auto, 10.0)],
        );
        assert_eq!(rows, vec![190.0, 10.0], "Q6");

        let (rows, table) = interop_case(px(200.0), 10.0, &[(px(60.0), percent(1.0), 0.0)]);
        assert_eq!(rows, vec![180.0], "Q7");
        assert_eq!(table, 200.0, "Q7 table");
    }

    #[test]
    fn a_table_with_no_rows_keeps_its_own_block_size() {
        let case = Case::new(&[], vec![]);
        let input = case.input(px(100.0));
        let mut formatter = ScriptedFormatter {
            cells: Vec::new(),
            second_pass: 0.0,
            requests: Vec::new(),
        };
        let layout = layout_table_block(&input, &[], &[], 0.0, |_, _| 0.0, &mut formatter)
            .expect("an empty table lays out");
        assert!(layout.sizing.row_sizes.is_empty());
        assert_eq!(layout.sizing.used_table_block_size, 100.0);
        let grid = layout
            .fragments
            .grid()
            .expect("the grid still emits a fragment");
        assert_eq!(grid.rect.block_size, 100.0);
    }

    #[test]
    fn the_tables_own_box_sizing_decides_what_its_height_measures() {
        let case = Case::new(&[], vec![]);
        let padded = TableBlockBorderMetrics::Separated(TableSeparatedBlockMetrics {
            table_offset_start: 0.0,
            table_offset_end: 35.0,
            block_spacing: 0.0,
        });
        let mut formatter = ScriptedFormatter {
            cells: Vec::new(),
            second_pass: 0.0,
            requests: Vec::new(),
        };

        let mut content_box = case.input(px(65.0));
        content_box.border_metrics = padded;
        content_box.table_box_sizing = crate::TableBoxSizing::ContentBox;
        let layout = layout_table_block(&content_box, &[], &[], 0.0, |_, _| 0.0, &mut formatter)
            .expect("content-box table");
        assert_eq!(
            layout.sizing.used_table_block_size, 100.0,
            "a content-box height sits inside the padding"
        );

        let mut border_box = case.input(px(65.0));
        border_box.border_metrics = padded;
        border_box.table_box_sizing = crate::TableBoxSizing::BorderBox;
        let layout = layout_table_block(&border_box, &[], &[], 0.0, |_, _| 0.0, &mut formatter)
            .expect("border-box table");
        assert_eq!(
            layout.sizing.used_table_block_size, 65.0,
            "a border-box height already contains the padding"
        );
    }
}
