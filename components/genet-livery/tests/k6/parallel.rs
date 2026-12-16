// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn pieces(f: &Fixture, id: &str) -> Vec<(f32, f32, f32, f32)> {
    f.fragments_of(f.only_box(id))
        .into_iter()
        .map(rect)
        .collect()
}

#[test]
fn forced_edges_beat_avoidance_and_propagate_through_nested_blocks() {
    for (left, right) in [
        ("column", "avoid"),
        ("avoid", "column"),
        ("column", "column"),
    ] {
        let f = Fixture::new(&format!(
            "<body style='margin:0'><div style='{COLUMNS}'>
        <div style='break-inside:avoid'><div id='a' style='height:20px;break-after:{left}'></div>
        <div><div id='b' style='height:30px;break-before:{right}'></div></div></div></div>"
        ));
        assert_eq!(pieces(&f, "a"), [(0., 0., 100., 20.)]);
        assert_eq!(pieces(&f, "b"), [(120., 0., 100., 30.)]);
    }
}

#[test]
fn forced_breaks_do_not_leak_through_a_spanner() {
    let f = Fixture::new(&format!(
        "<body style='margin:0'><div style='{COLUMNS}'>
        <div style='height:20px;break-after:column'></div>
        <div id='b' style='height:30px'></div>
        <div id='span' style='column-span:all;height:10px'></div>
        <div id='c' style='height:12px'></div></div>"
    ));
    assert_eq!(pieces(&f, "b"), [(120., 0., 100., 30.)]);
    assert_eq!(pieces(&f, "span"), [(0., 30., 220., 10.)]);
    assert_eq!(pieces(&f, "c"), [(0., 40., 100., 12.)]);
}

#[test]
fn static_anchor_in_later_column_is_projected_once() {
    let f = Fixture::new(&format!(
        "<body style='margin:0'><div style='{COLUMNS}'>
        <div style='height:100px'></div><div style='height:15px'></div>
        <div id='popup' style='position:absolute;width:12px;height:50px'></div>
        <div id='sibling' style='height:15px'></div></div>"
    ));
    assert_eq!(pieces(&f, "sibling"), [(120., 15., 100., 15.)]);
    assert_eq!(pieces(&f, "popup"), [(120., 15., 12., 50.)]);
}

#[test]
fn independent_float_overlaps_the_band_in_both_tracks() {
    let f = Fixture::new(&format!(
        "<body style='margin:0'><div style='{COLUMNS}'>
        <div id='float' style='float:left;width:30px;height:200px'></div>
        <div id='band' style='height:200px'></div></div>"
    ));
    assert_eq!(
        pieces(&f, "float"),
        [(0., 0., 30., 100.), (120., 0., 30., 100.)]
    );
    assert_eq!(
        pieces(&f, "band"),
        [(0., 0., 100., 100.), (120., 0., 100., 100.)]
    );
    for x in [0., 120.] {
        assert_eq!(f.session.hit_test(x + 10., 15.), Some(f.node("float")));
        assert_eq!(f.session.hit_test(x + 55., 15.), Some(f.node("band")));
    }
}

#[test]
fn repeated_rows_keep_their_grid_piece_and_cell_identity() {
    let f = Fixture::new(&table_html());
    for (id, y, h) in [
        ("head-cell", 0., 20.),
        ("body", 20., 60.),
        ("foot-cell", 80., 20.),
    ] {
        assert_eq!(
            pieces(&f, id),
            [(0., y, 100., h), (120., y, 100., h)],
            "{id}"
        );
        let fragments = f.fragments_of(f.only_box(id));
        assert_ne!(fragments[0].fragmentainer(), fragments[1].fragmentainer());
    }
    assert_eq!(pieces(&f, "cell3"), [(120., 20., 100., 30.)]);
}

#[test]
fn split_rowspans_resume_content_but_group_markers_repeat() {
    let f=Fixture::new(&format!("<body style='margin:0'><div style='{COLUMNS}'>
        <table style='width:100px;border-spacing:0;border-collapse:collapse'>
        <thead><tr><td colspan=2 style='height:20px;padding:0;vertical-align:top'><div id='headmark' style='height:8px;background:green'></div></td></tr></thead>
        <tbody><tr>
            <td rowspan='4' id='rows' style='width:50px;padding:0;vertical-align:top'>
            <div id='upper' style='height:60px;background:green'></div>
            <div id='lower' style='height:60px;background:blue'></div></td>
            <td style='height:30px;padding:0'></td>
        </tr><tr><td style='height:30px;padding:0'></td></tr>
        <tr><td style='height:30px;padding:0'></td></tr>
        <tr><td style='height:30px;padding:0'></td></tr></tbody>
        <tfoot><tr><td colspan=2 style='height:20px;padding:0;vertical-align:top'><div id='footmark' style='height:8px;background:green'></div></td></tr></tfoot>
        </table></div>"));
    for (id, y) in [("headmark", 0.), ("footmark", 80.)] {
        assert_eq!(
            pieces(&f, id),
            [(0., y, 100., 8.), (120., y, 100., 8.)],
            "{id}"
        );
    }
    assert_eq!(pieces(&f, "rows").len(), 2);
    for (id, x) in [("upper", 0.), ("lower", 120.)] {
        let rects = pieces(&f, id);
        assert_eq!(rects.len(), 1, "{id}");
        assert_eq!((rects[0].0, rects[0].1, rects[0].3), (x, 20., 60.));
        assert_eq!(f.session.hit_test(x + 5., 55.), Some(f.node(id)));
    }
}

#[test]
fn vertical_forced_breaks_follow_the_logical_track_progression() {
    for (mode, x) in [("vertical-rl", 75.), ("vertical-lr", 0.)] {
        let f=Fixture::new(&format!("<body style='margin:0'><div style='writing-mode:{mode};width:100px;height:220px;columns:2;column-gap:20px;column-fill:auto'>
            <div style='width:15px'></div><div id='b' style='break-before:column;width:25px'></div></div>"));
        assert_eq!(pieces(&f, "b"), [(x, 120., 25., 100.)]);
    }
}

#[test]
fn repeated_colored_cell_backgrounds_paint_each_retained_instance() {
    let html = table_html().replace("<thead", "<thead style='background:#0f0'");
    let mut f = Fixture::new(&html);
    let frame = f.session.frame(800, 600).expect("repaint");
    let green = frame
        .commands()
        .iter()
        .filter_map(|cmd| {
            let PaintCmd::DrawRect(r) = cmd else {
                return None;
            };
            (r.color.r == 0.0 && r.color.g == 1.0 && r.color.b == 0.0)
                .then_some((r.placement.bounds.min.x, r.placement.bounds.min.y))
        })
        .collect::<Vec<_>>();
    assert_eq!(green, [(0., 0.), (120., 0.)]);
}

#[test]
fn caption_precedes_the_table_once_and_mixed_rows_take_the_remainder() {
    let html = table_html()
        .replace(
            "<thead",
            "<caption id='cap' style='height:10px'></caption><thead",
        )
        .replace(
            "id='cell1' style='height:30px",
            "id='cell1' style='height:20px",
        );
    let f = Fixture::new(&html);
    let cap = pieces(&f, "cap");
    assert_eq!(cap, [(0., 0., 100., 10.)]);
    assert_eq!(
        pieces(&f, "head-cell"),
        [(0., 10., 100., 20.), (120., 0., 100., 20.)]
    );
    assert_eq!(pieces(&f, "cell3"), [(120., 20., 100., 30.)]);
    assert_eq!(
        pieces(&f, "foot-cell"),
        [(0., 80., 100., 20.), (120., 80., 100., 20.)]
    );
}

#[test]
fn oversize_rows_still_advance_to_later_rows() {
    let html = table_html().replace(
        "id='cell1' style='height:30px",
        "id='cell1' style='height:260px",
    );
    let f = Fixture::new(&html);
    let first = pieces(&f, "cell1");
    assert_eq!(first.iter().map(|r| r.3).sum::<f32>(), 260.);
    assert!(pieces(&f, "cell4")[0].0 > first[0].0);
}

#[test]
fn float_phase_preserves_later_equal_z_positioned_siblings() {
    let f=Fixture::new(&format!("<body style='margin:0'><div style='{COLUMNS}'>
       <div id='early' style='float:left;width:30px;height:50px;position:relative;z-index:1;background:#0f0'></div>
       <div id='late' style='position:relative;z-index:1;height:50px;background:#00f'></div>
       <div style='height:100px'></div></div>"));
    assert_eq!(f.session.hit_test(6., 10.), Some(f.node("late")));
}
