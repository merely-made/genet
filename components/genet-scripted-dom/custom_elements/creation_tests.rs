//! Which elements may become custom elements, and when the document asks for it.
use html5ever::ns;
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace};

use super::*;

fn html(local: &str) -> QualName {
    QualName::new(None, ns!(html), LocalName::from(local))
}

fn plain(local: &str) -> QualName {
    QualName::new(None, Namespace::from(""), LocalName::from(local))
}

#[test]
fn a_custom_name_or_an_is_value_leaves_an_element_undefined() {
    let mut dom = ScriptedDom::new();
    let states = [html("x-a"), html("div"), plain("x-a"), html("font-face")].map(|name| {
        let id = dom.create_element(name);
        dom.custom_element_state(id)
    });
    use CustomElementState::{Uncustomized, Undefined};
    assert_eq!(
        states,
        [Undefined, Uncustomized, Uncustomized, Uncustomized]
    );
    let button = dom.create_element(html("button"));
    dom.set_attribute(button, plain("is"), "x-b");
    assert_eq!(dom.custom_element_state(button), Uncustomized);
    dom.set_is_value(button, "x-b");
    assert_eq!(dom.custom_element_state(button), Undefined);
}

#[test]
fn undefined_elements_ask_for_an_upgrade_when_they_are_connected() {
    let mut dom = ScriptedDom::new();
    dom.set_reaction_recording(true);
    let root = dom.document();
    let outer = dom.create_element(html("x-a"));
    let plain = dom.create_element(html("p"));
    let inner = dom.create_element(html("x-b"));
    dom.append_child(outer, plain);
    dom.append_child(plain, inner);
    assert!(!dom.has_reaction_candidates());
    dom.append_child(root, outer);
    let asked = vec![
        ReactionCandidate::Upgradable(outer),
        ReactionCandidate::Upgradable(inner),
    ];
    assert_eq!(dom.take_reaction_candidates(), asked);
    dom.remove_child(outer);
    assert!(!dom.has_reaction_candidates());
    assert_eq!(dom.upgrade_candidates(outer, None), [outer, inner]);
    let named = dom.upgrade_candidates_named(outer, None, "x-b", None);
    assert_eq!(named, [inner]);
}

#[test]
fn a_move_inside_the_page_is_one_reaction() {
    let mut dom = ScriptedDom::new();
    dom.set_reaction_recording(true);
    let root = dom.document();
    let (first, second) = (dom.create_element(html("p")), dom.create_element(html("p")));
    let element = dom.create_element(html("x-a"));
    dom.set_custom_element_state(element, CustomElementState::Custom);
    dom.append_child(root, first);
    dom.append_child(root, second);
    dom.append_child(first, element);
    dom.take_reaction_candidates();
    dom.move_before(second, element, None);
    assert_eq!(
        dom.take_reaction_candidates(),
        [ReactionCandidate::Moved(element)]
    );
}

#[test]
fn the_is_value_outlives_its_attribute() {
    let mut dom = ScriptedDom::from_serialized_document("<body><button is=x-b>go</button>");
    let root = dom.document();
    let button = dom.upgrade_candidates(root, None)[0];
    dom.remove_attribute(button, plain("is"));
    assert_eq!(dom.is_value(button), Some("x-b"));
    let written = dom.outer_html(button);
    assert_eq!(written, "<button is=\"x-b\">go</button>");
    dom.set_attribute(button, plain("is"), "other");
    let written = dom.outer_html(button);
    assert_eq!(written, "<button is=\"other\">go</button>");
}
