//! White space on its own needs no line, but a box that holds nothing else keeps its place.

use genet_livery::{Device, InteractionStates, StyleSet, layout, resolve_styles};
use genet_static_dom::StaticDocument;
use layout_dom_api::LayoutDom;

const CSS: &str = "body, td { margin: 0; padding: 0; } table { border-spacing: 0; } \
    .box { width: 30px; height: 20px; }";

/// Where the box of each named class lies, if it has one.
fn places<const N: usize>(body: &str, classes: [&str; N]) -> [Option<[f32; 4]>; N] {
    let document =
        StaticDocument::parse(&format!("<!DOCTYPE html><html><body>{body}</body></html>"));
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&[CSS]),
        &Device::screen(300.0, 200.0),
        &InteractionStates::default(),
    );
    let fragments = layout(&document, &styles, 300.0, 200.0).expect("layout");
    classes.map(|class| {
        let node = document
            .first_with_class(document.document(), class)
            .expect(class);
        let fragment = fragments.principal_fragment(node)?;
        Some([fragment.x, fragment.y, fragment.width, fragment.height])
    })
}

#[test]
fn a_blank_cell_keeps_its_column_and_a_blank_row_its_height() {
    let html = "<table><tr><td class='box a'> </td><td class='box b'>x</td><td class='box c'>\n</td></tr></table>";
    let css = "<div style='display:table'><div style='display:table-row'>\
        <div class='box a' style='display:table-cell'> </div>\
        <div class='box b' style='display:table-cell'>x</div>\
        <div class='box c' style='display:table-cell'> </div></div></div>";
    for body in [html, css] {
        let cells = places(body, ["a", "b", "c"]).map(|place| place.expect("a cell")[0]);
        assert_eq!(cells, [0.0, 30.0, 60.0], "{body}");
    }
    let rows = "<table><tr><td class='box a'> </td></tr><tr><td class='box b'>x</td></tr></table>";
    let [first, second] = places(rows, ["a", "b"]).map(|place| place.expect("a cell"));
    assert_eq!((first[1], first[3]), (0.0, 20.0));
    assert!(second[1] >= 20.0, "{second:?}");
}

#[test]
fn a_blank_inline_block_between_blocks_is_laid_out() {
    for display in ["inline-block", "inline-flex", "inline-grid", "inline-table"] {
        let body = format!(
            "<div class='box a'></div><div class='box b' style='display:{display}'>\n</div><div class='box c'></div>"
        );
        let [_, blank, last] = places(&body, ["a", "b", "c"]);
        let blank = blank.expect(display);
        assert_eq!(
            (blank[1], blank[2], blank[3]),
            (20.0, 30.0, 20.0),
            "{display}"
        );
        assert!(last.expect("the next block")[1] >= 40.0, "{display}");
    }
}

#[test]
fn white_space_between_blocks_makes_no_line() {
    let body = "<div class='box a'></div> <span> </span>\n<div class='box b'></div>";
    let [_, second] = places(body, ["a", "b"]);
    assert_eq!(second.expect("a block")[1], 20.0);
}
