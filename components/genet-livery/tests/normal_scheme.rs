// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use genet_livery::{
    ColorScheme::{Dark, Light},
    Device, LiveryDocument, NormalScheme, StyleSet,
};
use genet_scripted_dom::ScriptedDom;
use layout_dom_api::{LayoutDom, NodeKind};
use netrender::vello_backends::{CpuSession, SparseResourceLimits};
use paint_list_render::translate_paint_list;

fn check(preference: genet_livery::ColorScheme, normal: NormalScheme, rule: &str, dark: bool) {
    let mut doc = LiveryDocument::new(
        ScriptedDom::from_serialized_document("<html><body></body></html>"),
        StyleSet::cambium(&[
            rule,
            "@media (prefers-color-scheme:dark) { html { margin-top:7px } }",
        ]),
        Device::screen(64., 64.),
    );
    doc.set_opaque_canvas(true);
    doc.set_preferred_color_scheme(preference);
    doc.frame(64, 64).unwrap();
    assert!(doc.set_normal_scheme(normal));
    assert!(!doc.has_current_frame());
    let list = doc.frame(64, 64).unwrap();
    assert!(!doc.set_normal_scheme(normal));
    assert!(doc.has_current_frame());
    assert_eq!(doc.preferred_color_scheme(), preference);
    let dom = doc.dom();
    let root = dom
        .dom_children(dom.document())
        .find(|n| dom.kind(*n) == NodeKind::Element)
        .unwrap();
    assert_eq!(
        doc.computed_style(root, "margin-top").as_deref() == Some("7px"),
        preference == Dark
    );
    assert_eq!(
        doc.computed_style(root, "color").unwrap(),
        if dark {
            "rgb(245, 245, 245)"
        } else {
            "rgb(0, 0, 0)"
        }
    );
    let mut cpu = CpuSession::new(SparseResourceLimits::default());
    let scene = translate_paint_list(&list).unwrap();
    let pixels = cpu.render(&scene).unwrap();
    let expected = if dark { 18 } else { 255 };
    assert_eq!(
        &pixels.data_as_u8_slice()[..4],
        &[expected, expected, expected, 255]
    );
}

#[test]
fn the_normal_scheme_neither_changes_media_queries_nor_overrides_an_explicit_scheme() {
    check(Dark, NormalScheme::Light, "", false);
    check(Dark, NormalScheme::Light, "html {color-scheme:dark}", true);
    check(
        Dark,
        NormalScheme::Light,
        "html {color-scheme:light dark}",
        true,
    );
    check(Light, NormalScheme::Dark, "", true);
}
