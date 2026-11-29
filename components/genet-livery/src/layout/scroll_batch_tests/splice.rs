// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! The batch's box tree is spliced where Buckram can prove it equal to a
//! regeneration, and regenerated with a reason everywhere else. Debug builds
//! also compare every splice with a regeneration inside the route.

use buckram::ChildSpliceRefusal;
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::LayoutDomMut;

use super::super::scroll_batch_boxes::{BoxSpliceRefusal, same_box_tree, take_box_splices};
use super::*;

const BOXES_PER_ROW: usize = 9;

fn spliced(count: usize) -> Vec<Result<(), BoxSpliceRefusal>> {
    vec![Ok(()); count]
}

fn regenerated(reason: BoxSpliceRefusal) -> Vec<Result<(), BoxSpliceRefusal>> {
    vec![Err(reason)]
}

/// A table whose body holds `before` ahead of the strip and whose strip
/// holds `lead` ahead of the rows.
fn table_with(first: usize, before: &str, lead: &str) -> String {
    let rows = (first..first + WINDOW).map(row_html).collect::<String>();
    format!(
        "<html><body>{before}<div id=body><div id=rows style=\"top: -{}px\">{lead}{rows}</div>\
         </div></body></html>",
        first * ROW
    )
}

/// A bare row element, not yet in the document.
fn bare_row(dom: &mut ScriptedDom, index: usize, style: &str) -> NodeId {
    let row = div(dom);
    dom.set_attribute(row, attr("class"), "row");
    dom.set_attribute(row, attr("id"), &format!("r{index}"));
    dom.set_attribute(row, attr("style"), style);
    row
}

#[test]
fn rows_splice_in_both_directions_over_several_frames() {
    let mut session = Session::new(&table_html(FIRST));
    take_box_splices();
    for frame in 0..4 {
        let previous = session.layout.boxes().clone();
        session.admitted(|dom| scroll_by_one(dom, FIRST + frame));
        assert_boxes_match_regeneration(&session, &previous);
    }
    for first in (FIRST..FIRST + 4).rev() {
        let previous = session.layout.boxes().clone();
        session.admitted(|dom| {
            scroll_strip(dom, first);
            let leaving = row_node(dom, first + WINDOW);
            dom.remove(leaving);
            let before = row_node(dom, first + 1);
            insert_row(dom, first, Some(before));
        });
        assert_boxes_match_regeneration(&session, &previous);
    }
    assert_eq!(take_box_splices(), spliced(8));
}

fn assert_boxes_match_regeneration(session: &Session, previous: &buckram::CssBoxTree<NodeId>) {
    let mut regenerated = GeneratedBoxTree::from_dom(&session.dom, &session.styles);
    regenerated.reconcile_identifiers(previous);
    assert!(same_box_tree(session.layout.boxes(), &regenerated));
}

// Keep row contents and scroll distance fixed. Every row fits in the viewport.
fn one_row_entry(window: usize) -> BorrowedLayoutWork {
    let rows = (FIRST..FIRST + window).map(row_html).collect::<String>();
    let html = format!(
        "<html><body><div id=body style='height:{}px'><div id=rows style='top:-{}px'>{rows}</div></div></body></html>",
        window * ROW,
        FIRST * ROW
    );
    let mut session = Session::new(&html);
    session.admitted(|dom| {
        scroll_strip(dom, FIRST + 1);
        let leaving = row_node(dom, FIRST);
        dom.remove(leaving);
        insert_row(dom, FIRST + window, None);
    });
    let work = session.work;
    assert_eq!(work.route, BorrowedLayoutRoute::ScrollBatch);
    assert_eq!((work.entering_roots, work.leaving_roots), (1, 1));
    assert_eq!(work.splice_refusal, None);
    assert!(work.formatted_fragments > 0);
    work
}

/// D81: work on the box tree stays bounded by the changed rows.
#[test]
fn d81_one_row_entry_has_bounded_identity_visits() {
    let samples = [4, 8, 12].map(|window| (window, one_row_entry(window)));
    eprintln!("(visible rows, relayout work): {samples:#?}");
    let baseline = samples[0].1;
    for (window, work) in samples {
        assert_eq!(work.formatted_fragments, baseline.formatted_fragments);
        assert_eq!(work.identity_box_visits, baseline.identity_box_visits);
        assert!(work.identity_box_visits <= 2 * BOXES_PER_ROW);
        assert_eq!(
            work.positioned_box_visits, baseline.positioned_box_visits,
            "{window} rows"
        );
        assert!(
            (1..=BOXES_PER_ROW).contains(&work.positioned_box_visits),
            "{window} rows examined {} boxes for positioned placement",
            work.positioned_box_visits
        );
        assert_eq!(work.copied_boxes, 0, "{window} rows");
        assert_eq!(
            work.rewritten_slots, baseline.rewritten_slots,
            "{window} rows"
        );
        // An entry writes its slots. An exit retires its slots and may move up
        // to one box into each vacated slot.
        assert!(
            (2 * BOXES_PER_ROW..=3 * BOXES_PER_ROW).contains(&work.rewritten_slots),
            "{window} rows rewrote {} slots",
            work.rewritten_slots
        );
    }
}

#[test]
fn rows_entering_at_the_top_splice() {
    let mut session = Session::new(&table_html(FIRST));
    take_box_splices();
    session.admitted(|dom| {
        scroll_strip(dom, FIRST - 2);
        for index in [FIRST + WINDOW - 1, FIRST + WINDOW - 2] {
            let leaving = row_node(dom, index);
            dom.remove(leaving);
        }
        let first = row_node(dom, FIRST);
        insert_row(dom, FIRST - 2, Some(first));
        insert_row(dom, FIRST - 1, Some(first));
    });
    assert_eq!(take_box_splices(), spliced(1));
}

#[test]
fn rows_only_leaving_or_only_entering_splice() {
    let mut session = Session::new(&table_html(FIRST));
    take_box_splices();
    session.admitted(|dom| {
        for index in [FIRST, FIRST + 3] {
            let leaving = row_node(dom, index);
            dom.remove(leaving);
        }
    });
    assert_eq!(session.work.copied_boxes, 0);
    assert_eq!(session.work.positioned_box_visits, 0);
    assert!((2 * BOXES_PER_ROW..=4 * BOXES_PER_ROW).contains(&session.work.rewritten_slots));
    session.admitted(|dom| {
        let before = row_node(dom, FIRST + 4);
        insert_row(dom, FIRST + 3, Some(before));
    });
    assert_eq!(session.work.copied_boxes, 0);
    assert_eq!(session.work.rewritten_slots, BOXES_PER_ROW);
    assert_eq!(take_box_splices(), spliced(2));
}

#[test]
fn rows_under_a_contents_wrapper_regenerate_as_foreign_children() {
    let wrapped = format!("<div style=\"display: contents\">{}</div>", row_html(10));
    let mut session = Session::new(&table_with(FIRST, "", &wrapped));
    take_box_splices();
    session.admitted(|dom| {
        insert_row(dom, FIRST + WINDOW, None);
    });
    assert_eq!(
        session.work.splice_refusal,
        Some(BoxSpliceRefusal::ForeignChild)
    );
    assert_eq!(
        take_box_splices(),
        regenerated(BoxSpliceRefusal::ForeignChild)
    );
}

#[test]
fn a_strip_beside_table_parts_regenerates() {
    let before = "<div style=\"display: table-row\">part</div>";
    let mut session = Session::new(&table_with(FIRST, before, ""));
    take_box_splices();
    session.admitted(|dom| scroll_by_one(dom, FIRST));
    assert_eq!(
        take_box_splices(),
        regenerated(BoxSpliceRefusal::Buckram(
            ChildSpliceRefusal::AncestorContext
        ))
    );
}

#[test]
fn an_entering_text_root_regenerates_and_the_route_refuses() {
    let mut session = Session::new(&table_html(FIRST));
    take_box_splices();
    session.refused(|dom| {
        let text = dom.create_text("loose");
        let strip = by_id(dom, "rows");
        dom.append_child(strip, text);
    });
    assert_eq!(
        take_box_splices(),
        regenerated(BoxSpliceRefusal::EnteringRoot)
    );
}

#[test]
fn an_entering_row_without_a_box_regenerates_and_the_route_refuses() {
    let mut session = Session::new(&table_html(FIRST));
    take_box_splices();
    session.refused(|dom| {
        let row = bare_row(dom, 99, "display: none");
        let strip = by_id(dom, "rows");
        dom.append_child(strip, row);
    });
    assert_eq!(
        take_box_splices(),
        regenerated(BoxSpliceRefusal::Buckram(
            ChildSpliceRefusal::NotOneOutOfFlowBox
        ))
    );
}

#[test]
fn an_in_flow_child_of_the_strip_regenerates_and_the_route_refuses() {
    let lead = "<div style=\"height: 4px\"></div>";
    let mut session = Session::new(&table_with(FIRST, "", lead));
    take_box_splices();
    session.refused(|dom| {
        insert_row(dom, FIRST + WINDOW, None);
    });
    assert_eq!(
        take_box_splices(),
        regenerated(BoxSpliceRefusal::Buckram(ChildSpliceRefusal::InFlowSibling))
    );
}

#[test]
fn a_leaving_root_without_a_box_regenerates_and_the_route_refuses() {
    // Absolute with a definite size, so only its missing box refuses it.
    let lead = "<div id=wrap style=\"display: contents; position: absolute; width: 10px;         height: 10px\"></div>";
    let mut session = Session::new(&table_with(FIRST, "", lead));
    take_box_splices();
    session.refused(|dom| {
        let wrap = by_id(dom, "wrap");
        dom.remove(wrap);
    });
    assert_eq!(
        take_box_splices(),
        regenerated(BoxSpliceRefusal::LeavingRoot)
    );
}

#[test]
fn rows_entering_a_parent_without_a_box_regenerate_and_the_route_refuses() {
    let lead = "<div id=wrap style=\"display: contents\"></div>";
    let mut session = Session::new(&table_with(FIRST, "", lead));
    take_box_splices();
    session.refused(|dom| {
        let row = bare_row(dom, 99, "top: 0px");
        let wrap = by_id(dom, "wrap");
        dom.append_child(wrap, row);
    });
    assert_eq!(take_box_splices(), regenerated(BoxSpliceRefusal::ParentBox));
}

/// The debug check's comparison tells a changed tree from an equal one.
#[test]
fn the_box_tree_comparison_sees_a_removed_row() {
    let session = Session::new(&table_html(FIRST));
    let boxes = session.layout.boxes();
    let mut changed = boxes.clone();
    assert!(same_box_tree(boxes, &changed));
    let row = boxes.principal_box(row_node(&session.dom, FIRST)).unwrap();
    assert!(changed.remove_subtree(row));
    assert!(!same_box_tree(boxes, &changed));
}

mod identity;
mod positioned;
mod rollback;
