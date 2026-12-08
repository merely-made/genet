// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! The body's writing mode becomes the initial containing block's (CSS
//! Writing Modes 4 section 8), so the root box is placed and sized in an
//! orthogonal flow when the two differ.

use std::collections::HashMap;

use genet_livery::{
    InteractionStates, StyleSet, TextSystem, ViewportSizes, layout_with_text_system, resolve_styles,
};
use genet_static_dom::StaticDocument;
use layout_dom_api::LayoutDom;
use livery::media::Device;

fn ahem_text_system() -> TextSystem {
    let ahem = include_bytes!("../../../tests/wpt/tests/fonts/Ahem.ttf");
    let mut text = TextSystem::new();
    for generic in ["serif", "sans-serif", "monospace", "system-ui"] {
        text.register_generic_font_bytes(ahem.to_vec(), generic)
            .unwrap();
    }
    text
}

/// Physical rects of `html`, `body` and `.d`.
fn rects(css: &str) -> Vec<[f32; 4]> {
    let dom = StaticDocument::parse(
        r#"<html class="h"><body class="b"><div class="d"></div></body></html>"#,
    );
    let styles = resolve_styles(
        &dom,
        &StyleSet::cambium(&[css]),
        &Device::screen(400.0, 300.0),
        &InteractionStates::default(),
    );
    let (_, fragments) = layout_with_text_system(
        &dom,
        &styles,
        400.0,
        300.0,
        ViewportSizes::uniform(400.0, 300.0),
        &mut ahem_text_system(),
        &HashMap::new(),
    )
    .unwrap();
    ["h", "b", "d"]
        .iter()
        .map(|class| {
            let node = dom.first_with_class(dom.document(), class).unwrap();
            let rect = fragments.get(node).unwrap();
            [rect.x, rect.y, rect.width, rect.height]
        })
        .collect()
}

#[test]
fn vertical_rl_body_puts_the_root_at_the_right_edge() {
    let r = rects(
        "html, body { margin: 0; }
         body { writing-mode: vertical-rl; }
         .d { width: 100px; height: 100px; }",
    );
    // The horizontal root is orthogonal to the vertical-rl initial
    // containing block, so it shrinks to fit; so does the body inside it.
    assert_eq!(r[0], [300.0, 0.0, 100.0, 100.0], "{r:?}");
    assert_eq!(r[1], [300.0, 0.0, 100.0, 100.0], "{r:?}");
    assert_eq!(r[2], [300.0, 0.0, 100.0, 100.0], "{r:?}");
}

#[test]
fn absolute_root_stretches_between_its_insets() {
    for display in ["block", "flex", "grid"] {
        let r = rects(&format!(
            "html {{ display: {display}; position: absolute; left: 10px; right: 20px;
                     top: 30px; bottom: 40px; }}
             body {{ margin: 0; }}"
        ));
        assert_eq!(r[0], [10.0, 30.0, 370.0, 230.0], "{display}: {r:?}");
    }
}

#[test]
fn absolute_div_stretches_between_its_insets() {
    let r = rects(
        ".d { position: absolute; left: 10px; right: 20px; top: 30px; bottom: 40px; }
         body { margin: 0; }",
    );
    assert_eq!(r[2], [10.0, 30.0, 370.0, 230.0], "{r:?}");
}
