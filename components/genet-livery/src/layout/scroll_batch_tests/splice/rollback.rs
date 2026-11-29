// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn a_splice_refusal_after_one_insertion_restores_the_original_tree() {
    let mut session = Session::new(&table_html(FIRST));
    let previous = session.layout.boxes().clone();
    let previous_styles = session.styles.clone();
    session.refused(|dom| {
        let leaving = row_node(dom, FIRST);
        dom.remove(leaving);
        insert_row(dom, FIRST + WINDOW, None);
        let hidden = bare_row(dom, FIRST + WINDOW + 1, "display: none");
        let strip = by_id(dom, "rows");
        dom.append_child(strip, hidden);
    });
    assert_eq!(
        session.work.splice_refusal,
        Some(BoxSpliceRefusal::Buckram(
            ChildSpliceRefusal::NotOneOutOfFlowBox
        ))
    );
    assert!(session.work.rewritten_slots > previous.len());
    assert!(same_box_tree(session.layout.boxes(), &previous));
    assert_eq!(session.layout.boxes().highest_id(), previous.highest_id());
    assert!(session.styles == previous_styles);
}

#[test]
fn a_late_refusal_preserves_the_box_tree_for_the_next_splice() {
    let mut session = Session::new(&table_html(FIRST));
    let previous = session.layout.boxes().clone();
    let previous_styles = session.styles.clone();
    let strip = by_id(&session.dom, "rows");
    let leaving = row_node(&session.dom, FIRST);
    let second = row_node(&session.dom, FIRST + 1);

    session.refused(|dom| {
        scroll_strip(dom, FIRST + 1);
        dom.remove_child(leaving);
        insert_row(dom, FIRST + WINDOW, None);
        let invalid = insert_row(dom, FIRST + WINDOW + 1, None);
        let cell = dom.dom_children(invalid).next().unwrap();
        dom.set_attribute(cell, attr("style"), "position: fixed");
    });
    assert_eq!(session.work.route, BorrowedLayoutRoute::ScrollBatchRefused);
    assert_eq!(
        (session.work.entering_roots, session.work.leaving_roots),
        (2, 1)
    );
    assert_eq!(session.work.splice_refusal, None);
    assert!(
        session.work.identity_box_visits > 0,
        "reached structural admission"
    );
    assert!(same_box_tree(session.layout.boxes(), &previous));
    assert_eq!(session.layout.boxes().highest_id(), previous.highest_id());
    assert!(session.styles == previous_styles);

    // Restore the caller-owned DOM to the retained layout before retrying.
    for index in [FIRST + WINDOW, FIRST + WINDOW + 1] {
        let trial = row_node(&session.dom, index);
        session.dom.remove(trial);
    }
    session.dom.insert_before(strip, leaving, Some(second));
    scroll_strip(&mut session.dom, FIRST);
    session.restyle();

    session.admitted(|dom| scroll_by_one(dom, FIRST));
    assert_eq!(session.work.splice_refusal, None);
    assert_boxes_match_regeneration(&session, &previous);
}
