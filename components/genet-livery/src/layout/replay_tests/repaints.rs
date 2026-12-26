use super::*;

const PAINTED: [&str; 16] = [
    "background-color: red",
    "outline: 2px solid red",
    "outline: 3px dotted; outline-offset: -4px",
    "outline: auto red",
    "border-color: red blue",
    "box-shadow: 0 0 2px 1px red",
    "box-shadow: 0 1px 2px red, inset 0 0 1px blue",
    "text-shadow: 1px 1px red, 0 0 4px blue",
    "opacity: 0.5",
    "accent-color: red",
    "visibility: hidden",
    "color: red",
    "text-decoration: underline",
    "text-decoration: line-through dashed red 3px; text-underline-offset: 2px",
    "text-decoration: underline; text-decoration-inset: 2px -3px",
    "text-decoration-skip-ink: none; text-underline-position: under",
];

fn table(borders: &str) -> Page {
    let rows = (0..4).map(|index| {
        format!(
            "<tr id=r{index}><td>row {index}</td><td id=c{index}><b id=b{index}>end</b></td></tr>"
        )
    });
    let rows = rows.collect::<String>();
    Page::new(&format!(
        "<html><body><div id=head>title</div><div id=body>\
         <table id=rows style=\"border-collapse: {borders}\">{rows}</table></div>\
         <div id=foot>foot</div></body></html>"
    ))
}

fn styled(id: &'static str, style: &'static str) -> impl FnOnce(&mut ScriptedDom) {
    move |dom| {
        let node = by_id(dom, id);
        dom.set_attribute(node, attr("style"), style);
    }
}

#[track_caller]
fn repaints(page: &mut Page, id: &'static str, style: &'static str) {
    let retained = page.change(styled(id, style));
    assert!(retained, "{id}, {style:?}: {:?}", page.work.route);
    assert_eq!(page.work.formatted_fragments, 0, "{id}, {style:?}");
    page.equals_a_full_layout();
}

#[test]
fn what_is_only_painted_again_lays_out_nothing() {
    for style in PAINTED {
        for (mut page, ids) in [
            (Page::new(&list_html(12)), ["r4", "b5", "r6"]),
            (table("separate"), ["c1", "c2", "b3"]),
        ] {
            for id in ids {
                repaints(&mut page, id, style);
                repaints(&mut page, id, "");
            }
        }
    }
    let mut page = table("separate");
    repaints(
        &mut page,
        "r1",
        "background-color: red; outline: 2px solid red",
    );
    repaints(&mut page, "r1", "");
}

#[test]
fn text_from_the_style_sheet_is_painted_again_with_its_element() {
    let mut page = Page::new(
        "<html><body><div id=head class=marked>one</div>\
         <ul id=rows><li id=body>two</li></ul><div id=foot>three</div></body></html>",
    );
    for style in [
        "color: red",
        "visibility: hidden",
        "text-decoration: underline",
        "color: red; opacity: 0.5; outline: 1px solid red",
    ] {
        for id in ["head", "body"] {
            repaints(&mut page, id, style);
            repaints(&mut page, id, "");
        }
    }
    page.holds(5, styled("head", "color: red; font-size: 12px"));
    assert!(page.work.formatted_fragments > 0);
}

#[test]
fn what_is_painted_and_moves_something_is_laid_out() {
    let mut page = Page::new(&list_html(12));
    for style in [
        "outline: 2px solid red; padding: 9px",
        "border: 3px solid red",
    ] {
        page.holds(20, styled("r4", style));
        assert!(page.work.formatted_fragments > 0, "{style}");
    }
}

#[test]
fn a_shared_border_takes_its_colour_from_the_layout() {
    let mut page = table("collapse; border: 2px solid black");
    repaints(&mut page, "c1", "outline: 1px solid red");
    let red = "border-collapse: collapse; border: 2px solid red";
    let refused = !page.change(styled("rows", red));
    assert!(refused, "{:?}", page.work.route);
}

#[test]
fn hidden_and_shown_again_keeps_a_first_letter_right() {
    let mut page = Page::new(&list_html(12));
    page.sheets = StyleSet::cambium(&[CSS, "#r4::first-letter { color: red; }"]);
    (page.styles, page.layout) = fresh_layout(&page.dom, &page.sheets, &mut page.text);
    page.session = IncrementalStyle::new();
    let (device, states) = (Device::screen(WIDTH, HEIGHT), InteractionStates::default());
    page.session
        .update(&page.dom, &page.sheets, &device, &states, &[]);
    for style in [
        "visibility: hidden",
        "",
        "outline: 1px solid red",
        "",
        "color: blue",
        "",
    ] {
        let retained = page.change(styled("r4", style));
        assert!(retained, "{style:?}: {:?}", page.work.route);
        page.equals_a_full_layout();
    }
}
