use std::collections::HashMap;

use genet_livery::{
    InteractionStates, ScrollMetrics, StyleSet, TextSystem, ViewportSizes, layout_with_text_system,
    page_extent, resolve_styles, scroll_metrics,
};
use genet_static_dom::StaticDocument;
use layout_dom_api::LayoutDom;
use livery::media::Device;

const SHEET: &str = "html, body { margin: 0; } body { font: 10px/1 monospace; } \
    .s { overflow: hidden; width: 100px; height: 50px; } \
    .big { width: 300px; height: 200px; } .small { width: 20px; height: 20px; }";

type Size = (f32, f32);

fn measure(text: &mut TextSystem, css: &str, body: &str) -> (Option<ScrollMetrics>, Size) {
    let html = format!("<!DOCTYPE html><html><body>{body}</body></html>");
    let dom = StaticDocument::parse(&html);
    let (width, height) = (800.0, 600.0);
    let styles = resolve_styles(
        &dom,
        &StyleSet::cambium(&[SHEET, css]),
        &Device::screen(width, height),
        &InteractionStates::default(),
    );
    let (styles, layout) = layout_with_text_system(
        &dom,
        &styles,
        width,
        height,
        ViewportSizes::uniform(width, height),
        text,
        &HashMap::new(),
    )
    .unwrap();
    let scroller = dom.first_with_class(dom.document(), "s");
    let scroller = scroller.map(|node| scroll_metrics(&dom, &styles, &layout, node).unwrap());
    let page = page_extent(&styles, &layout);
    (scroller, (page.0.max(width), page.1.max(height)))
}

fn compare(cases: &[Case]) {
    let mut text = TextSystem::new();
    let ahem = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");
    text.register_generic_font_bytes(ahem.to_vec(), "monospace")
        .unwrap();
    let mut wrong = Vec::new();
    for (name, css, body, scroller, page) in cases {
        let (found, found_page) = measure(&mut text, css, body);
        let found = found.map(|metrics| metrics.scroll);
        if scroller.is_some() && found != *scroller {
            wrong.push(format!("{name}: {found:?}, not {scroller:?}"));
        }
        if page.is_some_and(|page| page != found_page) {
            wrong.push(format!("{name}: the page is {found_page:?}, not {page:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn what_can_be_scrolled_to_is_as_large_as_in_chromium() {
    compare(CASES);
}

#[test]
fn a_box_that_does_not_scroll_counts_its_padding_but_no_margins() {
    compare(UNSCROLLED);
}

#[path = "scroll_sizes/reachability.rs"]
mod reachability;

type Case = (
    &'static str,
    &'static str,
    &'static str,
    Option<Size>,
    Option<Size>,
);

const CASES: &[Case] = &[
    (
        "a large child",
        "",
        "<div class=s><div class=big></div></div>",
        Some((300.0, 200.0)),
        None,
    ),
    (
        "an inline-block and the space after it",
        ".s { line-height: 0; }",
        r#"<div class=s><div style="display: inline-block; width: 0; height: 200px; margin-bottom: 50px"></div> </div>"#,
        Some((100.0, 250.0)),
        None,
    ),
    (
        "letters below their line and a padding",
        ".s { line-height: 0; padding: 0 0 5px; }",
        r#"<div class=s><div style="display: inline-block; width: 0; height: 200px; margin-bottom: 50px"></div>x</div>"#,
        Some((100.0, 255.0)),
        None,
    ),
    (
        "a relative inline-block and a padding",
        ".s { line-height: 0; padding: 0 0 5px; }",
        r#"<div class=s><div style="display: inline-block; width: 0; height: 200px; margin-bottom: 50px; position: relative; top: -1000px"></div></div>"#,
        Some((100.0, 255.0)),
        None,
    ),
    (
        "a relative span and a padding",
        ".s { padding: 0 5px 5px; white-space: nowrap; }",
        r#"<div class=s><span style="position: relative; top: 100px; left: 30px">xxxxxxxxxxxxxxxxxxxx</span></div>"#,
        Some((235.0, 110.0)),
        None,
    ),
    (
        "a span with a margin and a padding",
        ".s { padding: 0 5px 5px; white-space: nowrap; }",
        r#"<div class=s><span style="margin-right: 30px">xxxxxxxxxxxxxxxxxxxx</span></div>"#,
        Some((240.0, 55.0)),
        None,
    ),
    (
        "an inline-block with margins and a padding",
        ".s { padding: 0 5px 5px; }",
        r#"<div class=s><b style="display: inline-block; width: 150px; margin-right: 30px; height: 70px; margin-bottom: -10px"></b></div>"#,
        Some((190.0, 70.0)),
        None,
    ),
    (
        "a contained child",
        "",
        r#"<div class=s><div class=small style="contain: layout"><div class=big></div></div></div>"#,
        Some((100.0, 50.0)),
        None,
    ),
    (
        "a child contained for painting",
        "",
        r#"<div class=s><div class=small style="contain: paint"><div class=big></div></div></div>"#,
        Some((100.0, 50.0)),
        None,
    ),
    (
        "a child contained for size only",
        "",
        r#"<div class=s><div class=small style="contain: size"><div class=big></div></div></div>"#,
        Some((300.0, 200.0)),
        None,
    ),
    (
        "an inline child can not be contained",
        "",
        r#"<div class=s><span style="contain: layout"><b class=big style="display: inline-block; vertical-align: top"></b></span></div>"#,
        Some((300.0, 200.0)),
        None,
    ),
    (
        "a table row can not be contained",
        "",
        r#"<div class=s><div style="display: table"><div style="display: table-row; contain: layout"><div style="display: table-cell"><div style="width: 0"><div class=big></div></div></div></div></div></div>"#,
        Some((300.0, 200.0)),
        None,
    ),
    (
        "a table cell can be contained",
        "",
        r#"<div class=s><div style="display: table"><div style="display: table-cell; contain: layout"><div style="width: 0"><div class=big></div></div></div></div></div>"#,
        Some((100.0, 200.0)),
        None,
    ),
    (
        "a child that hides what overflows",
        "",
        r#"<div class=s><div class=small style="overflow: hidden"><div class=big></div></div></div>"#,
        Some((100.0, 50.0)),
        None,
    ),
    (
        "a child that clips one axis",
        "",
        r#"<div class=s><div class=small style="overflow-x: clip"><div class=big></div></div></div>"#,
        Some((100.0, 200.0)),
        None,
    ),
    (
        "a positioned box that belongs to a box outside",
        "",
        r#"<div style="position: relative"><div class=s><div class=big style="position: absolute"></div></div></div>"#,
        Some((100.0, 50.0)),
        None,
    ),
    (
        "a positioned box that belongs to the scroller",
        "",
        r#"<div class=s style="position: relative"><div class=big style="position: absolute; top: 5px; left: 5px"></div></div>"#,
        Some((305.0, 205.0)),
        None,
    ),
    (
        "a positioned box that leaves a clipping box",
        "",
        r#"<div class=s style="position: relative"><div class="i small" style="overflow: hidden"><div><div class=big style="position: absolute; top: 5px; left: 5px"></div></div></div></div>"#,
        Some((305.0, 205.0)),
        None,
    ),
    (
        "a positioned box that leaves a clipping box for a contained one",
        "",
        r#"<div class=s style="position: relative"><div class=small style="contain: layout"><div class=small style="overflow: hidden"><div class=big style="position: absolute; top: 5px; left: 5px"></div></div></div></div>"#,
        Some((100.0, 50.0)),
        None,
    ),
    (
        "a fixed box",
        "",
        r#"<div class=s style="position: relative"><div class=big style="position: fixed; width: 900px; height: 900px"></div></div>"#,
        Some((100.0, 50.0)),
        Some((800.0, 600.0)),
    ),
    (
        "a fixed box in a transformed scroller",
        "",
        r#"<div class=s style="transform: translateX(0)"><div class=big style="position: fixed; top: 5px; left: 5px"></div></div>"#,
        Some((305.0, 205.0)),
        Some((800.0, 600.0)),
    ),
    (
        "a positioned box in a fixed one",
        "",
        r#"<div class=small style="position: fixed"><div style="position: absolute; width: 900px; height: 900px"></div></div>"#,
        None,
        Some((800.0, 600.0)),
    ),
    (
        "text that does not wrap",
        "",
        r#"<div class=s style="white-space: nowrap">xxxxxxxxxxxxxxxxxxxx</div>"#,
        Some((200.0, 50.0)),
        None,
    ),
    (
        "text in a contained block",
        "",
        r#"<div class=s><div class=small style="contain: layout; white-space: nowrap">xxxxxxxxxxxxxxxxxxxx<br>x<br>x<br>x<br>x<br>x<br>x</div></div>"#,
        Some((100.0, 50.0)),
        None,
    ),
    (
        "a hidden box counts",
        "",
        r#"<div class=s><div class=big style="visibility: hidden"></div></div>"#,
        Some((300.0, 200.0)),
        None,
    ),
    (
        "a box to the left does not",
        "",
        r#"<div class=s><div class=small style="margin-left: -50px; margin-top: -30px"></div></div>"#,
        Some((100.0, 50.0)),
        None,
    ),
    (
        "padding after a large block",
        "",
        r#"<div class=s style="padding: 10px"><div class=big></div></div>"#,
        Some((320.0, 220.0)),
        None,
    ),
    (
        "padding after a positioned box",
        "",
        r#"<div class=s style="padding: 10px; position: relative"><div class=big style="position: absolute; top: 0; left: 0"></div></div>"#,
        Some((300.0, 200.0)),
        None,
    ),
    (
        "padding after text",
        "",
        r#"<div class=s style="padding: 10px; white-space: nowrap">xxxxxxxxxxxxxxxxxxxx</div>"#,
        Some((220.0, 70.0)),
        None,
    ),
    (
        "a margin after a large block",
        "",
        r#"<div class=s><div class=big style="margin: 7px"></div></div>"#,
        Some((314.0, 214.0)),
        None,
    ),
    (
        "the page with an inner scroller",
        "",
        r#"<div class=s><div style="width: 1000px; height: 900px"></div></div>"#,
        None,
        Some((800.0, 600.0)),
    ),
    (
        "the page with a large box",
        "",
        r#"<div style="width: 1000px; height: 900px"></div>"#,
        None,
        Some((1000.0, 900.0)),
    ),
    (
        "the page with a contained box",
        "",
        r#"<div class=small style="contain: layout"><div style="width: 1000px; height: 900px"></div></div>"#,
        None,
        Some((800.0, 600.0)),
    ),
    (
        "the page with long text",
        "",
        r#"<div class=small style="white-space: nowrap">xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx</div>"#,
        None,
        Some((1000.0, 600.0)),
    ),
    (
        "the page with a positioned box",
        "",
        r#"<div style="position: absolute; left: 900px; top: 700px" class=small></div>"#,
        None,
        Some((920.0, 720.0)),
    ),
    (
        "the page with a positioned box in a clipping block",
        "",
        r#"<div class=small style="overflow: hidden"><div style="position: absolute; left: 900px; top: 700px" class=small></div></div>"#,
        None,
        Some((920.0, 720.0)),
    ),
    (
        "the page with a body that hides what overflows",
        "html { overflow: visible } body { overflow: hidden; height: 100px }",
        r#"<div style="width: 1000px; height: 900px"></div>"#,
        None,
        Some((1000.0, 900.0)),
    ),
    (
        "a relative child",
        "",
        r#"<div class=s style="padding: 10px"><div class=big style="position: relative; left: 30px; top: 40px"></div></div>"#,
        Some((340.0, 250.0)),
        None,
    ),
    (
        "a floating child",
        "",
        r#"<div class=s style="padding: 10px"><div class=big style="float: left; margin: 5px"></div></div>"#,
        Some((330.0, 230.0)),
        None,
    ),
    (
        "a large box in a small child",
        "",
        r#"<div class=s style="padding: 10px"><div class=small style="margin: 9px"><div class=big></div></div></div>"#,
        Some((319.0, 219.0)),
        None,
    ),
    (
        "items of a flexbox",
        "",
        r#"<div class=s style="display: flex; padding: 10px"><div class=big style="flex: none; margin: 5px"></div><div class=big style="flex: none; margin: 5px"></div></div>"#,
        Some((640.0, 230.0)),
        None,
    ),
    (
        "items of a grid",
        "",
        r#"<div class=s style="display: grid; padding: 10px"><div class=big style="margin: 5px"></div></div>"#,
        Some((330.0, 230.0)),
        None,
    ),
    (
        "a negative margin after a block",
        "",
        r#"<div class=s style="padding: 10px"><div class=big style="margin-bottom: -50px; margin-right: -30px"></div></div>"#,
        Some((310.0, 210.0)),
        None,
    ),
    (
        "an inline-block",
        "",
        r#"<div class=s style="padding: 10px"><div class=big style="display: inline-block; margin: 5px; vertical-align: top"></div></div>"#,
        Some((330.0, 230.0)),
        None,
    ),
    (
        "a table",
        "",
        r#"<div class=s style="padding: 10px"><div style="display: table; margin: 5px"><div class=big></div></div></div>"#,
        Some((330.0, 230.0)),
        None,
    ),
    (
        "text and a block",
        "",
        r#"<div class=s style="padding: 10px">xx<div class=small></div>xx<br>xx<br>xx<br>xx<br>xx<br>xx</div>"#,
        Some((120.0, 110.0)),
        None,
    ),
    (
        "an empty scroller",
        "",
        r#"<div class=s style="padding: 10px"></div>"#,
        Some((120.0, 70.0)),
        None,
    ),
    (
        "a border",
        "",
        r#"<div class=s style="padding: 10px; border: 3px solid"><div class=big></div></div>"#,
        Some((320.0, 220.0)),
        None,
    ),
    (
        "a scroller inside a line",
        "",
        r#"<span>xx<div class=s style="display: inline-block; padding: 10px"><div class=big></div></div></span>"#,
        Some((320.0, 220.0)),
        None,
    ),
];

const UNSCROLLED: &[Case] = &[
    (
        "a bottom margin that collapses out of its box",
        ".s { overflow: visible; height: auto }",
        r#"<div class=s style="padding-top: 3px"><div class=big style="margin: 20px 10px"></div></div>"#,
        Some((310.0, 223.0)),
        None,
    ),
    (
        "a bottom margin above padding",
        ".s { overflow: visible }",
        r#"<div class=s style="padding: 3px"><div class=big style="margin: 20px 10px"></div></div>"#,
        Some((316.0, 226.0)),
        None,
    ),
    (
        "margins in a flow root",
        ".s { overflow: visible; height: auto; display: flow-root }",
        r#"<div class=s><div class=big style="margin: 20px 10px"></div></div>"#,
        Some((310.0, 240.0)),
        None,
    ),
    (
        "margins in a contained box",
        ".s { overflow: visible; contain: layout }",
        r#"<div class=s style="padding: 3px"><div class=big style="margin: 20px 10px"></div></div>"#,
        Some((316.0, 226.0)),
        None,
    ),
    (
        "margins of items",
        ".s { overflow: visible; display: flex }",
        r#"<div class=s style="padding: 3px"><div class=big style="margin: 20px 10px; flex: none"></div></div>"#,
        Some((316.0, 226.0)),
        None,
    ),
    (
        "a last margin along vertical lines",
        ".s { overflow: visible; writing-mode: vertical-lr }",
        r#"<div class=s style="padding: 3px"><div class=big style="margin: 20px 10px"></div></div>"#,
        Some((316.0, 226.0)),
        None,
    ),
    (
        "margins beside an axis that scrolls",
        ".s { overflow: scroll clip }",
        r#"<div class=s style="padding: 3px"><div class=big style="margin: 20px 10px"></div></div>"#,
        Some((326.0, 226.0)),
        None,
    ),
    (
        "a negative last margin",
        ".s { overflow: visible; height: auto; width: 20px }",
        r#"<div class=s style="padding: 10px 20px"><div class=small style="margin: -5px -7px; width: auto"></div></div>"#,
        Some((60.0, 30.0)),
        None,
    ),
    (
        "text in a box that clips",
        ".s { overflow: clip }",
        r#"<div class=s style="padding: 3px; width: 10px; height: 5px">xxx</div>"#,
        Some((36.0, 16.0)),
        None,
    ),
    (
        "padding beside an axis that clips",
        ".s { overflow: scroll clip }",
        r#"<div class=s style="padding: 3px"><div class=big></div></div>"#,
        Some((306.0, 206.0)),
        None,
    ),
    (
        "a field of one line",
        ".s { font: 30px/1 monospace; border: 0; height: 20px; padding: 3px; box-sizing: content-box }",
        "<input class=s value=x>",
        Some((106.0, 26.0)),
        None,
    ),
];

#[test]
fn the_client_size_of_a_table_holds_its_borders() {
    let mut text = TextSystem::new();
    for (display, client) in [
        ("block", (106.0, 56.0)),
        ("inline-block", (106.0, 56.0)),
        ("table", (116.0, 66.0)),
        ("inline-table", (116.0, 66.0)),
    ] {
        let css = format!(
            ".s {{ display: {display}; box-sizing: content-box; border: 5px solid; padding: 3px }}"
        );
        let (metrics, _) = measure(&mut text, &css, "<div class=s><div></div></div>");
        assert_eq!(metrics.unwrap().client, client, "{display}");
    }
}
