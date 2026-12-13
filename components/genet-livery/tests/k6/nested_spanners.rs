// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use netrender::vello_backends::{CpuSession, SparseResourceLimits};
use paint_list_render::translate_paint_list;

fn pieces(f: &Fixture, id: &str) -> Vec<(f32, f32, f32, f32)> {
    f.fragments_of(f.only_box(id))
        .into_iter()
        .map(rect)
        .collect()
}

#[test]
fn promoted_spanner_resumes_the_same_ancestor_boxes_and_uses_full_width() {
    let f = Fixture::new(
        "<body style='margin:0'><div id='cols' style='width:220px;columns:2;column-gap:20px'>
        <div id='wrapper'><div id='sub'>
         <div style='height:80px;background:blue'></div>
         <div id='span' style='column-span:all;height:20px;margin:0 10%;background:red'></div>
         <div style='height:80px;background:green'></div>
        </div></div></div>",
    );
    assert_eq!(pieces(&f, "cols"), [(0., 0., 220., 100.)]);
    assert_eq!(pieces(&f, "span"), [(22., 40., 176., 20.)]);
    let owner = f.fragments_of(f.only_box("cols"))[0];
    let span = f.fragments_of(f.only_box("span"))[0];
    assert_eq!(span.containing_fragment(), Some(owner.id()));
    assert_eq!(f.session.hit_test(110., 48.), Some(f.node("span")));
    assert_eq!(f.session.hit_test(110., 75.), Some(f.node("cols")));
    for id in ["wrapper", "sub"] {
        assert_eq!(
            pieces(&f, id),
            [
                (0., 0., 100., 40.),
                (120., 0., 100., 40.),
                (0., 60., 100., 40.),
                (120., 60., 100., 40.)
            ],
            "{id}"
        );
        let parts = f.fragments_of(f.only_box(id));
        assert!(matches!(
            parts[1].continuation,
            Some(buckram::BreakToken::ColumnSpanner)
        ));
        assert!(parts[3].continuation.is_none());
        assert!(
            parts.iter().all(|piece| piece.fragmentation_context()
                == owner.owned_fragmentation_context().unwrap())
        );
    }
}

#[test]
fn block_in_inline_keeps_the_inline_on_either_side_of_the_break() {
    let f = Fixture::new(
        "<body style='margin:0'><div style='width:200px;columns:2;column-gap:0;line-height:20px'>
        <div id='wrap'><span>before<br>two<span id='span' style='display:block;column-span:all;height:10px'></span>after<br>four</span></div>
        </div>",
    );
    assert_eq!(pieces(&f, "span"), [(0., 20., 200., 10.)]);
    for (word, x, y) in [
        ("before", 0., 0.),
        ("two", 100., 0.),
        ("after", 0., 30.),
        ("four", 100., 30.),
    ] {
        let ([actual_x, actual_y], _) = f.session.text_target(word).expect(word);
        assert!(
            (x..x + 100.).contains(&actual_x) && (y..y + 20.).contains(&actual_y),
            "{word}: {actual_x}, {actual_y}"
        );
    }
}

#[test]
fn span_cannot_escape_a_formatting_or_fixed_position_containing_block() {
    for barrier in [
        "display:flow-root",
        "overflow:hidden",
        "transform:translateX(0px)",
        "contain:layout",
    ] {
        let f = Fixture::new(&format!(
            "<body style='margin:0'><div style='width:220px;columns:2;column-gap:20px;height:60px;column-fill:auto'>
             <div style='{barrier}'><div><div id='span' style='column-span:all;height:10px'></div></div></div></div>"
        ));
        assert_eq!(pieces(&f, "span"), [(0., 0., 100., 10.)], "{barrier}");
    }
}

#[test]
fn promoted_span_slices_edges_and_preserves_margin_boundaries() {
    let f = Fixture::new(
        "<body style='margin:0'><div style='width:200px;columns:1;column-gap:0'>
         <div id='wrap' style='margin:7px 10px 8px;border:4px solid blue;padding:3px'>
          <div style='height:20px'></div>
          <div id='span' style='column-span:all;height:10px;margin:5px 0 6px'></div>
          <div style='height:15px'></div>
         </div></div><div id='after' style='height:1px'></div>",
    );
    assert_eq!(
        pieces(&f, "wrap"),
        [(10., 7., 180., 27.), (10., 55., 180., 22.)]
    );
    assert_eq!(pieces(&f, "span"), [(0., 39., 200., 10.)]);
    assert_eq!(pieces(&f, "after")[0].1, 85.);
    let chain = f.two_column_chain("wrap");
    assert!(!chain[0].decoration_edges()[2]);
    assert!(!chain[1].decoration_edges()[0]);
}

#[test]
fn tall_inner_set_resumes_in_another_outer_piece_and_paints_only_its_own_range() {
    let mut f = Fixture::new(
        "<body style='margin:0'><div style='width:400px;height:60px;columns:2;column-gap:0;column-fill:auto'>
        <div id='inner' style='columns:2;column-gap:0'>
        <div id='before' style='height:160px;background:#0f0'></div>
        <div id='span' style='column-span:all;height:20px;background:red'></div>
        <div id='after' style='height:40px;background:blue'></div>
        </div></div>",
    );
    let chain = f.two_column_chain("inner");
    for (index, expected) in [(0, 2), (1, 4)] {
        let context = f
            .layout()
            .fragments()
            .fragmentation_context(chain[index].owned_fragmentation_context().unwrap())
            .unwrap();
        assert_eq!(context.fragmentainers().len(), expected);
    }
    assert_eq!(
        pieces(&f, "before"),
        [
            (0., 0., 100., 60.),
            (100., 0., 100., 60.),
            (200., 0., 100., 20.),
            (300., 0., 100., 20.)
        ]
    );
    assert_eq!(pieces(&f, "span"), [(200., 20., 200., 20.)]);
    assert_eq!(
        pieces(&f, "after"),
        [(200., 40., 100., 20.), (300., 40., 100., 20.)]
    );
    assert_eq!(f.session.hit_test(350., 15.), Some(f.node("before")));
    assert_eq!(f.session.hit_test(350., 30.), Some(f.node("span")));
    let scene = translate_paint_list(&f.session.frame(800, 600).unwrap()).unwrap();
    let mut cpu = CpuSession::new(SparseResourceLimits::default());
    let pixels = cpu.render(&scene).unwrap();
    for y in 0..60 {
        for x in 0..400 {
            let expected = if x < 200 || y < 20 {
                [0, 255, 0, 255]
            } else if y < 40 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            };
            let offset = (y * 800 + x) * 4;
            assert_eq!(
                &pixels.data_as_u8_slice()[offset..offset + 4],
                &expected,
                "{x},{y}"
            );
        }
    }
}

#[test]
fn tall_set_after_a_spanner_advances_only_by_complete_shaped_lines() {
    let f = Fixture::new(
        "<body style='margin:0'><div style='width:400px;height:65px;columns:2;column-gap:0;column-fill:auto'>
        <div id='inner' style='columns:2;column-gap:0;line-height:20px'>
        <div id='span' style='column-span:all;height:20px'></div>
        <div id='lines'>one<br>two<br>three<br>four<br>five<br>six<br>seven<br>eight</div>
        </div></div>",
    );
    assert_eq!(pieces(&f, "span"), [(0., 0., 200., 20.)]);
    for (index, word) in [
        "one", "two", "three", "four", "five", "six", "seven", "eight",
    ]
    .into_iter()
    .enumerate()
    {
        let ([tx, ty], _) = f.session.text_target(word).expect(word);
        let x = 100. * (index / 2) as f32;
        let y = if index < 4 { 20. } else { 0. } + 20. * (index % 2) as f32;
        assert!(
            (x..x + 100.).contains(&tx) && (y..y + 20.).contains(&ty),
            "{word}: {tx}, {ty}"
        );
    }
}

#[test]
fn promoted_spanner_and_resumed_sets_follow_the_logical_axes() {
    for (mode, first, second, spanner) in
        [("vertical-rl", 0., 40., 20.), ("vertical-lr", 0., 0., 20.)]
    {
        let f = Fixture::new(&format!(
          "<body style='margin:0'><div style='writing-mode:{mode};width:60px;height:400px;columns:2;column-gap:0;column-fill:auto'>
           <div style='columns:2;column-gap:0'><div>
           <div id='before' style='width:160px'></div>
           <div id='span' style='column-span:all;width:20px'></div>
           <div id='after' style='width:40px'></div>
           </div></div></div>"
        ));
        assert_eq!(
            pieces(&f, "before"),
            [
                (first, 0., 60., 100.),
                (first, 100., 60., 100.),
                (second, 200., 20., 100.),
                (second, 300., 20., 100.)
            ],
            "{mode}"
        );
        assert_eq!(pieces(&f, "span"), [(spanner, 200., 20., 200.)], "{mode}");
    }
}

#[test]
fn adjacent_promoted_spanners_collapse_only_their_adjoining_margins() {
    let f = Fixture::new(
        "<body style='margin:0'><div style='width:220px;columns:2;column-gap:20px'>
         <div><div style='height:20px'></div>
          <div id='a' style='column-span:all;height:10px;margin-bottom:8px'></div>
          <div id='b' style='column-span:all;height:10px;margin-top:5px'></div>
          <div style='height:20px'></div>
         </div></div>",
    );
    assert_eq!(pieces(&f, "a"), [(0., 10., 220., 10.)]);
    assert_eq!(pieces(&f, "b"), [(0., 28., 220., 10.)]);
}

#[test]
fn a_short_line_does_not_make_an_explicit_block_size_indivisible() {
    let f = Fixture::new(
        "<body style='margin:0;line-height:20px'>
         <div style='width:220px;columns:2;column-gap:20px'>
           <div id='standalone' style='height:120px'>alone</div>
         </div>
         <div style='width:220px;columns:2;column-gap:20px'>
           <div id='before' style='height:120px'>before</div>
           <div style='column-span:all;height:10px'></div>
           <div id='after' style='height:120px'>after</div>
         </div>",
    );
    for (id, y) in [("standalone", 0.), ("before", 60.), ("after", 130.)] {
        assert_eq!(
            pieces(&f, id),
            [(0., y, 100., 60.), (120., y, 100., 60.)],
            "{id}"
        );
    }
}

#[test]
fn resumed_set_uses_the_remainder_after_an_outer_sibling() {
    let f = Fixture::new(
        "<body style='margin:0'><div style='width:400px;height:80px;columns:2;column-gap:0;column-fill:auto'>
        <div style='height:30px'></div>
        <div id='inner' style='columns:2;column-gap:0'>
          <div id='before' style='height:180px'></div>
          <div id='span' style='column-span:all;height:20px'></div>
        </div></div>",
    );
    assert_eq!(
        pieces(&f, "inner"),
        [(0., 30., 200., 50.), (200., 0., 200., 60.)]
    );
    assert_eq!(
        pieces(&f, "before"),
        [
            (0., 30., 100., 50.),
            (100., 30., 100., 50.),
            (200., 0., 100., 40.),
            (300., 0., 100., 40.)
        ]
    );
    assert_eq!(pieces(&f, "span"), [(200., 40., 200., 20.)]);
}
