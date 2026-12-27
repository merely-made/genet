use crate::table::sample::{Sample, are_near, sizes};

#[track_caller]
fn assert_heights(cases: &[(&str, f32, &[f32])]) {
    for (source, table, expected) in cases {
        let (_, block) = Sample::block(source).layout();
        let heights = sizes(&block.rows);
        assert!(
            are_near(&heights, expected) && (block.used_block_size - table).abs() < 0.05,
            "{source}\n  gives {} with {heights:?}, Chromium {table} with {expected:?}",
            block.used_block_size
        );
    }
}

#[test]
fn a_row_is_as_high_as_its_highest_cell() {
    assert_heights(&[
        (
            "table / row / cell has 10 / cell has 30 / row / cell has 20",
            50.0,
            &[30.0, 20.0],
        ),
        (
            "table spacing 5 / row / cell has 10 / row 40 / cell has 20",
            65.0,
            &[10.0, 40.0],
        ),
        (
            "table / row / cell 20 pad 3 has 10 / cell has 10",
            26.0,
            &[26.0],
        ),
        (
            "table / row / cell 20 pad 3 border-box has 10 / cell has 10",
            20.0,
            &[20.0],
        ),
        (
            "table edge 2 pad 3 spacing 5 / row / cell has 10",
            30.0,
            &[10.0],
        ),
    ]);
}

#[test]
fn percentage_rows_grow_first_up_to_their_part_of_the_group() {
    assert_heights(&[
        (
            "table / body 60 / row 80% / cell has 6 / row / cell has 30 / row 80% / cell has 6",
            60.0,
            &[21.75, 30.0, 8.25],
        ),
        (
            "table 200 / row 100% / cell has 10 / row 100% / cell has 20",
            200.0,
            &[180.0, 20.0],
        ),
        (
            "table 150 spacing 4 / row 80% / cell has 30 / row 100% / cell has 10 / \
             row 80% / cell has 20",
            150.0,
            &[90.64, 23.36, 20.0],
        ),
        (
            "table 200 / row 80% / cell has 14 / row 25% / cell",
            200.0,
            &[160.0, 40.0],
        ),
        (
            "table 100 / row 100% / cell has 10 / row 25% / cell has 20 / row 10% / cell has 10",
            100.0,
            &[70.0, 20.0, 10.0],
        ),
    ]);
}

#[test]
fn the_tables_height_goes_to_groups_and_then_to_their_rows() {
    assert_heights(&[
        (
            "table 150 / body / row / cell has 28 / body / body / row 80% / cell has 10 / \
             row 80% / cell has 14 / body / row 80% / cell has 14 / row 10% / cell has 30 / \
             row 100% / cell",
            150.0,
            &[43.75, 23.5, 14.0, 35.19, 30.0, 3.56],
        ),
        (
            "table 100 / body 60 / row / cell has 10 / body / row / cell has 10",
            100.0,
            &[60.0, 40.0],
        ),
        (
            "table 100 / head / row / cell has 10 / body / row / cell has 10",
            100.0,
            &[10.0, 90.0],
        ),
        ("table 100 / row / cell / row / cell", 100.0, &[50.0, 50.0]),
        (
            "table 100 / row / cell / row / cell has 10",
            100.0,
            &[0.0, 100.0],
        ),
        (
            "table 100 / row 20 / cell has 10 / row / cell has 10",
            100.0,
            &[20.0, 80.0],
        ),
    ]);
}

#[test]
fn rows_without_columns_leave_the_spacing_out_of_their_heights() {
    assert_heights(&[
        ("table spacing 10 / row 20 / row 5", 25.0, &[20.0, 5.0]),
        ("table 60 spacing 10 / row / row", 60.0, &[15.0, 15.0]),
        (
            "table 100 spacing 10 / row 20 / row 5",
            100.0,
            &[56.0, 14.0],
        ),
        (
            "table 100 spacing 10 / body / row / body / row",
            100.0,
            &[35.0, 35.0],
        ),
        (
            "table 60 spacing 10 / col 20 / row / row",
            60.0,
            &[15.0, 15.0],
        ),
    ]);
}

#[test]
fn a_table_keeps_to_its_height_limits() {
    let row = "/ row / cell has 30";
    for (table, expected) in [
        ("table 100 max 50", 50.0),
        ("table 100 max 20", 30.0),
        ("table min 60", 60.0),
        ("table 40 min 60", 60.0),
        ("table 50 edge 5", 60.0),
        ("table 50 edge 5 border-box", 50.0),
    ] {
        let (_, block) = Sample::block(&format!("{table} {row}")).layout();
        assert_eq!(block.used_block_size, expected, "{table}");
    }
}

#[test]
fn a_spanning_cell_grows_its_rows_but_not_its_groups_share() {
    assert_heights(&[
        (
            "table min 120 / head / row / cell tall 3 has 40 / cell / row / cell has 10 / row / \
             cell has 30 / foot / row / cell tall 2 has 60 / cell has 14 / row / cell has 10",
            135.0,
            &[0.0, 18.75, 56.25, 35.0, 25.0],
        ),
        (
            "table 50 / head / row / cell has 10 / foot / row / cell tall 3 has 40 / cell has 10 / \
             row / cell has 10 / row / cell has 10",
            52.5,
            &[12.5, 13.33, 13.33, 13.33],
        ),
        (
            "table 60 / body / row / cell tall 2 60 has 30 / cell / row / cell / foot / row / \
             cell has 30 / cell has 10 / row / cell / cell",
            90.0,
            &[0.0, 60.0, 30.0, 0.0],
        ),
        (
            "table min 120 / row / cell tall 2 60 / cell has 30 / row / cell has 20 / row / \
             cell has 10 / cell has 14",
            120.0,
            &[58.38, 38.92, 22.7],
        ),
        (
            "table spacing 10 / row / cell tall 2 has 60 / cell has 10 / row / cell has 10",
            80.0,
            &[25.0, 25.0],
        ),
    ]);
}

#[test]
fn cells_line_up_on_their_baselines() {
    for (source, rows, offsets) in [
        (
            "table / row / cell has 14 baseline / cell has 10 on 8",
            &[16.0][..],
            [0.0, 6.0],
        ),
        (
            "table / row / cell 30 baseline / cell has 10 on 8",
            &[30.0],
            [0.0, 0.0],
        ),
        (
            "table / row / cell tall 2 has 34 baseline / cell has 10 on 8 / row / cell has 10",
            &[36.0, 10.0],
            [0.0, 26.0],
        ),
        (
            "table / row / cell has 10 on 20 / cell has 14 on 14",
            &[20.0],
            [0.0, 6.0],
        ),
        (
            "table / row / cell has 0 on 20 / cell has 0 on 30",
            &[10.0],
            [10.0, 0.0],
        ),
        (
            "table / row 40 / cell has 20 middle / cell has 10 bottom",
            &[40.0],
            [10.0, 30.0],
        ),
    ] {
        let (_, block) = Sample::block(source).layout();
        let placed = [block.cells[0].content_offset, block.cells[1].content_offset];
        assert!(
            are_near(&sizes(&block.rows), rows) && are_near(&placed, &offsets),
            "{source}\n  gives {:?} and {placed:?}",
            sizes(&block.rows)
        );
    }
}

#[test]
fn a_table_has_the_baselines_of_its_first_and_last_row() {
    let baselines = |source: &str| {
        let (_, block) = Sample::block(source).layout();
        (block.baselines.first, block.baselines.last)
    };
    assert_eq!(
        baselines("table spacing 2 / row / cell has 10 on 8 / row / cell has 10 on 8"),
        (Some(10.0), Some(22.0))
    );
    assert_eq!(
        baselines("table / row / cell has 10"),
        (Some(10.0), Some(10.0))
    );
    assert_eq!(baselines("table"), (None, None));
}

#[test]
fn collapsed_rows_take_their_spacing_along() {
    let (_, block) = Sample::block(
        "table spacing 5 / row / cell has 10 / row hidden / cell has 20 / row / cell has 30",
    )
    .layout();
    assert_eq!(sizes(&block.rows), [10.0, 0.0, 30.0]);
    assert_eq!(block.used_block_size, 55.0);
}
