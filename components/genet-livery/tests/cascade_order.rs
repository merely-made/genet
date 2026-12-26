use std::collections::HashMap;

use genet_document_resources::ResolvedDocumentResources;
use genet_livery::{Device, InteractionStates, StylePlane, StyleSet, resolve_styles};
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};

type Id = <StaticDocument as LayoutDom>::NodeId;

fn named_elements(dom: &StaticDocument) -> HashMap<String, Id> {
    let mut found = HashMap::new();
    let mut pending = vec![dom.document()];
    pending.extend(dom.shadow_roots());
    while let Some(at) = pending.pop() {
        if dom.kind(at) == NodeKind::Element
            && let Some(id) = dom.attribute(at, &Namespace::from(""), &LocalName::from("id"))
        {
            found.insert(id.to_owned(), at);
        }
        pending.extend(dom.dom_children(at));
    }
    found
}

fn value(styles: &StylePlane<Id>, element: Id, property: &str) -> String {
    let value = if property.starts_with("--") {
        styles
            .custom_properties(element)
            .and_then(|custom| custom.get(property).cloned())
    } else {
        styles.computed_style(element, property)
    };
    value.unwrap_or_default()
}

/// The pages are random, the values are Chromium's.
#[test]
fn random_pages_cascade_as_in_chromium() {
    let lines: Vec<_> = include_str!("fixtures/cascade_pages.txt").lines().collect();
    let device = Device::screen(800.0, 600.0);
    let mut wrong = Vec::new();
    for page in lines.chunks(2) {
        let [html, expected] = page else {
            panic!("a page without values");
        };
        let dom = StaticDocument::parse(html);
        let elements = named_elements(&dom);
        let resources = ResolvedDocumentResources::discover(&dom, None);
        let sheets = StyleSet::page_resources(&resources.stylesheets);
        let styles = resolve_styles(&dom, &sheets, &device, &InteractionStates::default());
        for expected in expected.split(" | ") {
            let mut parts = expected.splitn(3, ' ');
            let (id, property) = (parts.next().unwrap(), parts.next().unwrap());
            let expected = parts.next().unwrap_or_default();
            let got = value(&styles, elements[id], property);
            if got != expected {
                wrong.push(format!(
                    "{id} {property}: {got}, Chromium {expected}\n    {html}"
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
