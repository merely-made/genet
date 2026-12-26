//! What scripts say of an element without an attribute.
use document_session_api::DocumentA11yRole as Role;
use layout_dom_api::LayoutDomMut;

use super::table_fixture::{attr, by_id};
use super::test_page::page;

#[test]
fn defaults_hold_until_an_attribute_says_otherwise() {
    let mut page = page("<x-knob id=k>10</x-knob><p id=l>Loud</p><p id=m>Soft</p>");
    let [k, l, m] = ["k", "l", "m"].map(|id| by_id(&page.dom, id));
    page.changed(|dom| {
        dom.set_default_attribute(k, "role", Some("slider"));
        dom.set_default_attribute(k, "aria-label", Some("Volume"));
        dom.set_default_attribute(k, "aria-valuenow", Some("4"));
    });
    assert_eq!(page.read("k").role, Role::Slider);
    assert_eq!(page.native("k").label(), Some("Volume"));
    assert_eq!(page.native("k").numeric_value(), Some(4.0));
    page.changed(|dom| dom.link_elements(k, "aria-labelledby", true, Some(vec![l])));
    assert_eq!(page.native("k").label(), Some("Loud"));
    page.changed(|dom| dom.set_attribute(k, attr("aria-labelledby"), "m"));
    assert_eq!(page.native("k").label(), Some("Soft"));
    page.changed(|dom| dom.link_elements(k, "aria-labelledby", false, Some(vec![m, l, m])));
    assert_eq!(page.native("k").label(), Some("Soft Loud"));
    page.changed(|dom| dom.set_inner_html(l, "Louder"));
    assert_eq!(page.native("k").label(), Some("Soft Louder"));
    page.changed(|dom| {
        dom.remove_attribute(k, attr("aria-labelledby"));
        dom.link_elements(k, "aria-labelledby", true, None);
        dom.set_attribute(k, attr("role"), "button");
    });
    assert_eq!(page.read("k").role, Role::Button);
    assert_eq!(page.native("k").label(), Some("Volume"));
}
