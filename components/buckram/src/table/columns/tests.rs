use crate::table::sample::{Sample, are_near, sizes};

#[track_caller]
fn assert_widths(cases: &[(&str, &[f32])]) {
    for (source, expected) in cases {
        let columns = Sample::inline(source).columns(Some(800.0));
        let widths = sizes(&columns.tracks);
        assert!(
            are_near(&widths, expected),
            "{source}\n  gives {widths:?}, Chromium {expected:?}"
        );
    }
}

#[track_caller]
fn assert_table_width(source: &str, expected: f32) {
    let used = Sample::inline(source).columns(Some(800.0)).used_inline_size;
    assert!(
        (used - expected).abs() < 0.05,
        "{source}\n  gives {used}, Chromium {expected}"
    );
}

#[test]
fn a_fixed_table_reads_its_columns_and_then_its_first_row() {
    assert_widths(&[
        (
            "table fixed 200 / row / cell 60 max 45 / cell",
            &[45.0, 155.0],
        ),
        (
            "table fixed 200 / row / cell 20 min 45 / cell",
            &[20.0, 180.0],
        ),
        (
            "table fixed 200 / row / cell min 45 / cell",
            &[100.0, 100.0],
        ),
        (
            "table fixed 200 / row / cell max 45 / cell",
            &[100.0, 100.0],
        ),
        (
            "table fixed 200 / row / cell 50% min 120 / cell",
            &[100.0, 100.0],
        ),
        (
            "table fixed 200 / row / cell 50% max 45 / cell",
            &[100.0, 100.0],
        ),
        (
            "table fixed 200 / row / cell 50% max 10% / cell",
            &[20.0, 180.0],
        ),
        (
            "table fixed 200 / col 20 min 45 / row / cell / cell",
            &[45.0, 155.0],
        ),
        (
            "table fixed 200 / col min 45 / row / cell / cell",
            &[100.0, 100.0],
        ),
        (
            "table fixed 200 / col 25% min 90 / row / cell / cell",
            &[90.0, 110.0],
        ),
        (
            "table fixed 200 / col 50% max 10% / row / cell / cell",
            &[20.0, 180.0],
        ),
        (
            "table fixed 200 / row / cell / cell / row / cell 60 / cell",
            &[100.0, 100.0],
        ),
    ]);
}

#[test]
fn a_column_decides_before_the_cell_below_it() {
    assert_widths(&[
        (
            "table fixed 200 / col 60 / row / cell 90 / cell",
            &[60.0, 140.0],
        ),
        (
            "table fixed 200 / col 25% / row / cell 90 / cell",
            &[50.0, 150.0],
        ),
        (
            "table fixed 200 / col 60 / row / cell 50% / cell",
            &[60.0, 140.0],
        ),
        (
            "table fixed 200 / col 25% / row / cell 50% / cell",
            &[100.0, 100.0],
        ),
        (
            "table fixed 200 / col min 45 / row / cell 20 / cell",
            &[45.0, 155.0],
        ),
        (
            "table fixed 200 / col 0 / row / cell 50% / cell",
            &[0.0, 200.0],
        ),
    ]);
}

#[test]
fn a_spanning_cell_shares_its_width_in_a_fixed_table() {
    assert_widths(&[
        (
            "table fixed 200 / row / cell wide 2 60 min 90 / cell",
            &[30.0, 30.0, 140.0],
        ),
        (
            "table fixed 200 / row / cell wide 2 60 pad 3 / cell",
            &[33.0, 33.0, 134.0],
        ),
        (
            "table fixed 200 / row / cell wide 2 min 90 / cell",
            &[66.67, 66.67, 66.67],
        ),
        (
            "table fixed 10 / row / cell wide 2 60 / cell",
            &[30.0, 30.0, 0.0],
        ),
        (
            "table fixed 10 spacing 4 / row / cell wide 2 60 pad 3 / cell",
            &[31.0, 31.0, 0.0],
        ),
    ]);
    assert_table_width(
        "table fixed 10 spacing 4 / row / cell wide 2 60 pad 3 / cell",
        78.0,
    );
}

#[test]
fn fixed_percentages_share_what_the_lengths_leave() {
    assert_widths(&[
        (
            "table fixed 200 / row / cell 10% / cell 30 / cell 20%",
            &[20.0, 140.0, 40.0],
        ),
        (
            "table fixed 300 / row / cell 20 / cell 10 / cell 10%",
            &[180.0, 90.0, 30.0],
        ),
        ("table fixed 100 / row / cell 80% / cell 80%", &[50.0, 50.0]),
        (
            "table fixed 100 / row / cell 80% / cell 80% / cell 60",
            &[20.0, 20.0, 60.0],
        ),
        (
            "table fixed 100 / row / cell 60 / cell 60 / cell 60",
            &[60.0, 60.0, 60.0],
        ),
        (
            "table fixed 136 / row / cell 50% pad 6 / cell 30% pad 6 / cell 20% pad 6",
            &[63.26, 41.75, 30.99],
        ),
        (
            "table fixed 200 / row / cell 50% pad 15 / cell",
            &[130.0, 70.0],
        ),
        (
            "table fixed 200 / row / cell 50% pad 15 border-box / cell",
            &[100.0, 100.0],
        ),
    ]);
}

#[test]
fn a_fixed_table_never_gets_narrower_than_its_lengths() {
    assert_widths(&[
        (
            "table fixed 10 / row / cell 20 pad 3 / cell pad 3",
            &[26.0, 0.0],
        ),
        ("table fixed 10 / row / cell 50% pad 3 / cell", &[10.0, 0.0]),
        (
            "table fixed 10 / row / cell 80% min 45 / cell 20",
            &[0.0, 20.0],
        ),
        (
            "table fixed 10 / col min 45 / row / cell / cell",
            &[22.5, 22.5],
        ),
        (
            "table fixed 10 / col 25% min 45 / row / cell / cell",
            &[45.0, 0.0],
        ),
        (
            "table fixed 10 / group wide 2 45 / row / cell / cell",
            &[45.0, 45.0],
        ),
        (
            "table fixed 10 / group wide 2 min 45 / row / cell / cell",
            &[45.0, 45.0],
        ),
    ]);
}

#[test]
fn a_column_group_only_hands_a_length_to_its_columns() {
    assert_widths(&[
        ("table / group 60 / col / row / cell / cell", &[60.0, 10.0]),
        (
            "table / group 60 / col 20 / row / cell / cell",
            &[20.0, 10.0],
        ),
        (
            "table / group 60 / col 25% / row / cell / cell",
            &[60.0, 180.0],
        ),
        (
            "table 200 / group 60 / col 25% / row / cell / cell",
            &[50.0, 150.0],
        ),
        (
            "table 200 / group 60 / col min 90 / row / cell / cell",
            &[90.0, 110.0],
        ),
        (
            "table / group 60 max 30 / col / row / cell / cell",
            &[60.0, 10.0],
        ),
        (
            "table / group min 60 / col / row / cell / cell",
            &[10.0, 10.0],
        ),
        (
            "table 200 / group 25% / col / row / cell / cell",
            &[100.0, 100.0],
        ),
        (
            "table fixed 200 / group 60 / col / row / cell / cell",
            &[100.0, 100.0],
        ),
    ]);
}

#[test]
fn a_column_group_without_columns_styles_its_own() {
    assert_widths(&[
        ("table 200 / group 25% / row / cell / cell", &[50.0, 150.0]),
        (
            "table 200 / group wide 2 25% / row / cell / cell / cell",
            &[50.0, 50.0, 100.0],
        ),
        (
            "table fixed 200 / group wide 2 60 / row / cell / cell / cell",
            &[60.0, 60.0, 80.0],
        ),
        (
            "table / group wide 3 25% / row / cell",
            &[13.33, 13.33, 13.33],
        ),
    ]);
}

#[test]
fn a_length_on_a_cell_is_not_a_minimum() {
    assert_widths(&[
        ("table / row / cell 60 max 30 / cell", &[30.0, 10.0]),
        ("table 30 / row / cell 60 / cell", &[20.0, 10.0]),
        ("table 30 / row / cell 60 keeps / cell", &[60.0, 10.0]),
        ("table / col min 90 / row / cell 20 / cell", &[90.0, 10.0]),
    ]);
}

#[test]
fn automatic_columns_share_the_table_by_their_contents() {
    assert_widths(&[
        (
            "table / row / cell has 10 to 30 / cell 40% has 20",
            &[30.0, 20.0],
        ),
        (
            "table 400 / row / cell has 0 / cell / cell has 10 to 30",
            &[0.0, 100.0, 300.0],
        ),
        ("table 200 / row / cell 50% pad 15 / cell", &[100.0, 100.0]),
        (
            "table / row / cell wide 2 5 has 30 to 50 / row / cell min 20 has 20 to 30 / \
             cell 15 min 20 has 20 / row",
            &[30.0, 20.0],
        ),
        (
            "table 25% / row / cell has 10 to 30 / cell has 20 to 30 / cell 90 has 0 / \
             cell has 0 / row / cell 15 has 20 / cell wide 2 has 30 to 50 / cell 35 has 20 to 30",
            &[20.0, 55.0, 90.0, 35.0],
        ),
        (
            "table edge 3 pad 2 / col 60% / col 60% / col 15 / col 25% / row / \
             cell has 30 to 50 / cell wide 2 has 0 / row / cell has 10 to 30 / cell / \
             cell has 20 to 30",
            &[462.17, 307.83, 20.0, 0.0],
        ),
        (
            "table edge 3 pad 2 / group 35 / col / col / group 60 / col / col / row / \
             cell wide 2 has 0 / row / cell 25% has 20 to 30",
            &[51.67, 35.0, 60.0, 60.0],
        ),
    ]);
}

#[test]
fn a_spanning_cell_shares_out_what_its_columns_lack() {
    assert_widths(&[
        (
            "table 75 / col / col wide 2 10% / row / cell wide 3 90",
            &[60.0, 7.5, 7.5],
        ),
        (
            "table 300 min 180 / group 60 / col / group 90 / col / col / row / \
             cell wide 3 has 30 to 50",
            &[75.0, 112.5, 112.5],
        ),
        (
            "table 50% / row / cell has 0 / cell / cell / row / cell wide 2 has 20 / \
             cell has 10 to 30",
            &[0.0, 160.0, 240.0],
        ),
        (
            "table 10% spacing 4 / row / cell wide 2 / cell 0 has 10 to 30 / cell has 0 / row / \
             cell 90 has 0 / cell has 20 to 30 / cell wide 2 0 has 20 / row / \
             cell wide 2 has 20 to 30 / cell wide 2 5 has 0",
            &[24.0, 20.0, 10.0, 6.0],
        ),
        (
            "table edge 3 pad 2 / row / cell wide 2 60 has 30 to 50 / row / cell 0 has 0 / \
             cell min 45 has 0 / row / cell 15 has 30 to 50 / cell has 0",
            &[30.0, 45.0],
        ),
    ]);
}

#[test]
fn a_column_nobody_starts_in_takes_no_room() {
    assert_widths(&[
        (
            "table 10% / row / cell wide 2 / cell 60 has 0",
            &[20.0, 0.0, 60.0],
        ),
        (
            "table min 100 / row / cell has 20 to 30 / cell wide 2 / cell pad 3 has 20 to 30 / \
             row / cell wide 3 pad 3 has 30 to 50 / cell pad 3 has 20 / row / \
             cell wide 3 has 30 to 50 / cell pad 3 has 20",
            &[45.65, 15.22, 0.0, 39.13],
        ),
        (
            "table max 100 / row / cell wide 2 5 pad 3 has 10 to 30 / \
             cell wide 2 pad 3 has 10 to 30 / row / cell wide 2 10% has 30 to 50 / \
             cell wide 2 5 pad 3",
            &[30.0, 0.0, 70.0, 0.0],
        ),
        (
            "table / row / cell has 0 / cell wide 2 / row / cell 25% max 12 has 10 to 30 / \
             cell wide 2 has 30 to 50",
            &[16.67, 50.0, 0.0],
        ),
    ]);
    assert_table_width("table spacing 5 / col 20 / col 30 / col / row / cell", 65.0);
    assert_table_width(
        "table 180 spacing 4 / row / cell wide 2 has 20 / cell",
        180.0,
    );
}

#[test]
fn a_collapsed_column_leaves_the_others_as_they_are() {
    let source = "table 200 spacing 5 / col hidden / row / cell has 20 / cell has 20 / cell";
    let columns = Sample::inline(source).columns(Some(800.0));

    assert!(are_near(&sizes(&columns.tracks), &[0.0, 72.0, 36.0]));
    assert!(are_near(&sizes(&columns.uncollapsed), &[72.0, 72.0, 36.0]));
    assert_eq!(columns.used_inline_size, 123.0);
    assert_table_width(
        "table edge 2 spacing 5 / col wide 2 hidden / row / cell / cell",
        14.0,
    );
}

#[test]
fn a_cell_in_a_collapsed_column_keeps_its_line_width() {
    let sample = Sample::inline("table 200 / col hidden / row / cell pad 10% has 20 / cell has 20");
    let columns = sample.columns(Some(800.0));
    let content = |cell: usize| {
        columns.cell_content_size(&sample.grid.cells[cell], &sample.styles.cells[cell])
    };

    assert_eq!(columns.padding_basis(), 200.0);
    assert_eq!((content(0), content(1)), (60.0, 100.0));
}

#[test]
fn keywords_and_limits_size_the_table() {
    let row = "/ row / cell has 10 to 30 / cell has 20 to 60";
    for (table, expected) in [
        ("table", 90.0),
        ("table min-content", 30.0),
        ("table max-content", 90.0),
        ("table 20", 30.0),
        ("table 200 max 100", 100.0),
        ("table max 10", 30.0),
        ("table min 25%", 200.0),
        ("table 50% pad 5", 410.0),
        ("table 50% pad 5 border-box", 400.0),
    ] {
        assert_table_width(&format!("{table} {row}"), expected);
    }
}

#[test]
fn an_automatic_table_stops_at_its_container() {
    let sample = Sample::inline("table spacing 2 / row / cell has 10 to 300 / cell has 20 to 100");
    for (containing, expected) in [
        (None, 406.0),
        (Some(800.0), 406.0),
        (Some(200.0), 200.0),
        (Some(20.0), 36.0),
    ] {
        assert_eq!(sample.columns(containing).used_inline_size, expected);
    }
}

#[test]
fn a_table_contributes_its_sizes_without_percentages_of_its_container() {
    for (source, least, most) in [
        (
            "table / row / cell has 10 to 30 / cell has 20 to 60",
            30.0,
            90.0,
        ),
        (
            "table 50% / row / cell has 10 to 30 / cell has 20 to 60",
            30.0,
            90.0,
        ),
        (
            "table 50 / row / cell has 10 to 30 / cell has 20 to 60",
            50.0,
            50.0,
        ),
        (
            "table min 40 max 80 / row / cell has 10 to 30 / cell has 20 to 60",
            40.0,
            80.0,
        ),
        (
            "table / row / cell 25% has 10 to 30 / cell has 20 to 60",
            30.0,
            120.0,
        ),
    ] {
        let contribution = Sample::inline(source).columns(Some(800.0)).contribution;
        assert_eq!(
            (contribution.min_content, contribution.max_content),
            (least, most),
            "{source}"
        );
    }
}

#[test]
fn percentages_widen_a_table_whose_container_has_a_width() {
    let row = "/ row / cell 100% has 10 / cell has 10 to 20";
    for (table, percentages_widen, used, contribution) in [
        ("table spacing 2", true, 200.0, 1_000_006.0),
        ("table spacing 2", false, 36.0, 36.0),
        ("table spacing 2 max-content", true, 36.0, 36.0),
        ("table spacing 2 max max-content", true, 200.0, 1_000_006.0),
        ("table spacing 2 max max-content", false, 36.0, 36.0),
    ] {
        let mut sample = Sample::inline(&format!("{table} {row}"));
        sample.styles.percentages_widen = percentages_widen;
        let columns = sample.columns(Some(200.0));
        assert_eq!(
            (columns.used_inline_size, columns.contribution.max_content),
            (used, contribution),
            "{table}, {percentages_widen}"
        );
    }
}

#[test]
fn a_fixed_table_in_percent_asks_for_all_the_room_there_is() {
    for (source, used, contribution) in [
        ("table fixed 100% / row / cell has 10", 200.0, 1_000_000.0),
        ("table fixed 50%", 100.0, 1_000_000.0),
        ("table fixed 50 / row / cell has 10", 50.0, 50.0),
        ("table 100% / row / cell has 10", 200.0, 10.0),
    ] {
        let mut sample = Sample::inline(source);
        sample.styles.percentages_widen = false;
        let columns = sample.columns(Some(200.0));
        assert_eq!(
            (columns.used_inline_size, columns.contribution.max_content),
            (used, contribution),
            "{source}"
        );
    }
}

#[test]
fn a_wide_caption_widens_the_grid() {
    let sample = Sample::inline("table 50 / row / cell / cell");
    let columns =
        super::size_table_columns(&sample.grid, &sample.styles, &sample.contents, None, 80.0);
    assert_eq!(sizes(&columns.tracks), [40.0, 40.0]);
    assert_eq!(columns.contribution.min_content, 80.0);
}
