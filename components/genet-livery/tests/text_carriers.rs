use std::collections::HashMap;

use genet_livery::{Carrier, Device, LiveryDocument, StyleSet, ancestor_scroll, carrier, carriers};
use genet_static_dom::StaticDocument;
use layout_dom_api::LayoutDom;

#[test]
fn text_moves_with_its_box_even_through_display_contents() {
    let dom = StaticDocument::parse(
        "<!DOCTYPE html><body><div><span>Read me</span><p>Below</p></div></body>",
    );
    let mut page = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[
            "body { height: 1200px; margin: 0 }
             div { position: fixed; top: 20px; left: 10px; width: 100px; height: 60px; overflow: auto }
             span { display: contents }
             p { height: 300px }",
        ]),
        Device::screen(240.0, 160.0),
    );
    page.frame(240, 160).unwrap();
    assert!(page.scroll_by(0.0, 300.0));
    page.frame(240, 160).unwrap();
    let dom = page.dom();
    let mut open = vec![dom.document()];
    let panel = loop {
        let id = open.pop().unwrap();
        if dom
            .element_name(id)
            .is_some_and(|name| &*name.local == "div")
        {
            break id;
        }
        open.extend(dom.dom_children(id));
    };
    let span = dom.dom_children(panel).next().unwrap();
    let text = dom.dom_children(span).next().unwrap();
    let layout = page.retained_layout().unwrap();
    assert!(layout.boxes().principal_box(text).is_none());
    assert_eq!(carrier(layout, text), Carrier::Node(panel));
    assert_eq!(carriers(layout, text).collect::<Vec<_>>(), [panel]);
    assert_eq!(carrier(layout, panel), Carrier::Window);
    assert_eq!(carrier(layout, span), Carrier::Page);
    let offsets = HashMap::from([(panel, (0.0, 35.0))]);
    assert_eq!(ancestor_scroll(layout, &offsets, text), (0.0, -265.0));
}
