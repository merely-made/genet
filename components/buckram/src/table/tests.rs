use std::collections::HashMap;

use super::*;
use crate::{
    BlockDimensions, BlockSizeValue, BlockStyle, BoxGeneration, BoxOrigin, BoxTreeInput, Direction,
    DisplayInside, DisplayOutside, DisplayRole, FlowAxes, FlowLength, PerAxis, PhysicalSides,
    PositioningScheme, WritingMode, generate_box_tree,
};

use sample::Sample;

fn table_role(role: InternalTableRole) -> DisplayRole {
    DisplayRole {
        generation: BoxGeneration::Normal,
        outside: None,
        inside: None,
        list_item: false,
        internal_table: Some(role),
    }
}

fn table(children: Vec<BoxTreeInput<u8>>) -> CssBoxTree<u8> {
    generate_box_tree([BoxTreeInput::new(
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
        children,
    )])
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

fn grid(tree: &CssBoxTree<u8>) -> BoxId {
    tree.principal_box(1).expect("table grid")
}

#[test]
fn simple_rows_fill_next_unoccupied_slots() {
    let tree = table(vec![node(
        2,
        InternalTableRole::RowGroup,
        vec![
            node(
                3,
                InternalTableRole::Row,
                vec![
                    node(4, InternalTableRole::Cell, vec![]),
                    node(5, InternalTableRole::Cell, vec![]),
                ],
            ),
            node(
                6,
                InternalTableRole::Row,
                vec![
                    node(7, InternalTableRole::Cell, vec![]),
                    node(8, InternalTableRole::Cell, vec![]),
                ],
            ),
        ],
    )]);
    let grid = TableGrid::from_box_tree(&tree, grid(&tree), &TableGridInputs::default());

    assert_eq!(grid.rows.len(), 2);
    assert_eq!(grid.columns.len(), 2);
    assert_eq!(
        grid.cells
            .iter()
            .map(|cell| (cell.row, cell.column))
            .collect::<Vec<_>>(),
        vec![(0, 0), (0, 1), (1, 0), (1, 1)]
    );
}

#[test]
fn spans_grow_columns_and_occupy_later_rows() {
    let tree = table(vec![node(
        2,
        InternalTableRole::RowGroup,
        vec![
            node(
                3,
                InternalTableRole::Row,
                vec![
                    node(4, InternalTableRole::Cell, vec![]),
                    node(5, InternalTableRole::Cell, vec![]),
                ],
            ),
            node(
                6,
                InternalTableRole::Row,
                vec![node(7, InternalTableRole::Cell, vec![])],
            ),
        ],
    )]);
    let mut inputs = TableGridInputs::default();
    inputs.set_cell(
        tree.principal_box(4).unwrap(),
        TableCellInput {
            column_span: 2,
            row_span: TableRowSpan::Count(2),
            ..TableCellInput::default()
        },
    );
    let grid = TableGrid::from_box_tree(&tree, grid(&tree), &inputs);

    assert_eq!(grid.columns.len(), 3);
    assert_eq!(
        grid.cells
            .iter()
            .map(|cell| (cell.row, cell.column, cell.row_span, cell.column_span))
            .collect::<Vec<_>>(),
        vec![(0, 0, 2, 2), (0, 2, 1, 1), (1, 2, 1, 1)]
    );
}

#[test]
fn zero_rowspan_reaches_the_end_of_its_group() {
    let tree = table(vec![node(
        2,
        InternalTableRole::RowGroup,
        vec![
            node(
                3,
                InternalTableRole::Row,
                vec![node(4, InternalTableRole::Cell, vec![])],
            ),
            node(
                5,
                InternalTableRole::Row,
                vec![node(6, InternalTableRole::Cell, vec![])],
            ),
            node(
                7,
                InternalTableRole::Row,
                vec![node(8, InternalTableRole::Cell, vec![])],
            ),
        ],
    )]);
    let mut inputs = TableGridInputs::default();
    inputs.set_cell(
        tree.principal_box(4).unwrap(),
        TableCellInput {
            column_span: 1,
            row_span: TableRowSpan::ToEndOfGroup,
            ..TableCellInput::default()
        },
    );
    let grid = TableGrid::from_box_tree(&tree, grid(&tree), &inputs);

    assert_eq!(grid.cells[0].row_span, 3);
    assert_eq!(
        grid.cells
            .iter()
            .map(|cell| cell.column)
            .collect::<Vec<_>>(),
        vec![0, 1, 1]
    );
}

#[test]
fn duplicate_cell_input_is_an_explicit_overlap_error() {
    let tree = table(vec![node(
        2,
        InternalTableRole::RowGroup,
        vec![node(
            3,
            InternalTableRole::Row,
            vec![node(4, InternalTableRole::Cell, vec![])],
        )],
    )]);
    let cell = tree.principal_box(4).unwrap();
    let mut inputs = TableGridInputs::default();
    inputs.set_cell(cell, TableCellInput::default());
    inputs.set_cell(cell, TableCellInput::default());
    let grid = TableGrid::from_box_tree(&tree, grid(&tree), &inputs);

    assert_eq!(
        grid.errors,
        vec![TableGridError::OverlappingCellInput { source: cell }]
    );
}

#[test]
fn explicit_columns_and_column_groups_do_not_create_cells() {
    let tree = table(vec![
        node(
            2,
            InternalTableRole::ColumnGroup,
            vec![node(3, InternalTableRole::Column, vec![])],
        ),
        node(4, InternalTableRole::Column, vec![]),
        node(
            5,
            InternalTableRole::RowGroup,
            vec![node(
                6,
                InternalTableRole::Row,
                vec![node(7, InternalTableRole::Cell, vec![])],
            )],
        ),
    ]);
    let mut inputs = TableGridInputs::default();
    inputs.set_column(tree.principal_box(3).unwrap(), TableTrackInput { span: 2 });
    let grid = TableGrid::from_box_tree(&tree, grid(&tree), &inputs);

    assert_eq!(grid.column_groups.len(), 1);
    assert_eq!(grid.columns.len(), 3);
    assert_eq!(grid.cells.len(), 1);
    assert!(grid.columns.iter().all(|column| column.source.is_some()));
}

#[test]
fn header_body_footer_tracks_follow_table_order_without_rewriting_sources() {
    let tree = table(vec![
        node(
            2,
            InternalTableRole::FooterGroup,
            vec![node(
                3,
                InternalTableRole::Row,
                vec![node(4, InternalTableRole::Cell, vec![])],
            )],
        ),
        node(
            5,
            InternalTableRole::RowGroup,
            vec![node(
                6,
                InternalTableRole::Row,
                vec![node(7, InternalTableRole::Cell, vec![])],
            )],
        ),
        node(
            8,
            InternalTableRole::HeaderGroup,
            vec![node(
                9,
                InternalTableRole::Row,
                vec![node(10, InternalTableRole::Cell, vec![])],
            )],
        ),
    ]);
    let grid = TableGrid::from_box_tree(&tree, grid(&tree), &TableGridInputs::default());

    assert_eq!(
        grid.row_groups
            .iter()
            .map(|group| group.kind)
            .collect::<Vec<_>>(),
        vec![
            TableTrackGroupKind::Header,
            TableTrackGroupKind::Body,
            TableTrackGroupKind::Footer,
        ]
    );
    assert_eq!(
        grid.cells
            .iter()
            .map(|cell| tree.origin_node(cell.source))
            .collect::<Vec<_>>(),
        vec![Some(10), Some(7), Some(4)]
    );
}

#[test]
fn positioned_table_parts_become_blocks_in_cells_of_their_own() {
    let positioned = |id, role, positioning, children| {
        let mut part = node(id, role, children);
        part.positioning = positioning;
        part
    };
    let tree = table(vec![
        node(
            2,
            InternalTableRole::RowGroup,
            vec![node(
                3,
                InternalTableRole::Row,
                vec![
                    node(4, InternalTableRole::Cell, vec![]),
                    positioned(
                        5,
                        InternalTableRole::Cell,
                        PositioningScheme::Absolute,
                        vec![],
                    ),
                    positioned(
                        6,
                        InternalTableRole::Row,
                        PositioningScheme::Fixed,
                        vec![node(7, InternalTableRole::Cell, vec![])],
                    ),
                ],
            )],
        ),
        positioned(
            8,
            InternalTableRole::RowGroup,
            PositioningScheme::Absolute,
            vec![],
        ),
    ]);
    let grid = TableGrid::from_box_tree(&tree, grid(&tree), &TableGridInputs::default());
    let principal = |id| tree.principal_box(id).expect("principal box");
    let parent = |id| tree[principal(id)].parent().expect("parent");

    assert_eq!(
        (grid.row_groups.len(), grid.rows.len(), grid.columns.len()),
        (2, 2, 2)
    );
    assert_eq!(
        grid.cells
            .iter()
            .map(|cell| cell.source)
            .collect::<Vec<_>>(),
        [principal(4), parent(5), parent(8)]
    );
    assert_eq!(parent(5), parent(6));
    for id in [5, 6, 8] {
        assert_eq!(tree[principal(id)].display, DisplayRole::BLOCK_FLOW);
    }
}

fn part_names(sample: &Sample, role: TableFragmentRole) -> Vec<(u32, f32, f32)> {
    let (_, block) = sample.layout();
    block
        .fragments
        .with_role(role)
        .map(|fragment| {
            let rect = fragment.rect;
            (
                sample.names[&fragment.box_id],
                rect.inline_start,
                rect.inline_size,
            )
        })
        .collect()
}

#[test]
fn a_cell_starts_at_the_first_free_slot_even_if_its_span_is_partly_taken() {
    let places = |source: &str| {
        let grid = Sample::inline(source).grid;
        let cells = grid.cells.iter();
        let places = cells
            .map(|cell| (cell.row, cell.column, cell.column_span))
            .collect::<Vec<_>>();
        (places, grid.columns.len())
    };
    assert_eq!(
        places("table / row / cell / cell tall 2 / cell / row / cell wide 2"),
        (vec![(0, 0, 1), (0, 1, 1), (0, 2, 1), (1, 0, 2)], 3)
    );
    assert_eq!(
        places("table / row / cell / cell tall 2 / cell / row / cell wide 2 / cell"),
        (
            vec![(0, 0, 1), (0, 1, 1), (0, 2, 1), (1, 0, 2), (1, 2, 1)],
            3
        )
    );
    assert_eq!(
        places("table / row / cell tall 2 / cell / row / cell / cell"),
        (vec![(0, 0, 1), (0, 1, 1), (1, 1, 1), (1, 2, 1)], 3)
    );
}

#[test]
fn every_cell_lies_on_the_tracks_it_starts_in() {
    let sample = Sample::inline(
        "table / group / col 20 / col wide 2 20 / col 20 / \
         body / row / cell wide 2 / cell / cell tall 2 / row / cell",
    );
    let (_, block) = sample.layout();
    let parts = block.fragments.fragments();
    let name = |at: usize| sample.names[&parts[at].box_id];
    let on_track = block.fragments.cells_by_track();
    let tracks = on_track
        .iter()
        .enumerate()
        .filter(|(_, cells)| !cells.is_empty())
        .map(|(track, cells)| (name(track), cells.iter().map(|cell| name(*cell)).collect()))
        .collect::<HashMap<u32, Vec<u32>>>();
    assert_eq!(
        tracks,
        HashMap::from([
            (1, vec![7, 8, 9, 11]),
            (2, vec![7, 11]),
            (3, vec![8]),
            (4, vec![9]),
            (5, vec![7, 8, 9, 11]),
            (6, vec![7, 8, 9]),
            (10, vec![11]),
        ])
    );
}

#[test]
fn only_the_first_header_and_footer_change_places() {
    let sample = Sample::inline(
        "table / foot / row / cell / head / row / cell / body / row / cell / \
         head / row / cell / foot / row / cell",
    );
    let order = sample
        .grid
        .cells
        .iter()
        .map(|cell| sample.names[&cell.source])
        .collect::<Vec<_>>();
    assert_eq!(order, [6, 9, 12, 15, 3]);
}

#[test]
fn bare_rows_share_one_group() {
    let sample = Sample::inline("table / row / cell / row / cell / row / cell");
    let groups = &sample.grid.row_groups;
    assert_eq!(groups.len(), 1);
    assert_eq!((groups[0].start, groups[0].span), (0, 3));
}

#[test]
fn a_column_has_one_rectangle_for_all_it_spans() {
    let sample = Sample::inline(
        "table spacing 5 / col wide 2 20 / col 30 / row / cell / cell / cell / cell",
    );
    assert_eq!(
        part_names(&sample, TableFragmentRole::Column),
        [(1, 5.0, 45.0), (2, 55.0, 30.0)]
    );
}

#[test]
fn a_group_without_columns_is_drawn_once() {
    let sample =
        Sample::inline("table / group wide 2 20 / group / col 30 / row / cell / cell / cell");
    assert_eq!(
        part_names(&sample, TableFragmentRole::ColumnGroup),
        [(1, 0.0, 40.0), (2, 40.0, 30.0)]
    );
    assert_eq!(
        part_names(&sample, TableFragmentRole::Column),
        [(3, 40.0, 30.0)]
    );
}

#[test]
fn rows_reach_over_the_columns_and_not_over_the_spacing_around_them() {
    let sample = Sample::inline("table spacing 5 edge 2 / row / cell 20 / cell 30");
    let (columns, block) = sample.layout();
    assert_eq!(columns.used_inline_size, 69.0);
    let row = block
        .fragments
        .with_role(TableFragmentRole::Row)
        .next()
        .expect("a row");
    assert_eq!((row.rect.inline_start, row.rect.inline_size), (7.0, 55.0));
}

#[test]
fn rows_without_columns_fill_the_table() {
    let rows = |source: &str| part_names(&Sample::inline(source), TableFragmentRole::Row);
    assert_eq!(
        rows("table 60 spacing 5 edge 2 pad 3 / row / row"),
        [(1, 5.0, 60.0), (2, 5.0, 60.0)]
    );
    assert_eq!(rows("table 60 spacing 5 / col / row"), [(2, 0.0, 60.0)]);
    assert_eq!(rows("table 60 spacing 5 / col 1 / row"), [(2, 5.0, 50.0)]);
}

#[test]
fn contents_that_follow_the_height_are_laid_out_again() {
    let sample = Sample::block("table 100 / row / cell pad 5 has 20 follows / cell has 40");
    let columns = sample.columns(None);
    let mut asked = Vec::new();
    let block = layout_table_block(
        &sample.grid,
        &sample.styles,
        &columns,
        PerAxis::default(),
        |request| {
            asked.push((request.cell, request.content_block_size));
            TableCellOutput {
                content_block_size: request
                    .content_block_size
                    .unwrap_or(sample.outputs[request.cell].content_block_size),
                ..TableCellOutput::default()
            }
        },
    );

    assert_eq!(asked, [(0, None), (1, None), (0, Some(90.0))]);
    assert_eq!(block.used_block_size, 100.0);
    assert_eq!(block.cells[0].content_offset, 0.0);
}

#[test]
fn an_axis_takes_its_sizes_and_sides_from_the_flow() {
    let length = |px, percentage| BlockSizeValue::Length(FlowLength::new(px, percentage));
    let style = BlockStyle {
        size: BlockDimensions::new(length(10.0, 0.0), length(0.0, 0.5)),
        min_size: BlockDimensions::new(length(10.0, 0.5), BlockSizeValue::MinContent),
        padding: PhysicalSides {
            top: 1.0,
            right: 2.0,
            bottom: 3.0,
            left: 4.0,
        }
        .map(FlowLength::px),
        ..BlockStyle::default()
    };
    let in_flow = |writing_mode, direction| {
        let axes = TableAxisStyle::of(&style, FlowAxes::new(writing_mode, direction));
        let sides = |axis: TableAxisStyle| (axis.edge(0.0).start, axis.edge(0.0).end);
        (axes, sides(axes.inline), sides(axes.block))
    };

    let (axes, inline, block) = in_flow(WritingMode::HorizontalTb, Direction::Rtl);
    assert_eq!((inline, block), ((2.0, 4.0), (1.0, 3.0)));
    assert_eq!(axes.inline.preferred, length(10.0, 0.0));
    assert_eq!(axes.inline.minimum, BlockSizeValue::Auto);
    assert_eq!(axes.block.preferred, length(0.0, 0.5));

    let (axes, inline, block) = in_flow(WritingMode::VerticalRl, Direction::Ltr);
    assert_eq!((inline, block), ((1.0, 3.0), (2.0, 4.0)));
    assert_eq!(axes.inline.minimum, BlockSizeValue::MinContent);
    assert_eq!(axes.block.preferred, length(10.0, 0.0));

    let nonlinear = BlockStyle {
        has_nonlinear_lengths: true,
        ..style
    };
    let axes = TableAxisStyle::of(&nonlinear, FlowAxes::HORIZONTAL_LTR);
    assert_eq!(axes.inline.preferred, length(10.0, 0.0));
    assert_eq!(axes.block.preferred, BlockSizeValue::Auto);
}
