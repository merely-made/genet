//! A component with very many children.

use genet_scripted_dom::ScriptedDom;
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, QualName, ShadowRootInit};

fn html(local: &str) -> QualName {
    let ns = Namespace::from("http://www.w3.org/1999/xhtml");
    QualName::new(None, ns, LocalName::from(local))
}

#[test]
fn a_component_holds_a_hundred_thousand_children() {
    let mut dom = ScriptedDom::new();
    let host = dom.create_element(html("div"));
    dom.append_child(dom.document(), host);
    let root = dom.attach_shadow(host, ShadowRootInit::default()).unwrap();
    let slot = dom.create_element(html("slot"));
    dom.append_child(root, slot);
    let mut children = Vec::new();
    for at in 0..100_000 {
        let child = dom.create_element(html("p"));
        match at % 2 {
            0 => dom.append_child(host, child),
            _ => dom.insert_before(host, child, children.last().copied()),
        }
        children.push(child);
    }
    let shown: Vec<_> = dom.dom_children(host).collect();
    assert_eq!(dom.assigned_nodes_of(slot), shown);
    for child in children.into_iter().rev() {
        dom.remove_child(child);
    }
    assert!(dom.assigned_nodes_of(slot).is_empty());
}
