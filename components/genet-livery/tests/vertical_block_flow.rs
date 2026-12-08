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
    rects_in(
        r#"<div class="v"><div class="a">AA</div><div class="b">B</div><div class="c">CCC</div></div>"#,
        rules,
        &["v", "a", "b", "c"],
    )
}

/// Physical rects of the elements carrying `classes` in `body`.
fn rects_in(body: &str, rules: &str, classes: &[&str]) -> Vec<[f32; 4]> {
    let dom = StaticDocument::parse(&format!("<html><body>{body}</body></html>"));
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
    classes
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
    // 60px of text plus 10% padding. An orthogonal float is not yet sized
    // by Buckram, and its fallback takes the percentage from the containing
    // block's physical width (400px) rather than its inline size: a pin.
    assert_eq!(r[0][2], 100.0, "{r:?}");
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

#[test]
fn vertical_inline_block_with_an_auto_height_parent_shrinks_to_fit() {
    let r = rects_with("body { writing-mode: vertical-rl; } .v { display: inline-block; }");
    assert_eq!(r[0], [340.0, 0.0, 60.0, 60.0], "{r:?}");
}

#[test]
fn orthogonal_float_shrinks_around_a_block_image() {
    // A horizontal block image in a vertical-rl float contributes its
    // height to the float's inline size; the float must not fill the
    // initial containing block's height instead. A pin: the same layout
    // results with or without the replaced-box admission refusal.
    let r = rects_in(
        r#"<div class="v"><img class="i" width="50" height="30"></div>"#,
        ".v { float: left; writing-mode: vertical-rl; }
         .i { display: block; writing-mode: horizontal-tb; }",
        &["v", "i"],
    );
    assert_eq!(r, [[0.0, 0.0, 50.0, 30.0]; 2], "{r:?}");
}

#[test]
fn relative_inline_block_in_a_vertical_line_is_one_column_wide() {
    // Its width is its block size, set by its content rather than by the
    // 200px-wide block it sits in.
    let r = rects_in(
        r#"<div class="v"><div class="w"><span class="s">XXX</span></div></div>"#,
        ".v { writing-mode: vertical-rl; width: 100px; height: 100px; }
         .w { width: 200px; } .s { position: relative; display: inline-block; }",
        &["s"],
    );
    assert_eq!(r[0], [80.0, 0.0, 20.0, 60.0], "{r:?}");
}

#[test]
fn vertical_block_takes_its_block_image_as_its_block_size() {
    // The image is placed by Buckram's vertical block lane: the block is as
    // wide as the image, which sits at its block-start (right) edge.
    let r = rects_in(
        r#"<div class="v"><img class="i" width="50" height="30"></div>"#,
        ".v { writing-mode: vertical-rl; } .i { display: block; }",
        &["v", "i"],
    );
    assert_eq!(r, [[0.0, 0.0, 50.0, 30.0]; 2], "{r:?}");
}

#[test]
fn block_image_with_auto_margins_centres_on_the_inline_axis() {
    let r = rects_in(
        r#"<div class="v"><img class="i" width="50" height="30"></div>"#,
        ".v { writing-mode: vertical-rl; height: 100px; } .i { display: block; margin: auto; }",
        &["v", "i"],
    );
    assert_eq!(r[1], [0.0, 35.0, 50.0, 30.0], "{r:?}");
}

#[test]
fn orthogonal_box_resolves_percentage_padding_against_its_containing_inline_size() {
    // The horizontal box's 10% padding is 10% of the vertical parent's
    // 200px inline size (its height), not of its 400px-wide available space.
    let r = rects_in(
        r#"<div class="v"><div class="a">AA</div></div>"#,
        ".v { writing-mode: vertical-rl; height: 200px; }
         .a { writing-mode: horizontal-tb; padding-left: 10%; }",
        &["v", "a"],
    );
    assert_eq!(r[1], [0.0, 0.0, 60.0, 20.0], "{r:?}");
}

#[test]
fn vertical_block_resolves_percentage_padding_against_its_inline_size() {
    let r = rects_in(
        r#"<div class="v"><div class="a">AA</div></div>"#,
        ".v { writing-mode: vertical-rl; height: 200px; } .a { padding-left: 10%; }",
        &["v", "a"],
    );
    assert_eq!(r[1][2], 40.0, "{r:?}");
}
