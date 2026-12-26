//! An inline element without content is on its line, and nowhere else.

use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_scripted_dom::ScriptedDom;
use layout_dom_api::{LayoutDom, LocalName, Namespace};

type Page = LiveryDocument<ScriptedDom>;

fn page(body: &str) -> Page {
    let html = format!("<!doctype html><html><body>{body}</body></html>");
    let dom = ScriptedDom::from_serialized_document(&html);
    let sheet = StyleSet::page(&["body { margin: 0; font: 20px/30px monospace; }"]);
    let mut page = LiveryDocument::new(dom, sheet, Device::screen(400.0, 300.0));
    page.frame(400, 300).unwrap();
    page
}

fn named(page: &Page, wanted: &str) -> <ScriptedDom as LayoutDom>::NodeId {
    let dom = page.dom();
    let mut open = vec![dom.document()];
    while let Some(id) = open.pop() {
        if dom.attribute(id, &Namespace::from(""), &LocalName::from("id")) == Some(wanted) {
            return id;
        }
        open.extend(dom.dom_children(id));
    }
    panic!("no {wanted}");
}

fn assert_link_is_hit(page: &Page, empty: &str) -> genet_livery::Fragment {
    let link = named(page, "link");
    let on = page.retained_layout().unwrap().get(link).unwrap().clone();
    let hit = page.hit_test(on.x + 10.0, on.y + 10.0).unwrap();
    assert!(hit == link || page.dom().parent(hit) == Some(link), "{empty}");
    on
}

#[test]
fn a_link_beside_a_space_can_be_clicked() {
    let space = "<span> </span>";
    assert_link_is_hit(&page(&format!("<p><a id=link href=x>link</a>{space}</p>")), space);
}

#[test]
fn a_link_beside_an_empty_element_can_be_clicked() {
    for empty in [
        "<span id=empty></span>",
        "<span id=empty><span></span></span>",
        "<span id=empty><span><span></span></span></span>",
        "<span id=empty><br></span>",
        "<a id=empty href=x><i style='display: none'>x</i></a>",
        "<span id=empty style='position: relative'></span>",
    ] {
        let page = page(&format!("<p><a id=link href=x>link</a>{empty}</p>"));
        let on = assert_link_is_hit(&page, empty);
        let layout = page.retained_layout().unwrap();
        let place = layout.get(named(&page, "empty")).unwrap();
        assert_eq!(place.width, 0.0, "{empty}");
        assert!((place.x - (on.x + on.width)).abs() < 1.0, "{empty}");
        assert!(place.y < on.y + 1.0, "{empty}");
        assert!(place.y + place.height > on.y + on.height - 1.0, "{empty}");
    }
}

#[test]
fn an_empty_element_on_the_second_line_is_there() {
    let page = page("<p id=text>one<br>two<span id=empty></span></p>");
    let layout = page.retained_layout().unwrap();
    let text = layout.get(named(&page, "text")).unwrap();
    let place = layout.get(named(&page, "empty")).unwrap();
    assert!(place.y >= text.y + 30.0);
    assert!(place.x > text.x + 20.0 && place.width == 0.0);
}
