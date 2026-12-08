// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Block-level children of a vertical block container stack along its
//! block axis (right to left in `*-rl`, left to right in `*-lr`).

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

/// Physical rects of `.v` and its children `.a`, `.b`, `.c`.
fn rects(container: &str) -> Vec<[f32; 4]> {
    rects_with(&format!(".v {{ height: 160px; {container} }}"))
}

fn rects_with(rules: &str) -> Vec<[f32; 4]> {
    let dom = StaticDocument::parse(
        r#"<html><body><div class="v"><div class="a">AA</div><div class="b">B</div><div class="c">CCC</div></div></body></html>"#,
    );
    let css = format!(
        "html, body {{ margin: 0; }}
         body {{ font: 20px/1 monospace; }}
         {rules}"
    );
    let styles = resolve_styles(
        &dom,
        &StyleSet::cambium(&[css.as_str()]),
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
    ["v", "a", "b", "c"]
        .iter()
        .map(|class| {
            let node = dom.first_with_class(dom.document(), class).unwrap();
            let rect = fragments.get(node).unwrap();
            [rect.x, rect.y, rect.width, rect.height]
        })
        .collect()
}

#[test]
fn floated_sideways_rl_children_stack_right_to_left() {
    let r = rects("float: left; writing-mode: sideways-rl;");
    assert_eq!(r[0], [0.0, 0.0, 60.0, 160.0], "{r:?}");
    assert_eq!(r[1], [40.0, 0.0, 20.0, 160.0], "{r:?}");
    assert_eq!(r[2], [20.0, 0.0, 20.0, 160.0], "{r:?}");
    assert_eq!(r[3], [0.0, 0.0, 20.0, 160.0], "{r:?}");
}

#[test]
fn in_flow_vertical_rl_children_stack_right_to_left() {
    let r = rects("writing-mode: vertical-rl;");
    assert_eq!(r[1][2], 20.0, "{r:?}");
    assert!(r[1][0] > r[2][0] && r[2][0] > r[3][0], "{r:?}");
}

#[test]
fn floated_vertical_lr_children_stack_left_to_right() {
    let r = rects("float: left; writing-mode: vertical-lr;");
    assert_eq!(r[0], [0.0, 0.0, 60.0, 160.0], "{r:?}");
    assert_eq!(r[1][0], 0.0, "{r:?}");
    assert_eq!(r[3][0], 40.0, "{r:?}");
}

#[test]
fn orthogonal_vertical_block_inline_size_fits_its_content() {
    // CSS Writing Modes 4 section 7.3: an auto inline size in an orthogonal
    // flow is fit-content within the initial containing block's height.
    let r = rects("writing-mode: vertical-rl; height: auto;");
    // `.a` AA, `.b` B, `.c` CCC: the longest line is 60px.
    assert_eq!(r[0][3], 60.0, "{r:?}");
}

#[test]
fn orthogonal_float_with_percentage_padding_does_not_fill_its_container() {
    // The orthogonal fit-content query refuses percentage padding; the
    // float then keeps its shrink-to-fit deferral instead of stretching to
    // the vertical body's height.
    let r = rects_with(
        "body { writing-mode: vertical-rl; }
         .v { float: left; writing-mode: horizontal-tb; padding-left: 10%; }",
    );
    assert!(r[0][2] < 300.0, "{r:?}");
}

#[test]
fn vertical_inline_block_in_a_vertical_flow_shrinks_to_fit() {
    // A vertical inline-block with auto height in a vertical parent shrinks
    // its own inline axis (CSS 2.1 section 10.3.9 in logical terms).
    let r = rects_with(
        "body { writing-mode: vertical-rl; height: 300px; }
         .v { display: inline-block; }",
    );
    assert_eq!(r[0][3], 60.0, "{r:?}");
}

#[test]
fn orthogonal_block_fits_within_its_parents_max_block_size() {
    // CSS Writing Modes 4 section 7.3: with an indefinite containing block,
    // the orthogonal box's available inline space is the smaller of the
    // parent's definite max block size and the initial containing block.
    let r = rects_with(
        ".v { max-height: 30px; } .a { writing-mode: vertical-rl; word-break: break-all; }",
    );
    assert_eq!(r[1][3], 30.0, "{r:?}");
}

#[test]
fn inline_block_in_a_vertical_line_takes_its_logical_size() {
    // An inline-block in a vertical-rl line is one column wide and as tall
    // as its text: its text measures inline sizes on the height axis.
    let r = rects("writing-mode: vertical-rl; } .a { display: inline-block;");
    assert_eq!((r[1][2], r[1][3]), (20.0, 40.0), "{r:?}");
}
