// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use layout_dom_api::DomMutation;

use crate::layout::scroll_batch_shape::scroll_batch_shape;

use super::*;

#[test]
fn reconciliation_refuses_an_off_row_identity_change_at_equal_tree_size() {
    let mut session = Session::new(&table_with(FIRST, "<div id=outside></div>", ""));
    let previous = session.layout.boxes().clone();
    let labels = needles(&session.dom);
    let retained = session.observed(&labels);
    let outside = by_id(&session.dom, "outside");
    let leaving = row_node(&session.dom, FIRST);
    session.dom.remove(leaving);
    let entering = insert_row(&mut session.dom, FIRST + WINDOW, None);
    let mutations = session.restyle();
    let batch = scroll_batch_shape(&session.dom, &session.layout, &mutations).unwrap();
    assert_eq!(batch.removed, [leaving]);
    assert_eq!(batch.inserted, [entering]);
    let parent = batch.parent.unwrap();

    let reconcile_and_check = |session: &Session| {
        let styles = session.session.styles();
        let mut boxes = GeneratedBoxTree::from_dom(&session.dom, styles);
        boxes.reconcile_identifiers(&previous);
        assert_eq!(boxes.len(), previous.len());
        assert_eq!(boxes.principal_box(parent), previous.principal_box(parent));
        let outside_box = boxes.principal_box(outside).unwrap();
        let admitted = session
            .layout
            .previous_structure(styles, &batch, parent)
            .and_then(|old| old.admit(&session.dom, styles, &boxes, &batch, false, &mut 0));
        (outside_box, admitted.is_some())
    };

    let (outside_box, admitted) = reconcile_and_check(&session);
    assert_eq!(outside_box, previous.principal_box(outside).unwrap());
    assert!(admitted);

    // Inject a generation-context change outside the original batch. Both
    // candidates have the same number of boxes, but this one reassigns a
    // kept node's ID. Test admission directly to isolate its identity proof.
    session
        .dom
        .set_attribute(outside, attr("style"), "position: relative");
    session.restyle();
    let (changed_box, admitted) = reconcile_and_check(&session);
    assert_ne!(changed_box, outside_box);
    assert!(!admitted);

    assert!(same_box_tree(session.layout.boxes(), &previous));
    session.observed(&labels).assert_layout_eq(&retained);
}

#[test]
fn scroll_batch_shape_refuses_duplicate_root_records() {
    let mut session = Session::new(&table_html(FIRST));
    let parent = by_id(&session.dom, "rows");
    let leaving = row_node(&session.dom, FIRST);
    session.dom.remove(leaving);
    let entering = insert_row(&mut session.dom, FIRST + WINDOW, None);
    let mutations = session.restyle();
    assert!(scroll_batch_shape(&session.dom, &session.layout, &mutations).is_some());

    for duplicate in [
        DomMutation::Removed {
            node: leaving,
            former_parent: parent,
        },
        DomMutation::Inserted {
            node: entering,
            parent,
        },
    ] {
        let mut candidate = mutations.clone();
        candidate.push(duplicate);
        assert!(scroll_batch_shape(&session.dom, &session.layout, &candidate).is_none());
    }
}
