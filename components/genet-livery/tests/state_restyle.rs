//! How much of a page is styled again when the pointer moves over it.

use genet_livery::{Device, LiveryDocument, StatePseudoClass, StyleSet};
use genet_scripted_dom::ScriptedDom;
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace};

type Page = LiveryDocument<StaticDocument>;
type Node = <StaticDocument as LayoutDom>::NodeId;

const LIST: &str = r#"
    <ul class="list">
      <li class="one"><a class="first">a</a></li>
      <li class="two"><a class="second">b</a></li>
      <li class="three">c</li>
    </ul>
    <label class="label" for="box">On</label><p class="row"><input class="box" id="box" type="checkbox"></p>"#;

fn page<const N: usize>(css: &str, classes: [&str; N]) -> (Page, [Node; N]) {
    let dom = StaticDocument::parse(&format!("<html><body>{LIST}</body></html>"));
    let nodes = classes.map(|class| dom.first_with_class(dom.document(), class).unwrap());
    let sheet = StyleSet::cambium(&["html, body { margin: 0; }", css]);
    let mut page = LiveryDocument::new(dom, sheet, Device::screen(200.0, 100.0));
    page.frame(200, 100).unwrap();
    (page, nodes)
}

fn restyled(page: &mut Page) -> usize {
    page.frame(200, 100).unwrap();
    page.last_restyle_stats().restyled_elements
}

fn is_red(page: &Page, node: Node) -> bool {
    page.computed_style(node, "background-color").as_deref() == Some("rgb(255, 0, 0)")
}

#[test]
fn a_page_that_never_asks_is_left_alone() {
    let (mut page, [first]) = page("a { color: red; } a:focus { color: blue; }", ["first"]);
    let generation = page.generation();
    assert!(!page.set_pointer(Some(first), Some(first)));
    assert!(page.has_current_frame());
    assert_eq!(page.generation(), generation);
}

#[test]
fn only_what_a_rule_asks_about_is_styled_again() {
    let (mut page, [first, second, one, two]) = page(
        "li:hover { background-color: red; } a:active { background-color: red; }",
        ["first", "second", "one", "two"],
    );
    assert!(page.set_pointer(Some(first), None));
    assert_eq!(restyled(&mut page), 1);
    assert!(is_red(&page, one) && !is_red(&page, first));

    assert!(page.set_pointer(Some(second), None));
    assert_eq!(restyled(&mut page), 2);
    assert!(!is_red(&page, one) && is_red(&page, two));

    assert!(page.set_pointer(Some(second), Some(second)));
    assert_eq!(restyled(&mut page), 1);
    assert!(is_red(&page, second));

    assert!(page.set_pointer(None, Some(second)));
    restyled(&mut page);
    assert!(is_red(&page, second) && !is_red(&page, two));
    assert!(page.set_pointer(None, None));
    restyled(&mut page);
    assert!(!is_red(&page, second));
}

#[test]
fn a_state_reaches_descendants_and_siblings() {
    let (mut page, [first, one, two, three]) = page(
        ".list:hover .three { background-color: red; }
        .one:hover + li { background-color: red; }",
        ["first", "one", "two", "three"],
    );
    assert!(page.set_pointer(Some(first), None));
    restyled(&mut page);
    assert!(is_red(&page, three) && is_red(&page, two) && !is_red(&page, one));
    assert!(page.set_pointer(Some(three), None));
    restyled(&mut page);
    assert!(is_red(&page, three) && !is_red(&page, two));
}

#[test]
fn an_ancestor_can_ask_for_what_it_holds() {
    let (mut page, [first, one, two]) = page(
        "li:has(a:hover) { background-color: red; }",
        ["first", "one", "two"],
    );
    assert!(page.set_pointer(Some(first), None));
    restyled(&mut page);
    assert!(is_red(&page, one) && !is_red(&page, two));
    page.set_pointer(None, None);
    restyled(&mut page);
    assert!(!is_red(&page, one));
}

#[test]
fn a_label_speaks_for_its_control_alone() {
    let (mut page, [label, row, input]) =
        page(":hover { background-color: red; }", ["label", "row", "box"]);
    page.set_pointer(Some(label), None);
    restyled(&mut page);
    assert!(is_red(&page, label) && is_red(&page, input) && !is_red(&page, row));
}

#[test]
fn what_the_address_points_to_is_the_target() {
    let (mut page, [input, label]) = page(":target { background-color: red; }", ["box", "label"]);
    assert!(page.scroll_to_element_fragment("box"));
    restyled(&mut page);
    assert!(is_red(&page, input) && !is_red(&page, label));
    assert!(!page.scroll_to_element_fragment("nowhere"));
    restyled(&mut page);
    assert!(!is_red(&page, input));
}

#[test]
fn text_that_decides_a_direction_turns_its_element() {
    const BODY: &str = "<p id=auto dir=auto><b id=bold>abc</b></p><bdi id=own>abc</bdi>";
    let dom = ScriptedDom::from_serialized_document(&format!("<html><body>{BODY}</body></html>"));
    let [auto, bold, own] = ["auto", "bold", "own"].map(|id| {
        let mut waiting = vec![dom.document()];
        while let Some(at) = waiting.pop() {
            if dom.attribute(at, &Namespace::from(""), &LocalName::from("id")) == Some(id) {
                return at;
            }
            waiting.extend(dom.dom_children(at));
        }
        panic!("no {id}")
    });
    let mut page = LiveryDocument::new(dom, StyleSet::page(&[]), Device::screen(200.0, 100.0));
    let mut directions = |change: &dyn Fn(&mut ScriptedDom)| {
        page.mutate_dom(change);
        page.frame(200, 100).unwrap();
        [auto, bold, own].map(|id| page.computed_style(id, "direction").unwrap_or_default())
    };
    assert_eq!(directions(&|_| ()), ["ltr", "ltr", "ltr"]);
    let write = |dom: &mut ScriptedDom, id, text: &str| {
        let node = dom.dom_children(id).next().unwrap();
        dom.set_text(node, text);
    };
    assert_eq!(
        directions(&|dom| write(dom, bold, "\u{5d0}")),
        ["rtl", "rtl", "ltr"]
    );
    assert_eq!(
        directions(&|dom| write(dom, own, "\u{5d0}")),
        ["rtl", "rtl", "rtl"]
    );
    assert_eq!(directions(&|dom| dom.remove(bold)), ["ltr", "", "rtl"]);
}

#[test]
fn a_reader_that_fell_behind_styles_everything() {
    let (mut page, [one, two]) = page("li:hover { background-color: red; }", ["one", "two"]);
    let states = page.interactions_mut();
    for _ in 0..2000 {
        states.set(one, StatePseudoClass::Hover, true);
        states.set(one, StatePseudoClass::Hover, false);
        states.set(two, StatePseudoClass::Hover, false);
        states.set(two, StatePseudoClass::Hover, true);
    }
    page.frame(200, 100).unwrap();
    assert!(page.last_restyle_stats().full_document);
    assert!(is_red(&page, two) && !is_red(&page, one));
}
