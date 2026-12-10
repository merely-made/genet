// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Grid layout through Livery: the inputs genet-livery lowers and the
//! physical boxes Buckram's grid gives back.

use super::tests::node_by_id;
use super::*;
use crate::{Device, InteractionStates, StyleSet, resolve_styles};
use genet_static_dom::StaticDocument;

/// The x span of each `#a`, `#b` box relative to `#grid`.
fn spans(html: &str, css: &str) -> Vec<(f32, f32)> {
    let dom = StaticDocument::parse(html);
    let styles = resolve_styles(
        &dom,
        &StyleSet::cambium(&[css]),
        &Device::screen(400.0, 300.0),
        &InteractionStates::default(),
    );
    let layout = layout(&dom, &styles, 400.0, 300.0).expect("layout");
    let rect = |id: &str| {
        let node = node_by_id(&dom, dom.document(), id).expect(id);
        let principal = layout.boxes().principal_box(node).expect(id);
        layout
            .fragments()
            .fragments_for_box(principal)
            .next()
            .map(TreeFragment::physical_rect)
            .expect(id)
    };
    let grid = rect("grid");
    ["a", "b"]
        .into_iter()
        .map(|id| {
            let r = rect(id);
            (r.x - grid.x, r.x - grid.x + r.width)
        })
        .collect()
}

#[test]
fn rtl_abspos_areas_use_inline_start_padding() {
    for position in ["relative", "absolute"] {
        let css = format!(
            "html, body, div {{ margin: 0; }} \
             #grid {{ position: {position}; display: grid; direction: rtl; \
                     grid-template-columns: 50px 100px; width: 150px; height: 100px; \
                     padding-left: 50px; padding-right: 80px; }} \
             #grid > div {{ position: absolute; inset: 0; }}"
        );
        let html = "<div id=grid><div id=a style='grid-column: auto / 1'></div>\
                    <div id=b style='grid-column: -1 / auto'></div></div>";
        assert_eq!(
            spans(html, &css),
            vec![(200.0, 280.0), (0.0, 50.0)],
            "{position} rtl grid"
        );
    }
}

#[test]
fn abspos_lines_of_an_empty_grid_sit_at_the_content_edge() {
    let css = "html, body, div { margin: 0; } \
               #grid { position: relative; display: grid; width: 100px; height: 100px; \
                       padding: 5px; } \
               #grid > div { position: absolute; inset: 0; }";
    let html = "<div id=grid><div id=a style='grid-area: 1 / 1 / auto / auto'></div>\
                <div id=b style='grid-area: auto / auto / 1 / 1'></div></div>";
    assert_eq!(spans(html, css), vec![(5.0, 110.0), (0.0, 5.0)]);
}

#[test]
fn an_inline_grid_occupies_its_line_as_one_atom() {
    // The line takes the grid's own box, not its items: a 200px item
    // overflows a 10px grid without widening it.
    struct Broken;
    impl crate::ImageSourceLookup for Broken {
        fn get(&self, _: &str) -> Option<&Vec<u8>> {
            None
        }
    }
    let css = "#grid { display: inline-grid; width: 10px; height: 10px; } img { width: 200px; }";
    let dom = StaticDocument::parse("<div id=grid><img id=a src=x.png></div>");
    let styles = resolve_styles(
        &dom,
        &StyleSet::cambium(&[css]),
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
    );
    let (_, layout) = layout_with_text_system(
        &dom,
        &styles,
        800.0,
        600.0,
        ViewportSizes::uniform(800.0, 600.0),
        &mut crate::TextSystem::new(),
        &Broken,
    )
    .unwrap();
    let size = |id| {
        let node = node_by_id(&dom, dom.document(), id).unwrap();
        layout.principal_fragment(node).map(|f| (f.width, f.height))
    };
    assert_eq!(size("grid"), Some((10.0, 10.0)));
    assert_eq!(size("a").map(|(width, _)| width), Some(200.0));
}

#[test]
fn fixed_track_clamp_fits_the_item_margin_box() {
    // Taffy #1362: the content-based minimum (100px) is clamped so the
    // margin box, not the border box, fits the 50px track limit.
    let css = "html, body, div { margin: 0; } \
               #grid { display: grid; grid-template-columns: minmax(auto, 50px) 10px; } \
               #a { margin-left: 20px; } #a > div { width: 100px; height: 1px; }";
    let html = "<div id=grid><div id=a><div></div></div><div id=b></div></div>";
    assert_eq!(spans(html, css), vec![(20.0, 50.0), (50.0, 60.0)]);
}
