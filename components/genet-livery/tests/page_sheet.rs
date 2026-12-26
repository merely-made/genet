//! How a web page looks before its own rules.

use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_scripted_dom::ScriptedDom;
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, QualName};
use paint_list_api::{PaintCmd, PaintList};

type Page = LiveryDocument<ScriptedDom>;

fn page_on(device: Device, body: &str, css: &str) -> Page {
    let html = format!("<!doctype html><html><body>{body}</body></html>");
    let dom = ScriptedDom::from_serialized_document(&html);
    let mut page = LiveryDocument::new(dom, StyleSet::page(&[css]), device);
    page.frame(400, 300).unwrap();
    page
}

fn page(body: &str, css: &str) -> Page {
    page_on(Device::screen(400.0, 300.0).without_scripts(), body, css)
}

fn style(page: &Page, tag: &str, property: &str) -> String {
    let dom = page.dom();
    let mut open = vec![dom.document()];
    while let Some(id) = open.pop() {
        if dom.element_name(id).is_some_and(|name| &*name.local == tag) {
            return page.computed_style(id, property).unwrap_or_default();
        }
        open.extend(dom.dom_children(id).collect::<Vec<_>>().into_iter().rev());
    }
    panic!("no {tag}");
}

fn looks(body: &str, tag: &str, expected: &[(&str, &str)]) {
    let page = page(body, "");
    for (property, value) in expected {
        assert_eq!(style(&page, tag, property), *value, "{property} of {body}");
    }
}

#[test]
fn every_rule_of_the_sheet_is_understood() {
    let sheet = StyleSet::page(&[]);
    assert!(sheet.diagnostics().is_empty(), "{:?}", sheet.diagnostics());
}

#[test]
fn what_an_svg_picture_says_about_itself_is_not_shown() {
    let picture = "<svg><title>Name</title><desc>More</desc><text>Shown</text></svg>";
    looks(picture, "title", &[("display", "none")]);
    looks(picture, "desc", &[("display", "none")]);
    looks(picture, "text", &[("display", "inline")]);
}

#[test]
fn text_has_its_ordinary_marks() {
    looks("<b>x</b>", "b", &[("font-weight", "700")]);
    looks("<em>x</em>", "em", &[("font-style", "italic")]);
    looks("<code>x</code>", "code", &[("font-family", "monospace")]);
    looks(
        "<del>x</del>",
        "del",
        &[("text-decoration-line", "line-through")],
    );
    looks("<sup>x</sup>", "sup", &[("vertical-align", "super")]);
    looks(
        "<h5>x</h5>",
        "h5",
        &[("font-weight", "700"), ("display", "block")],
    );
    looks(
        "<abbr title=t>x</abbr>",
        "abbr",
        &[
            ("text-decoration-line", "underline"),
            ("text-decoration-style", "dotted"),
        ],
    );
}

#[test]
fn only_a_link_looks_like_one() {
    let blue = ("color", "rgb(0, 0, 238)");
    looks(
        "<a href='#x'>x</a>",
        "a",
        &[blue, ("text-decoration-line", "underline")],
    );
    looks(
        "<a>x</a>",
        "a",
        &[("color", "rgb(0, 0, 0)"), ("text-decoration-line", "none")],
    );
}

#[test]
fn heads_of_a_table_are_centered_unless_something_said_otherwise() {
    let table = |attribute: &str| format!("<table><tr {attribute}><th>x</th></tr></table>");
    looks(
        &table(""),
        "th",
        &[("text-align", "center"), ("font-weight", "700")],
    );
    looks(&table("align=right"), "th", &[("text-align", "right")]);
    let page = page(&table(""), "tr { text-align: end; }");
    assert_eq!(style(&page, "th", "text-align"), "end");
}

#[test]
fn boxes_have_their_ordinary_spaces() {
    looks("<dl><dd>x</dd></dl>", "dd", &[("margin-left", "40px")]);
    looks(
        "<dl dir=rtl><dd>x</dd></dl>",
        "dd",
        &[("margin-right", "40px"), ("margin-left", "0px")],
    );
    looks(
        "<ul><li><ol><li>x</li></ol></li></ul>",
        "ol",
        &[("margin-top", "0px")],
    );
    looks(
        "<fieldset>x</fieldset>",
        "fieldset",
        &[("border-top-style", "groove")],
    );
}

#[test]
fn text_that_decides_its_direction_turns_its_box() {
    looks("<p dir=auto>\u{5d0}</p>", "p", &[("direction", "rtl")]);
    looks("<p><bdi>\u{5d0}</bdi></p>", "bdi", &[("direction", "rtl")]);
    looks(
        "<p dir=rtl><bdi>x</bdi></p>",
        "bdi",
        &[("direction", "ltr")],
    );
    looks("<p dir=rtl>x</p>", "p", &[("direction", "rtl")]);
}

#[test]
fn what_scripts_replace_shows_without_them() {
    looks(
        "<noscript>x</noscript>",
        "noscript",
        &[("display", "inline")],
    );
    let scripted = page_on(Device::screen(400.0, 300.0), "<noscript>x</noscript>", "");
    assert_eq!(style(&scripted, "noscript", "display"), "none");
}

fn letters(page: &mut Page) -> usize {
    let painted = page.frame(400, 300).unwrap();
    let glyphs = |command: &PaintCmd| match command {
        PaintCmd::DrawText(run) => run.glyphs.len(),
        _ => 0,
    };
    painted.commands().iter().map(glyphs).sum()
}

#[test]
fn closed_details_show_only_their_first_summary() {
    let mut page = page(
        "<details class=d>ab<summary>cde</summary>f<p>ghij</p><summary>k</summary></details>",
        "summary { list-style: none; }",
    );
    assert_eq!(letters(&mut page), 3);
    let dom = page.dom();
    let body = dom
        .dom_children(dom.dom_children(dom.document()).last().unwrap())
        .last();
    let details = dom.dom_children(body.unwrap()).next().unwrap();
    let open = QualName::new(None, Namespace::from(""), LocalName::from("open"));
    page.mutate_dom(|dom| dom.set_attribute(details, open.clone(), ""));
    assert_eq!(letters(&mut page), 11);
    page.mutate_dom(|dom| dom.remove_attribute(details, open));
    assert_eq!(letters(&mut page), 3);
}

#[test]
fn text_alone_in_details_comes_and_goes_too() {
    let mut page = page("<details>abc</details>", "");
    assert_eq!(letters(&mut page), 0);
    let dom = page.dom();
    let body = dom
        .dom_children(dom.dom_children(dom.document()).last().unwrap())
        .last();
    let details = dom.dom_children(body.unwrap()).next().unwrap();
    let open = QualName::new(None, Namespace::from(""), LocalName::from("open"));
    page.mutate_dom(|dom| dom.set_attribute(details, open, ""));
    assert_eq!(letters(&mut page), 3);
}
