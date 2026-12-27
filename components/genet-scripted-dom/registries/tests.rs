//! Which set of definitions an element, a shadow root and a document belong to.
use html5ever::ns;
use layout_dom_api::{
    LayoutDom, LayoutDomMut, LocalName, QualName, ShadowRootInit, ShadowRootMode,
    SlotAssignmentMode,
};

use super::ElementRegistry::{Global, KeptNull, Null, Scoped};
use super::*;
use crate::MarkupOptions;

fn element(dom: &mut ScriptedDom, local: &str) -> NodeId {
    dom.create_element(QualName::new(None, ns!(html), LocalName::from(local)))
}

fn mark(dom: &mut ScriptedDom, id: NodeId, attribute: &str) {
    let name = QualName::new(None, ns!(), LocalName::from(attribute));
    dom.set_attribute(id, name, "");
}

fn shadow(dom: &mut ScriptedDom, host: NodeId) -> NodeId {
    let init = ShadowRootInit {
        mode: ShadowRootMode::Open,
        delegates_focus: false,
        clonable: false,
        serializable: true,
        slot_assignment: SlotAssignmentMode::Named,
    };
    dom.attach_shadow(host, init).expect("shadow root")
}

#[test]
fn new_content_takes_the_registry_of_its_place() {
    let mut dom = ScriptedDom::new();
    let fragment = dom.create_fragment();
    let [outer, kept, inner, last] = ["div", "x-a", "x-b", "x-c"].map(|n| element(&mut dom, n));
    dom.append_child(fragment, outer);
    dom.append_child(outer, kept);
    dom.append_child(kept, inner);
    dom.append_child(outer, last);
    dom.set_registry(kept, KeptNull);
    dom.inherit_registries(fragment, Scoped(3));
    let found = [outer, kept, inner, last].map(|id| dom.registry(id));
    assert_eq!(found, [Scoped(3), KeptNull, Null, Scoped(3)]);
    assert_eq!(dom.registry_for_children(kept), Null);
    assert_eq!(dom.registry_for_children(fragment), Global);
}

#[test]
fn a_scoped_registry_learns_each_document_once() {
    let mut dom = ScriptedDom::new();
    dom.set_reaction_recording(true);
    let document = dom.document();
    let [host, first, second, without] = ["div", "x-a", "x-b", "x-c"].map(|n| element(&mut dom, n));
    let root = shadow(&mut dom, host);
    dom.set_registry(root, Scoped(1));
    dom.set_registry(first, Scoped(1));
    dom.set_registry(second, Scoped(2));
    dom.set_registry(without, Null);
    for child in [first, second, without] {
        dom.append_child(root, child);
    }
    assert!(!dom.has_reaction_candidates());
    dom.append_child(document, host);
    let used = |registry| ReactionCandidate::RegistryUsed { document, registry };
    let wanted = vec![
        used(1),
        ReactionCandidate::Upgradable(first),
        used(2),
        ReactionCandidate::Upgradable(second),
    ];
    assert_eq!(dom.take_reaction_candidates(), wanted);
    dom.remove_child(host);
    dom.append_child(document, host);
    assert_eq!(dom.take_reaction_candidates().len(), 2);
    assert_eq!(dom.upgrade_candidates(document, Some(Scoped(2))), [second]);
    assert_eq!(dom.upgrade_candidates(document, None), [first, second]);
}

#[test]
fn adoption_gives_the_windows_registry_to_those_without_one() {
    let mut dom = ScriptedDom::new();
    let [outer, plain, scoped, below, kept] =
        ["div", "x-a", "x-b", "x-c", "x-d"].map(|n| element(&mut dom, n));
    dom.append_child(outer, plain);
    dom.append_child(outer, scoped);
    dom.append_child(scoped, below);
    dom.append_child(outer, kept);
    dom.set_registry(outer, Null);
    dom.set_registry(scoped, Scoped(0));
    dom.set_registry(below, Null);
    dom.set_registry(kept, KeptNull);
    dom.settle_adopted_registries(outer, true);
    let found = [outer, plain, scoped, below, kept].map(|id| dom.registry(id));
    assert_eq!(found, [Global, Global, Scoped(0), Null, KeptNull]);
}

#[test]
fn initializing_reaches_those_without_a_registry() {
    let mut dom = ScriptedDom::new();
    let [host, inside, other] = ["div", "x-a", "x-b"].map(|n| element(&mut dom, n));
    let root = shadow(&mut dom, host);
    dom.append_child(root, inside);
    dom.append_child(root, other);
    dom.set_registry(root, Null);
    dom.set_registry(inside, KeptNull);
    dom.set_registry(other, Scoped(5));
    let (found, has_changed) = dom.initialize_registry(root, Scoped(4), false);
    assert_eq!((found, has_changed), (vec![inside], true));
    let registries = [host, root, inside, other].map(|id| dom.registry(id));
    assert_eq!(registries, [Global, Scoped(4), Scoped(4), Scoped(5)]);
    let again = dom.initialize_registry(root, Scoped(6), false);
    assert_eq!(again, (Vec::new(), false));
}

#[test]
fn copies_fall_back_only_without_a_registry() {
    let fallback = Some(Scoped(7));
    assert_eq!(Global.copied(false, false, fallback), Global);
    assert_eq!(Global.copied(true, false, fallback), Scoped(7));
    assert_eq!(Null.copied(false, false, fallback), Scoped(7));
    assert_eq!(Null.copied(false, false, None), Null);
    assert_eq!(Global.copied(true, true, None), Global);
    assert_eq!(KeptNull.copied(false, false, fallback), KeptNull);
    assert_eq!(Scoped(1).copied(true, false, fallback), Scoped(1));
}

#[test]
fn markup_names_a_registry_that_differs_from_its_place() {
    let mut dom = ScriptedDom::new();
    let [host, odd, inside, marked] = ["div", "x-a", "x-b", "p"].map(|n| element(&mut dom, n));
    dom.append_child(host, odd);
    dom.append_child(odd, inside);
    mark(&mut dom, marked, "customelementregistry");
    dom.append_child(host, marked);
    dom.set_registry(odd, Scoped(0));
    dom.set_registry(inside, Scoped(0));
    dom.set_registry(marked, KeptNull);
    let root = shadow(&mut dom, host);
    dom.set_registry(root, Null);
    let options = MarkupOptions {
        shadow_roots: vec![root],
        ..MarkupOptions::default()
    };
    let html = String::from_utf16(&dom.inner_html_units(host, &options)).expect("text");
    assert_eq!(
        html,
        "<template shadowrootmode=\"open\" shadowrootserializable=\"\" \
         shadowrootcustomelementregistry=\"\"></template>\
         <x-a customelementregistry=\"\"><x-b></x-b></x-a>\
         <p customelementregistry=\"\"></p>"
    );
    let inert = MarkupOptions {
        is_inert: true,
        ..options
    };
    dom.set_registry(root, Global);
    let html = String::from_utf16(&dom.inner_html_units(host, &inert)).expect("text");
    assert!(
        html.starts_with(
            "<template shadowrootmode=\"open\" shadowrootserializable=\"\"></template>"
        )
    );
}
