use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_scripted_dom::ScriptedDom;
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, NodeKind, QualName};

type Page = LiveryDocument<ScriptedDom>;

fn page(css: &str) -> Page {
    let mut dom = ScriptedDom::from_serialized_document(
        "<!DOCTYPE html><html><head></head><body><p>tall</p></body></html>",
    );
    dom.drain_mutations(&mut Vec::new());
    let mut page = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[
            "body, p { margin: 0 } p { height: 2000px } .short { color: red }",
            css,
        ]),
        Device::screen(200.0, 100.0),
    );
    page.frame(200, 100).expect("frame");
    page
}

fn element(page: &Page, name: &str) -> <ScriptedDom as LayoutDom>::NodeId {
    let dom = page.dom();
    let mut waiting = vec![dom.document()];
    while let Some(node) = waiting.pop() {
        if dom.kind(node) == NodeKind::Element
            && dom
                .element_name(node)
                .is_some_and(|found| found.local.as_str() == name)
        {
            return node;
        }
        waiting.extend(dom.dom_children(node));
    }
    panic!("no {name}");
}

fn overflow(page: &Page, name: &str) -> String {
    page.computed_style(element(page, name), "overflow-y")
        .expect("overflow")
}

fn holds(page: &mut Page, html: &str, body: &str, scrolls: bool) {
    assert_eq!(overflow(page, "html"), html, "html");
    assert_eq!(overflow(page, "body"), body, "body");
    page.scroll_to(0.0);
    assert_eq!(page.scroll_by(0.0, 40.0), scrolls, "page scrolls");
}

const CASES: [(&str, &str, &str, bool); 6] = [
    ("", "visible", "visible", true),
    ("html { overflow: hidden }", "hidden", "visible", false),
    ("body { overflow: hidden }", "visible", "hidden", false),
    (
        "html { overflow: hidden } body { overflow: scroll }",
        "hidden",
        "scroll",
        false,
    ),
    (
        "html { overflow: auto } body { overflow: hidden }",
        "auto",
        "hidden",
        true,
    ),
    (
        "html { overflow: hidden } body { overflow: auto; container-type: inline-size } \
         @container (min-width: 1px) { p { color: blue } }",
        "hidden",
        "auto",
        false,
    ),
];

#[test]
fn the_viewport_takes_overflow_once_and_elements_keep_theirs() {
    for (css, html, body, scrolls) in CASES {
        println!("{css}");
        holds(&mut page(css), html, body, scrolls);
    }
}

#[test]
fn a_change_elsewhere_keeps_the_viewport_as_it_was() {
    for (css, html, body, scrolls) in CASES {
        println!("{css}");
        let mut page = page(css);
        let paragraph = element(&page, "p");
        page.mutate_dom(|dom| {
            dom.set_attribute(
                paragraph,
                QualName::new(None, Namespace::default(), LocalName::from("class")),
                "short",
            );
        });
        page.frame(200, 100).expect("frame");
        holds(&mut page, html, body, scrolls);
    }
}

#[test]
fn the_viewport_follows_a_change_of_class() {
    let css = "html.off { overflow: hidden } body.off { overflow: hidden }";
    let mut page = page(css);
    let set = |page: &mut Page, name: &str, class: &str| {
        let node = element(page, name);
        page.mutate_dom(|dom| {
            let class_name = QualName::new(None, Namespace::default(), LocalName::from("class"));
            dom.set_attribute(node, class_name, class);
        });
        page.frame(200, 100).expect("frame");
    };
    holds(&mut page, "visible", "visible", true);
    set(&mut page, "body", "off");
    holds(&mut page, "visible", "hidden", false);
    set(&mut page, "html", "off");
    holds(&mut page, "hidden", "hidden", false);
    set(&mut page, "body", "");
    holds(&mut page, "hidden", "visible", false);
    set(&mut page, "html", "");
    holds(&mut page, "visible", "visible", true);
}

#[test]
fn a_body_below_a_hidden_root_scrolls_by_itself() {
    let mut page = page("html { overflow: hidden } body { height: 50px; overflow: scroll }");
    assert!(page.scroll_at(10.0, 10.0, 0.0, 30.0));
    let body = element(&page, "body");
    assert_eq!(page.element_scroll().get(&body), Some(&(0.0, 30.0)));
    assert_eq!(page.scroll(), (0.0, 0.0));
}
