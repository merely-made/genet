// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! K6 continuation contracts for sequential-fill multicol.
//!
//! These fixtures pin the first structural and retained-session receipts for
//! block, inline, and table roots. They compile before the K6 continuation
//! kernel exists and are unignored gate by gate as that kernel and its
//! consumers land.

use genet_livery::{
    BoxId, Device, Fragment, FragmentationContextId, InternalTableRole, LiveryDocument,
    LiveryLayout, StyleSet,
};
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};
use paint_list_api::{PaintCmd, PaintList};

#[path = "k6/nested_spanners.rs"]
mod nested_spanners;
#[path = "k6/parallel.rs"]
mod parallel;
#[path = "k6/spanners.rs"]
mod spanners;

type NodeId = <StaticDocument as LayoutDom>::NodeId;

const COLUMNS: &str =
    "width:220px; height:100px; column-count:2; column-gap:20px; column-fill:auto";

fn find(dom: &StaticDocument, node: NodeId, needle: &str) -> Option<NodeId> {
    if dom.kind(node) == NodeKind::Element
        && dom.attribute(node, &Namespace::from(""), &LocalName::from("id")) == Some(needle)
    {
        return Some(node);
    }
    dom.dom_children(node)
        .find_map(|child| find(dom, child, needle))
}

fn rect(fragment: &Fragment) -> (f32, f32, f32, f32) {
    let rect = fragment.physical_rect();
    (rect.x, rect.y, rect.width, rect.height)
}

struct Fixture {
    session: LiveryDocument<StaticDocument>,
}

impl Fixture {
    fn new(html: &str) -> Self {
        let mut session = session(html);
        session.frame(800, 600).expect("layout");
        Self { session }
    }

    fn layout(&self) -> &LiveryLayout<NodeId> {
        self.session.retained_layout().expect("frame layout")
    }

    fn node(&self, id: &str) -> NodeId {
        session_node(&self.session, id)
    }

    fn only_box(&self, id: &str) -> BoxId {
        let boxes = self.layout().boxes().boxes_for_node(self.node(id));
        assert_eq!(boxes.len(), 1, "{id} keeps one CSS box: {boxes:?}");
        boxes[0]
    }

    fn fragments_of(&self, box_id: BoxId) -> Vec<&Fragment> {
        self.layout()
            .fragments()
            .fragments_for_box(box_id)
            .collect()
    }

    fn two_column_chain(&self, id: &str) -> Vec<&Fragment> {
        let box_id = self.only_box(id);
        let chain = self.fragments_of(box_id);
        assert_eq!(chain.len(), 2, "{id} emits one fragment per column");
        assert!(chain.iter().all(|fragment| fragment.box_id() == box_id));
        assert!(
            chain[0].continuation.is_some(),
            "the first fragment resumes"
        );
        assert!(
            chain[1].continuation.is_none(),
            "the last fragment completes"
        );
        let context = chain[0].fragmentation_context();
        assert_ne!(context, FragmentationContextId::INITIAL);
        assert_eq!(chain[1].fragmentation_context(), context);
        let first_column = chain[0]
            .containing_fragment()
            .expect("the first column contains the first fragment");
        let second_column = chain[1]
            .containing_fragment()
            .expect("the second column contains the resumed fragment");
        assert_ne!(first_column, second_column);
        chain
    }
}

fn session(html: &str) -> LiveryDocument<StaticDocument> {
    LiveryDocument::new(
        StaticDocument::parse(html),
        StyleSet::cambium(&[]),
        Device::screen(800.0, 600.0),
    )
}

fn session_node(session: &LiveryDocument<StaticDocument>, id: &str) -> NodeId {
    find(session.dom(), session.dom().document(), id).expect(id)
}

fn block_html() -> String {
    let band = |id: &str| format!("<div id='{id}' style='height:50px;background:#0f0'></div>");
    format!(
        "<html><body style='margin:0'>\
         <div id='columns' style='{COLUMNS}'>\
           <div id='continued'>{}{}{}{}</div>\
         </div><div id='after' style='height:10px'></div>\
         </body></html>",
        band("band1"),
        band("band2"),
        band("band3"),
        band("band4"),
    )
}

fn inline_html() -> String {
    format!(
        "<html><body style='margin:0'>\
         <div id='columns' style='{COLUMNS};line-height:25px;font-size:16px'>\
           <p id='lines' style='margin:0'>one<br>two<br>three<br>\
             <span id='spanning'>four<br>five</span><br>six<br>seven<br>eight</p>\
         </div><div id='after' style='height:10px'></div>\
         </body></html>"
    )
}

fn table_html() -> String {
    let row = |row: &str, cell: &str, height: u32| {
        format!("<tr id='{row}'><td id='{cell}' style='height:{height}px;padding:0'></td></tr>")
    };
    format!(
        "<html><body style='margin:0'>\
         <div id='columns' style='{COLUMNS}'>\
           <table id='table' style='border-collapse:collapse;border-spacing:0;width:100px'>\
             <thead id='head'>{}</thead><tbody id='body'>{}{}{}{}</tbody>\
             <tfoot id='foot'>{}</tfoot>\
           </table>\
         </div></body></html>",
        row("head-row", "head-cell", 20),
        row("row1", "cell1", 30),
        row("row2", "cell2", 30),
        row("row3", "cell3", 30),
        row("row4", "cell4", 30),
        row("foot-row", "foot-cell", 20),
    )
}

#[test]
fn continued_block_root_resumes_across_two_columns() {
    let fixture = Fixture::new(&block_html());
    let chain = fixture.two_column_chain("continued");
    assert_eq!(rect(chain[0]), (0.0, 0.0, 100.0, 100.0));
    assert_eq!(rect(chain[1]), (120.0, 0.0, 100.0, 100.0));
    for (band, column) in [("band1", 0), ("band2", 0), ("band3", 1), ("band4", 1)] {
        let fragments = fixture.fragments_of(fixture.only_box(band));
        assert_eq!(fragments.len(), 1, "{band} remains unbroken");
        assert_eq!(fragments[0].parent(), Some(chain[column].id()));
    }
}

#[test]
fn document_session_hosts_a_continued_block_root() {
    let mut session = session(&block_html());
    let frame = session.frame(800, 600).expect("frame");
    let bands = frame
        .commands()
        .iter()
        .filter_map(|command| {
            let PaintCmd::DrawRect(rect) = command else {
                return None;
            };
            (rect.color.r == 0.0 && rect.color.g == 1.0 && rect.color.b == 0.0)
                .then_some((rect.placement.bounds.min.x, rect.placement.bounds.min.y))
        })
        .collect::<Vec<_>>();
    assert_eq!(
        bands,
        [(0.0, 0.0), (0.0, 50.0), (120.0, 0.0), (120.0, 50.0)]
    );
    assert_eq!(session.content_height(600), 110);
    assert_eq!(
        session.hit_test(170.0, 25.0),
        Some(session_node(&session, "band3"))
    );
    let [_, after_y, _, _] = session
        .fragment_rect(session_node(&session, "after"))
        .expect("following sibling");
    assert_eq!(after_y, 100.0);
}

#[test]
fn continued_inline_root_resumes_its_lines_in_the_next_column() {
    let fixture = Fixture::new(&inline_html());
    let chain = fixture.two_column_chain("lines");
    assert_eq!(rect(chain[0]), (0.0, 0.0, 100.0, 100.0));
    assert_eq!(rect(chain[1]), (120.0, 0.0, 100.0, 100.0));
    let spanning = fixture.fragments_of(fixture.only_box("spanning"));
    assert!(spanning.iter().any(|fragment| rect(fragment).0 < 100.0));
    assert!(spanning.iter().any(|fragment| rect(fragment).0 >= 120.0));
}

#[test]
fn document_session_hosts_a_continued_inline_root() {
    let mut session = session(&inline_html());
    session.frame(800, 600).expect("frame");
    assert_eq!(session.content_height(600), 110);
    let ([four_x, four_y], _) = session.text_target("four").expect("four");
    let ([five_x, five_y], _) = session.text_target("five").expect("five");
    assert!(four_x < 100.0 && four_y < 100.0);
    assert!(five_x >= 120.0 && five_y < 100.0);
}

#[test]
fn inner_columns_keep_their_context_inside_the_outer_column() {
    let fixture = Fixture::new(&format!(
        "<body style='margin:0'><div id='outer' style='{COLUMNS}'>
         <div style='height:50px'></div>
         <div id='inner' style='columns:2;column-gap:10px;height:50px;column-fill:auto;line-height:25px'>
           one<br>two<br>three<br>four
         </div>
         <div id='tail' style='height:50px'></div></div>"
    ));
    let tree = fixture.layout().fragments();
    let outer = fixture.fragments_of(fixture.only_box("outer"))[0];
    let inner = fixture.fragments_of(fixture.only_box("inner"))[0];
    let outer_id = outer.owned_fragmentation_context().expect("outer context");
    let inner_id = inner.owned_fragmentation_context().expect("inner context");
    let inner_context = tree
        .fragmentation_context(inner_id)
        .expect("inner context record");
    assert_eq!(inner.fragmentation_context(), outer_id);
    assert_eq!(inner_context.parent(), Some(outer_id));
    assert_eq!(inner_context.fragmentainers().len(), 2);
    assert_eq!(rect(inner), (0.0, 50.0, 100.0, 50.0));
    let tail = fixture.fragments_of(fixture.only_box("tail"))[0];
    assert_eq!(rect(tail), (120.0, 0.0, 100.0, 50.0));
}

#[test]
fn nested_block_resumes_content_and_owns_a_column_set_in_each_outer_piece() {
    let mut fixture = Fixture::new(
        "<body style='margin:0'>
         <div style='width:400px;height:250px;columns:2;column-gap:20px'>
           <div id='inner' style='height:400px;columns:2;column-gap:10px'>
             <div id='continued' style='height:800px;background:lime'></div>
           </div>
         </div>",
    );
    let pieces = fixture.two_column_chain("inner");
    assert_eq!(rect(pieces[0]), (0.0, 0.0, 190.0, 200.0));
    assert_eq!(rect(pieces[1]), (210.0, 0.0, 190.0, 200.0));
    assert!(matches!(
        pieces[0].continuation,
        Some(buckram::BreakToken::ColumnFlow {
            block_offset: 200.0,
            nested_content: Some(400.0),
        })
    ));
    let contexts = pieces
        .iter()
        .map(|piece| piece.owned_fragmentation_context().unwrap())
        .collect::<Vec<_>>();
    assert_ne!(contexts[0], contexts[1]);
    let tree = fixture.layout().fragments();
    for (piece, id) in pieces.iter().zip(contexts) {
        let context = tree.fragmentation_context(id).unwrap();
        assert_eq!(context.parent(), Some(piece.fragmentation_context()));
        assert_eq!(context.fragmentainers().len(), 2);
    }
    let content = fixture.fragments_of(fixture.only_box("continued"));
    assert_eq!(
        content.into_iter().map(rect).collect::<Vec<_>>(),
        [
            (0.0, 0.0, 90.0, 200.0),
            (100.0, 0.0, 90.0, 200.0),
            (210.0, 0.0, 90.0, 200.0),
            (310.0, 0.0, 90.0, 200.0)
        ]
    );
    let frame = fixture.session.frame(800, 600).expect("frame");
    let painted = frame
        .commands()
        .iter()
        .filter_map(|command| {
            let PaintCmd::DrawRect(rect) = command else {
                return None;
            };
            (rect.color.r == 0.0 && rect.color.g == 1.0 && rect.color.b == 0.0)
                .then_some((rect.placement.bounds.min.x, rect.placement.bounds.min.y))
        })
        .collect::<Vec<_>>();
    assert_eq!(
        painted,
        [(0.0, 0.0), (100.0, 0.0), (210.0, 0.0), (310.0, 0.0)]
    );
}

#[test]
fn direct_inline_columns_resume_at_shaped_line_boundaries() {
    for (outer_height, sizing) in [(120, "height:200px"), (100, "column-fill:auto")] {
        let fixture = Fixture::new(&format!(
            "<body style='margin:0'>
         <div style='width:360px;height:{outer_height}px;columns:2;column-gap:20px'>
           <div id='inner' style='{sizing};columns:2;column-gap:10px;line-height:50px'>
             one<br>two<br>three<br>four<br>five<br>six<br>seven<br>eight
           </div>
         </div>"
        ));
        let pieces = fixture.two_column_chain("inner");
        assert!(matches!(
            pieces[0].continuation,
            Some(buckram::BreakToken::ColumnFlow {
                block_offset: 100.0,
                nested_content: Some(200.0),
            })
        ));
        for (word, start) in [
            ("one", 0.0),
            ("three", 90.0),
            ("five", 190.0),
            ("seven", 280.0),
        ] {
            let ([x, y], _) = fixture.session.text_target(word).expect(word);
            assert!((start..start + 80.0).contains(&x), "{sizing} {word}: {x}");
            assert!((0.0..50.0).contains(&y), "{sizing} {word}: {y}");
        }
    }
}

#[test]
fn fragmented_and_positioned_runs_keep_identical_glyph_coordinates() {
    fn first_run_in_second_outer_column(html: &str) -> Vec<(u32, f32, f32)> {
        let css = html
            .split_once("<style>")
            .unwrap()
            .1
            .split_once("</style>")
            .unwrap()
            .0;
        let mut doc = LiveryDocument::new(
            StaticDocument::parse(html),
            StyleSet::cambium(&[css]),
            Device::screen(800.0, 600.0),
        );
        let frame = doc.frame(800, 600).expect("lay out multicol fixture");
        // Body margin 8 + the second outer column's offset 204. Both fixtures
        // put five Ks here, using the same font, font size and baseline.
        let run = frame
            .commands()
            .iter()
            .find_map(|command| match command {
                PaintCmd::DrawText(run)
                    if run.glyphs.first().is_some_and(|g| g.point.x == 212.0) =>
                {
                    Some(run)
                },
                _ => None,
            })
            .expect("the second outer column contains text");
        assert!(run.glyphs.len() >= 5);
        run.glyphs[..5]
            .iter()
            .map(|g| (g.index, g.point.x, g.point.y))
            .collect()
    }

    let fragmented =
        include_str!("../../../tests/wpt/tests/css/css-multicol/multicol-breaking-001.html");
    let positioned =
        include_str!("../../../tests/wpt/tests/css/css-multicol/multicol-breaking-001-ref.html");
    assert_eq!(
        first_run_in_second_outer_column(fragmented),
        first_run_in_second_outer_column(positioned),
    );
}

#[test]
fn direct_inline_nested_columns_resume_in_vertical_writing_modes() {
    for mode in ["vertical-rl", "vertical-lr"] {
        let fixture = Fixture::new(&format!(
            "<body style='margin:0'>
             <div style='writing-mode:{mode};width:120px;height:360px;columns:2;column-gap:20px'>
               <div id='inner' style='width:200px;columns:2;column-gap:10px;line-height:50px'>
                 one<br>two<br>three<br>four<br>five<br>six<br>seven<br>eight
               </div>
             </div>"
        ));
        let pieces = fixture.two_column_chain("inner");
        assert_eq!(rect(pieces[0]).1, 0.0);
        assert_eq!(rect(pieces[1]).1, 190.0);
        for (word, start) in [
            ("one", 0.0),
            ("three", 90.0),
            ("five", 190.0),
            ("seven", 280.0),
        ] {
            let ([_, y], _) = fixture.session.text_target(word).expect(word);
            assert!((start..start + 80.0).contains(&y), "{mode} {word}: {y}");
        }
    }
}

#[test]
fn nested_columns_reserve_their_own_border_edges() {
    let lines = (1..=17).map(|_| "line").collect::<Vec<_>>().join("<br>");
    for (outer, sizing, expected) in [
        (
            125,
            "height:300px;box-decoration-break:clone;border-top:5px solid green",
            &[(125.0, true), (125.0, true), (125.0, true)][..],
        ),
        (100, "height:auto", &[(100.0, false), (100.0, true)][..]),
    ] {
        let mut fixture = Fixture::new(&format!(
            "<body style='margin:0'>
             <div style='width:600px;height:{outer}px;columns:3;column-gap:0;column-fill:auto'>
               <div id='inner' style='columns:2;line-height:20px;border-bottom:20px solid green;{sizing}'>
                 {lines}
               </div>
             </div>"
        ));
        let fragments = fixture.fragments_of(fixture.only_box("inner"));
        let edges: Vec<_> = fragments
            .iter()
            .map(|piece| (rect(piece).3, piece.decoration_edges()[2]))
            .collect();
        assert_eq!(edges, expected);
        let frame = fixture.session.frame(800, 600).expect("frame");
        let bottom_borders = frame.commands().iter().filter(|command| {
            matches!(command, PaintCmd::DrawBorder(border) if border.widths.bottom == 20.0)
        }).count();
        assert_eq!(
            bottom_borders,
            expected.iter().filter(|(_, present)| *present).count()
        );
    }
}

#[test]
fn short_text_balances_in_the_first_piece_of_a_taller_inner_box() {
    let fixture = Fixture::new(
        "<body style='margin:0'>
         <div style='width:800px;height:100px;columns:4;column-gap:16px;column-fill:auto'>
           <div id='inner' style='height:300px;columns:2;column-gap:16px;font:16px/1.25 sans-serif'>
             AAAAA<br>BBBBB<br>CCCCC<br>DDDDD<br>EEEEE
           </div>
         </div>",
    );
    let ([third_x, _], _) = fixture.session.text_target("CCCCC").expect("third line");
    let ([fourth_x, _], _) = fixture.session.text_target("DDDDD").expect("fourth line");
    assert!(third_x < 86.0 && fourth_x >= 102.0, "{third_x}, {fourth_x}");
}

#[test]
fn vertical_columns_put_the_next_column_on_the_inline_axis() {
    for mode in ["vertical-rl", "vertical-lr"] {
        let fixture = Fixture::new(&format!(
            "<body style='margin:0'><div id='outer' style='writing-mode:{mode};
             width:40px;height:220px;columns:2;column-gap:20px;column-fill:auto;line-height:20px'>
             one<br>two<br>three<br>four
             </div>"
        ));
        let tree = fixture.layout().fragments();
        let owner = fixture.fragments_of(fixture.only_box("outer"))[0];
        let context = tree
            .fragmentation_context(owner.owned_fragmentation_context().expect(mode))
            .expect("vertical context record");
        assert!(!context.flow().is_horizontal());
        assert_eq!(context.fragmentainers().len(), 2);
        let second = tree
            .fragmentainer(context.fragmentainers()[1])
            .expect("second column");
        assert_eq!(second.logical_rect().inline_start, 120.0);
        assert_eq!(second.logical_rect().block_size, 40.0);
        let ([_, y], _) = fixture.session.text_target("three").expect("third line");
        assert!(
            (120.0..220.0).contains(&y),
            "{mode} places the third line in the second column: {y}"
        );
    }
}

#[test]
fn vertical_block_columns_place_children_in_writing_order() {
    for (mode, first_x, second_x) in [("vertical-rl", 20.0, 0.0), ("vertical-lr", 0.0, 20.0)] {
        let fixture = Fixture::new(&format!(
            "<body style='margin:0'><section id='outer' style='writing-mode:{mode};width:40px;
             height:220px;columns:2;column-gap:20px;column-fill:auto'>
             <div id='a' style='width:20px'></div><div id='b' style='width:20px'></div>
             <div id='c' style='width:20px'></div><div id='d' style='width:20px'></div></section>"
        ));
        let layout = fixture.layout();
        let tree = layout.fragments();
        let outer = fixture.fragments_of(fixture.only_box("outer"))[0];
        let context = tree
            .fragmentation_context(outer.owned_fragmentation_context().expect(mode))
            .expect("vertical block context");
        assert_eq!(context.fragmentainers().len(), 2);
        for (id, x, y) in [
            ("a", first_x, 0.0),
            ("b", second_x, 0.0),
            ("c", first_x, 120.0),
            ("d", second_x, 120.0),
        ] {
            let fragments = fixture.fragments_of(fixture.only_box(id));
            assert_eq!(fragments.len(), 1, "{mode} {id}");
            assert_eq!(rect(fragments[0]), (x, y, 20.0, 100.0), "{mode} {id}");
        }
    }
}

#[test]
fn empty_block_flow_preserves_unpainted_child_geometry() {
    let fixture = Fixture::new(&format!(
        "<body style='margin:0'><div style='{COLUMNS}'><div id='empty'></div></div>"
    ));
    let fragments = fixture.fragments_of(fixture.only_box("empty"));
    assert_eq!(fragments.len(), 1);
    assert_eq!(rect(fragments[0]), (0.0, 0.0, 100.0, 0.0));
}

#[test]
fn continued_table_root_repeats_its_header_and_footer_in_each_column() {
    let fixture = Fixture::new(&table_html());
    let table = fixture.node("table");
    let boxes = fixture.layout().boxes().boxes_for_node(table);
    assert_eq!(boxes.len(), 2, "the table keeps one wrapper and one grid");
    assert_eq!(
        fixture.layout().boxes()[boxes[0]].display.internal_table,
        Some(InternalTableRole::Wrapper)
    );
    assert_eq!(
        fixture.layout().boxes()[boxes[1]].display.internal_table,
        Some(InternalTableRole::Grid)
    );
    for id in ["head", "body", "foot"] {
        assert_eq!(
            fixture.fragments_of(fixture.only_box(id)).len(),
            2,
            "{id} emits into both columns"
        );
    }
}

#[test]
fn document_session_hosts_a_continued_table_root() {
    let mut session = session(&table_html());
    session.frame(800, 600).expect("frame");
    assert_eq!(session.content_height(600), 100);
    for (x, y, id) in [
        (50.0, 10.0, "head-cell"),
        (170.0, 10.0, "head-cell"),
        (50.0, 35.0, "cell1"),
        (170.0, 35.0, "cell3"),
        (50.0, 90.0, "foot-cell"),
        (170.0, 90.0, "foot-cell"),
    ] {
        assert_eq!(session.hit_test(x, y), Some(session_node(&session, id)));
    }
}
