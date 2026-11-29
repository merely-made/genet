// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn insert_nested_row(dom: &mut ScriptedDom, index: usize, before: Option<NodeId>) {
    let row = insert_row(dom, index, before);
    let cell = dom.dom_children(row).next().unwrap();
    let outer = div(dom);
    dom.set_attribute(outer, attr("id"), "outer");
    dom.set_attribute(
        outer,
        attr("style"),
        "position: absolute; left: 17px; top: 2px; width: 16px; height: 12px; background: red",
    );
    let inner = div(dom);
    dom.set_attribute(inner, attr("id"), "inner");
    dom.set_attribute(
        inner,
        attr("style"),
        "position: absolute; left: 5px; top: 3px; width: 4px; height: 4px; background: blue",
    );
    dom.append_child(outer, inner);
    dom.append_child(cell, outer);
}

#[test]
fn nested_positioned_descendants_follow_their_ancestors_in_both_directions() {
    let mut session = Session::new(&table_html(FIRST));
    for (first, entering, leaving) in [
        (FIRST + 1, FIRST + WINDOW, FIRST),
        (FIRST, FIRST, FIRST + WINDOW),
    ] {
        session.admitted(|dom| {
            scroll_strip(dom, first);
            let leaving = row_node(dom, leaving);
            dom.remove(leaving);
            let before = (entering == first).then(|| row_node(dom, first + 1));
            insert_nested_row(dom, entering, before);
        });
        assert_eq!(session.work.splice_refusal, None);
        // The three cells and the two added descendants each need placement.
        assert!((5..=BOXES_PER_ROW + 2).contains(&session.work.positioned_box_visits));

        let outer = by_id(&session.dom, "outer");
        let inner = by_id(&session.dom, "inner");
        let cell = session.dom.parent(outer).unwrap();
        let rect = |node| session.layout.get(node).unwrap().physical_rect();
        let (cell, outer, inner) = (rect(cell), rect(outer), rect(inner));
        assert_eq!((outer.x - cell.x, outer.y - cell.y), (17.0, 2.0));
        assert_eq!((inner.x - outer.x, inner.y - outer.y), (5.0, 3.0));
    }
}
