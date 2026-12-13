// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use netrender::vello_backends::{CpuSession, SparseResourceLimits};
use paint_list_render::translate_paint_list;

fn bounds(fixture: &Fixture, id: &str) -> [f32; 4] {
    fixture.session.fragment_rect(fixture.node(id)).expect(id)
}

#[test]
fn balanced_sets_share_a_context_but_not_rules_or_continuations() {
    let mut fixture = Fixture::new(
        "<body style='margin:0'><div id='cols' style='width:220px;columns:2;column-gap:20px;
         column-rule:10px solid blue;background:white'>
         <div id='first' style='height:80px;background:#0f0'></div>
         <div id='span' style='column-span:all;height:20px;background:red'></div>
         <div id='last' style='height:40px;background:#0f0'></div>
         </div><div id='after' style='height:10px'></div>",
    );
    let owner = fixture.fragments_of(fixture.only_box("cols"))[0];
    let owned = owner.owned_fragmentation_context().unwrap();
    let tree = fixture.layout().fragments();
    let context = tree.fragmentation_context(owned).unwrap();
    assert_eq!(context.fragmentainers().len(), 4);
    for (name, top, height) in [("first", 0.0, 40.0), ("last", 60.0, 20.0)] {
        let chain = fixture.two_column_chain(name);
        for (piece, x) in chain.iter().zip([0.0, 120.0]) {
            assert_eq!(piece.fragmentation_context(), owned);
            assert_eq!(rect(piece), (x, top, 100.0, height));
        }
    }
    let span = fixture.fragments_of(fixture.only_box("span"));
    assert_eq!(span.len(), 1);
    assert_eq!(span[0].containing_fragment(), Some(owner.id()));
    assert!(span[0].fragmentainer().is_none());
    assert_eq!(bounds(&fixture, "span"), [0.0, 40.0, 220.0, 20.0]);
    assert_eq!(bounds(&fixture, "after")[1], 80.0);
    for (y, id) in [(10.0, "first"), (50.0, "span"), (70.0, "last")] {
        assert_eq!(fixture.session.hit_test(180.0, y), Some(fixture.node(id)));
    }
    assert_eq!(
        fixture.session.hit_test(110.0, 10.0),
        Some(fixture.node("cols"))
    );
    let frame = fixture.session.frame(800, 600).unwrap();
    let scene = translate_paint_list(&frame).unwrap();
    let mut cpu = CpuSession::new(SparseResourceLimits::default());
    let pixels = cpu.render(&scene).unwrap();
    for y in 0..80 {
        for x in 0..220 {
            let expected = if (40..60).contains(&y) {
                [255, 0, 0, 255]
            } else if (105..115).contains(&x) {
                [0, 0, 255, 255]
            } else if (100..120).contains(&x) {
                [255, 255, 255, 255]
            } else {
                [0, 255, 0, 255]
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
fn empty_spanner_balances_only_the_preceding_auto_set() {
    let fixture = Fixture::new(
        "<body style='margin:0'><div id='cols' style='width:100px;columns:2;column-gap:0;column-fill:auto'>
         <div id='first' style='height:200px'></div>
         <div id='span' style='column-span:all'></div>
         <div id='last' style='height:40px'></div></div>",
    );
    assert_eq!(
        rect(fixture.two_column_chain("first")[1]),
        (50.0, 0.0, 50.0, 100.0)
    );
    assert_eq!(bounds(&fixture, "span"), [0.0, 100.0, 100.0, 0.0]);
    assert_eq!(bounds(&fixture, "last"), [0.0, 100.0, 50.0, 40.0]);
    assert_eq!(bounds(&fixture, "cols")[3], 140.0);
}

#[test]
fn adjacent_spanners_preserve_margins_and_inline_percentage_basis() {
    let fixture = Fixture::new(
        "<body style='margin:0'><div id='cols' style='width:200px;columns:2;column-gap:0'>
         <div id='a' style='column-span:all;height:10px;margin:5px 10% 9px'></div>
         <div id='b' style='column-span:all;margin-top:6px;height:10px'>
            <div id='sub' style='height:10px;width:50%'></div>
         </div></div>",
    );
    assert_eq!(bounds(&fixture, "a"), [20.0, 5.0, 160.0, 10.0]);
    assert_eq!(bounds(&fixture, "b"), [0.0, 24.0, 200.0, 10.0]);
    assert_eq!(bounds(&fixture, "sub"), [0.0, 24.0, 100.0, 10.0]);
    assert_eq!(bounds(&fixture, "cols")[3], 34.0);
}

#[test]
fn spanners_follow_logical_block_progression() {
    for (mode, left, span_left, end) in [
        ("vertical-rl", 50.0, 40.0, 0.0),
        ("vertical-lr", 0.0, 20.0, 30.0),
    ] {
        let fixture = Fixture::new(&format!(
            "<body style='margin:0'><div style='writing-mode:{mode};width:70px;height:220px;
             columns:2;column-gap:20px;column-fill:auto'>
             <div id='first' style='width:40px'></div>
             <div id='span' style='column-span:all;width:10px'></div>
             <div id='last' style='width:80px'></div></div>"
        ));
        assert_eq!(
            rect(fixture.two_column_chain("first")[1]),
            (left, 120.0, 20.0, 100.0),
            "{mode}"
        );
        assert_eq!(
            bounds(&fixture, "span"),
            [span_left, 0.0, 10.0, 220.0],
            "{mode}"
        );
        assert_eq!(
            rect(fixture.two_column_chain("last")[1]),
            (end, 120.0, 40.0, 100.0),
            "{mode}"
        );
    }
}

#[test]
fn shaped_lines_resume_on_both_sides_without_spanning_inline_content() {
    let fixture = Fixture::new(
        "<body style='margin:0'><div style='width:220px;columns:2;column-gap:20px;line-height:20px'>
         <div id='a'>one<br>two<br><span style='column-span:all'>three</span><br>four</div>
         <div id='span' style='column-span:all;height:20px'></div>
         <div id='b' style='column-span:none'>five<br>six<br>seven<br>eight</div></div>",
    );
    assert_eq!(bounds(&fixture, "span"), [0.0, 40.0, 220.0, 20.0]);
    for (word, x, y) in [
        ("one", 0.0, 0.0),
        ("three", 120.0, 0.0),
        ("five", 0.0, 60.0),
        ("seven", 120.0, 60.0),
    ] {
        let ([tx, ty], _) = fixture.session.text_target(word).expect(word);
        assert!(
            (x..x + 100.0).contains(&tx) && (y..y + 20.0).contains(&ty),
            "{word}: {tx},{ty}"
        );
    }
}

#[test]
fn nested_spanners_continue_in_the_outer_flow_between_occupied_sets() {
    let fixture = Fixture::new(
        "<body style='margin:0'><div id='outer' style='columns:2;width:100px;height:100px;column-fill:auto;column-gap:0'>
         <div id='inner' style='columns:2;column-gap:0'>
          <div id='before' style='height:20px'></div>
          <div style='column-span:all;height:60px'></div>
          <div id='middle' style='column-span:all;height:60px'></div>
          <div style='column-span:all;height:60px'></div>
          <div id='after' style='height:20px'></div>
         </div></div>"
    );
    let owner = fixture.two_column_chain("inner");
    let middle = fixture.two_column_chain("middle");
    assert_eq!(rect(middle[0]), (0.0, 70.0, 50.0, 30.0));
    assert_eq!(rect(middle[1]), (50.0, 0.0, 50.0, 30.0));
    for (piece, spanner) in owner.iter().zip(middle) {
        assert_eq!(spanner.parent(), Some(piece.id()));
        assert_eq!(
            spanner.fragmentation_context(),
            piece.fragmentation_context()
        );
        let context = fixture
            .layout()
            .fragments()
            .fragmentation_context(piece.owned_fragmentation_context().unwrap())
            .unwrap();
        assert_eq!(context.fragmentainers().len(), 2);
    }
    assert_eq!(
        rect(fixture.two_column_chain("before")[1]),
        (25.0, 0.0, 25.0, 10.0)
    );
    assert_eq!(
        rect(fixture.two_column_chain("after")[1]),
        (75.0, 90.0, 25.0, 10.0)
    );
}
