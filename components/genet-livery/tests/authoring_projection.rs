// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_scripted_dom::{
    ScriptedDom, html_authoring::parse_script_free_html, html_source::decode_html_document_with_map,
};
use layout_dom_api::{LayoutDom, NodeKind};
use std::rc::Rc;

fn by_id(dom: &ScriptedDom, id: &str) -> genet_scripted_dom::NodeId {
    let mut nodes = vec![dom.document()];
    loop {
        let node = nodes.pop().expect("fixture element");
        if dom
            .attributes(node)
            .any(|attr| attr.name.local.as_str() == "id" && attr.value == id)
        {
            return node;
        }
        nodes.extend(dom.dom_children(node));
    }
}

#[test]
fn projective_boxes_and_text_share_the_live_viewport_mapping() {
    let html = "<!doctype html><body><div id=card>  A   &szlig;\u{00ad} B</div>";
    let css = "html, body { margin: 0 }\
        #card { position: absolute; top: 64px; left: 90px; box-sizing: border-box;\
        width: 190px; height: 104px; margin: 0 12px 10px 0; padding: 12px;\
        border: 4px solid; font: 18px/24px sans-serif; text-transform: uppercase;\
        hyphens: none; transform-origin: 0 0;\
        transform: perspective(160px) translateZ(42px) rotateY(45deg); }";
    let decoded = Rc::new(decode_html_document_with_map(
        html.as_bytes(),
        None,
        Default::default(),
    ));
    let parsed = parse_script_free_html(decoded.clone());
    let dom = &parsed.dom;
    let body = dom
        .dom_children(dom.document())
        .find(|node| dom.kind(*node) == NodeKind::Element)
        .and_then(|html| {
            dom.dom_children(html).find(|node| {
                dom.element_name(*node)
                    .is_some_and(|name| name.local.as_str() == "body")
            })
        })
        .unwrap();
    let card = dom.dom_children(body).next().unwrap();
    let source = dom.dom_children(card).next().unwrap();
    let source_map = parsed
        .text_map(&decoded, source)
        .expect("authored text pieces");
    let mut document = LiveryDocument::new(
        parsed.dom,
        StyleSet::cambium(&[css]),
        Device::screen(320.0, 240.0),
    );
    document.frame(320, 240).expect("layout and paint");
    document
        .with_authoring_geometry(|geometry| {
            let [quads] = geometry.box_quads(card).try_into().unwrap();
            let quad = quads.border.unwrap();
            let near_w = 1.0 - 42.0 / 160.0;
            let end_w = near_w + 190.0 * 45_f32.to_radians().sin() / 160.0;
            let expected = [
                [90.0, 64.0],
                [90.0 + 190.0 * 45_f32.to_radians().cos() / end_w, 64.0],
                [
                    90.0 + 190.0 * 45_f32.to_radians().cos() / end_w,
                    64.0 + 104.0 / end_w,
                ],
                [90.0, 64.0 + 104.0 / near_w],
            ];
            for (actual, expected) in quad.into_iter().zip(expected) {
                assert!(
                    (actual[0] - expected[0]).abs() < 0.05,
                    "{actual:?} vs {expected:?}"
                );
                assert!(
                    (actual[1] - expected[1]).abs() < 0.05,
                    "{actual:?} vs {expected:?}"
                );
            }
            assert_eq!(geometry.node_at_point([107.0, 182.0]), Some(card));
            assert!(quads.content.is_some() && quads.padding.is_some() && quads.margin.is_some());
            let caret = geometry
                .caret_quad(source, 8)
                .expect("DOM byte before soft hyphen");
            let [x, y] = caret[0]
                .iter()
                .zip(caret[3])
                .map(|(start, end)| (start + end) / 2.0)
                .collect::<Vec<_>>()
                .try_into()
                .expect("two coordinates");
            let (node, byte) = geometry
                .text_position_at_point([x, y])
                .expect("projected text hit");
            assert_eq!((node, byte), (source, 8));
            let authoring = source_map.to_source(byte).expect("physical source offset");
            assert_eq!(authoring.byte, html.find('\u{00ad}').unwrap());
            assert_eq!(source_map.to_dom(authoring.byte), Some(byte));
        })
        .expect("retained geometry");
}

#[test]
fn slotted_guides_use_the_scrollport_and_flat_tree_transform() {
    let html = "<!doctype html><body style='margin:0'>\
        <div id=scroller style='width:240px;height:85px;overflow:auto'>\
        <div><template shadowrootmode=open><div style='padding-top:18px'>\
        <slot style='display:block;transform-origin:0 0;transform:translateX(24px) perspective(180px) translateZ(20px)'></slot>\
        </div></template><div id=light style='width:90px;height:47px;background:red'>slotted text</div></div>\
        <div style='height:240px'></div></div>";
    let dom = ScriptedDom::from_serialized_document(html);
    let light = by_id(&dom, "light");
    let scroller = by_id(&dom, "scroller");
    assert!(dom.assigned_slot(light).is_some());
    let mut document =
        LiveryDocument::new(dom, StyleSet::cambium(&[]), Device::screen(320.0, 240.0));
    document.frame(320, 240).expect("initial frame");
    let before = document
        .with_authoring_geometry(|frame| frame.box_quads(light)[0].border.unwrap())
        .unwrap();
    assert!(
        (before[0][0] - 24.0).abs() < 0.05,
        "slot's own transform reaches its light child: {before:?}"
    );
    assert!(document.scroll_at(50.0, 60.0, 0.0, 12.0));
    assert_eq!(document.element_scroll().get(&scroller), Some(&(0.0, 12.0)));
    document.frame(320, 240).expect("nested-scroll frame");
    document
        .with_authoring_geometry(|frame| {
            let after = frame.box_quads(light)[0].border.unwrap();
            assert!((after[0][1] - (before[0][1] - 12.0)).abs() < 0.05);
            let center = [
                (after[0][0] + after[2][0]) * 0.5,
                (after[0][1] + after[2][1]) * 0.5,
            ];
            assert_eq!(frame.node_at_point(center), Some(light));
        })
        .unwrap();
}

#[test]
fn margin_guides_include_used_auto_space_in_block_flex_and_grid() {
    let html = "<!doctype html><body><main><div id=block></div></main>\
        <main style='display:flex'><div id=flex></div></main>\
        <main style='display:grid;grid-template-columns:1fr'><div id=grid></div></main>";
    let css = "html,body { margin:0 } main { width:320px } main > div {\
        width:80px; height:25px; margin:0 auto; transform:translateX(7px) }";
    let dom = ScriptedDom::from_serialized_document(html);
    let blocks = ["block", "flex", "grid"].map(|id| by_id(&dom, id));
    let mut document =
        LiveryDocument::new(dom, StyleSet::cambium(&[css]), Device::screen(350.0, 200.0));
    document.frame(350, 200).expect("layout and paint");
    document
        .with_authoring_geometry(|geometry| {
            for (id, node) in ["block", "flex", "grid"].into_iter().zip(blocks) {
                let rects = &geometry.box_quads(node)[0];
                let border = rects.border.unwrap();
                let margin = rects.margin.unwrap();
                assert!((border[0][0] - 127.0).abs() < 0.05, "{id}: {border:?}");
                assert!((margin[0][0] - 7.0).abs() < 0.05, "{id}: {margin:?}");
                assert!((margin[1][0] - 327.0).abs() < 0.05, "{id}: {margin:?}");
            }
        })
        .unwrap();
}
