// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! A borrowed text batch shares the box-generation and text-order proofs
//! only when its edited sources still meet their preconditions.

use super::*;

const HTML: &str = "<div id=body><div id=rows><div id=first>First</div>    <div id=edit style='width:50px;height:20px;overflow:hidden'>One</div>    <div id=last>Last</div></div></div>";

fn text_child(dom: &ScriptedDom, id: &str) -> NodeId {
    dom.dom_children(by_id(dom, id)).next().unwrap()
}

fn assert_fresh(live: &mut Session) -> crate::TextSelection<NodeId> {
    let (styles, fresh) = fresh_layout(&live.dom, &live.styles_set, &mut live.text);
    let range = crate::TextRange {
        anchor_node: text_child(&live.dom, "first"),
        anchor_offset: 0,
        focus_node: text_child(&live.dom, "last"),
        focus_offset: 4,
    };
    let selection = live.layout.text_selection(range).unwrap();
    assert_eq!(Some(&selection), fresh.text_selection(range).as_ref());
    let search = ["One".into(), "words".into(), "Last".into()];
    let retained = observe(
        &live.dom,
        &live.styles,
        &live.layout,
        &mut live.text,
        &search,
    );
    retained.assert_eq(&observe(
        &live.dom,
        &styles,
        &fresh,
        &mut live.text,
        &search,
    ));
    selection
}

#[test]
fn unchanged_text_class_reuses_boxes_and_order_while_the_text_wraps() {
    let mut live = Session::new(HTML);
    let source = text_child(&live.dom, "edit");
    let old_bounds = live
        .layout
        .inline_scroll_bounds(by_id(&live.dom, "edit"))
        .unwrap();
    assert!(live.batch(|dom| dom.set_text(source, "More words wrap here")));
    assert!(live.work.reused_text_boxes && live.work.reused_text_source_order);
    assert!(live.work.document_scroll_extent_unchanged);
    assert!(
        live.layout
            .inline_scroll_bounds(by_id(&live.dom, "edit"))
            .unwrap()
            .height
            > old_bounds.height
    );
    assert!(
        assert_fresh(&mut live)
            .text
            .contains("More words wrap here")
    );
}

#[test]
fn changing_between_whitespace_and_words_rebuilds_boxes_and_updates_selection_order() {
    let mut live = Session::new(HTML);
    let source = text_child(&live.dom, "edit");
    assert!(live.batch(|dom| dom.set_text(source, "")));
    assert!(!live.work.reused_text_boxes && !live.work.reused_text_source_order);
    assert!(!assert_fresh(&mut live).source_nodes.contains(&source));
    assert!(live.batch(|dom| dom.set_text(source, "words")));
    assert!(!live.work.reused_text_boxes && !live.work.reused_text_source_order);
    assert_eq!(
        assert_fresh(&mut live).source_nodes,
        [
            text_child(&live.dom, "first"),
            source,
            text_child(&live.dom, "last"),
        ]
    );
}

#[test]
fn a_visible_overflow_axis_cannot_certify_document_extent() {
    let mut live = Session::new(&HTML.replace(
        "overflow:hidden",
        "display:flow-root;overflow-x:clip;overflow-y:visible",
    ));
    let source = text_child(&live.dom, "edit");
    assert!(live.batch(|dom| dom.set_text(source, "More words wrap here")));
    assert!(live.work.reused_text_boxes);
    assert!(!live.work.document_scroll_extent_unchanged);
    assert_fresh(&mut live);
}

#[test]
fn a_refused_formatting_shape_restores_the_original_box_tree() {
    let html = HTML.replace(
        ">One</div>",
        ">One<span style='float:left'>floating</span></div>",
    );
    let mut live = Session::new(&html);
    let original = live.layout.boxes().clone();
    let source = text_child(&live.dom, "edit");
    assert!(!live.batch(|dom| dom.set_text(source, "More words")));
    assert!(!live.work.document_scroll_extent_unchanged);
    assert!(super::super::scroll_batch_boxes::same_box_tree(
        &original,
        live.layout.boxes()
    ));
}

fn paint_edited(
    live: &mut Session,
    cache: &mut crate::RetainedTextPaint,
) -> crate::LiveryPaintList {
    let owner = by_id(&live.dom, "edit");
    cache.emit(
        &live.dom,
        &live.styles,
        &live.layout,
        paint_list_api::DeviceIntSize::new(360, 240),
        1,
        &mut live.text,
        &HashMap::new(),
        &HashMap::new(),
        (0.0, 11.0),
        live.work.text_paint_edit.map(|edit| (owner, edit)),
        |_| None,
        |_| None,
    )
}

#[test]
fn retained_text_paint_matches_wrapping_glyphs_and_preserves_held_snapshots() {
    use paint_list_api::PaintList;
    let mut live = Session::new(HTML);
    let mut cache = crate::RetainedTextPaint::default();
    let source = text_child(&live.dom, "edit");
    let baseline = paint_edited(&mut live, &mut cache).commands().to_vec();
    assert!(live.batch(|dom| dom.set_text(source, "More words wrap here")));
    let wrapped = paint_edited(&mut live, &mut cache);
    assert!(cache.work().reused, "isolated wrapping edit");
    let expected = paint_edited(&mut live, &mut crate::RetainedTextPaint::default());
    assert_eq!(wrapped.commands(), expected.commands());
    assert_ne!(wrapped.commands(), baseline);

    // A retained snapshot stays readable after another edit. Rebuilding here
    // prevents its backing storage from being overwritten by the new glyphs.
    assert!(live.batch(|dom| dom.set_text(source, "One")));
    let shrunk = paint_edited(&mut live, &mut cache);
    assert!(!cache.work().reused);
    assert_eq!(wrapped.commands(), expected.commands());
    assert_eq!(shrunk.commands(), baseline);
}

#[test]
fn skipped_text_paint_revision_rebuilds_the_new_frame() {
    use paint_list_api::PaintList;
    let mut live = Session::new(HTML);
    let mut cache = crate::RetainedTextPaint::default();
    let source = text_child(&live.dom, "edit");
    drop(paint_edited(&mut live, &mut cache));
    assert!(live.batch(|dom| dom.set_text(source, "intermediate")));
    assert!(live.batch(|dom| dom.set_text(source, "final")));
    let updated = paint_edited(&mut live, &mut cache);
    assert!(!cache.work().reused);
    let fresh = paint_edited(&mut live, &mut crate::RetainedTextPaint::default());
    assert_eq!(updated.commands(), fresh.commands());
}
