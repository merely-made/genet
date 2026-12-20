use genet_livery::{Device, InteractionStates, StyleSet, resolve_styles};
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};

type Id = <StaticDocument as LayoutDom>::NodeId;

fn find(dom: &StaticDocument, id: Id, needle: &str) -> Option<Id> {
    if dom.kind(id) == NodeKind::Element
        && dom.attribute(id, &Namespace::from(""), &LocalName::from("id")) == Some(needle)
    {
        return Some(id);
    }
    dom.dom_children(id)
        .find_map(|child| find(dom, child, needle))
}

fn by_id(dom: &StaticDocument, needle: &str) -> Id {
    find(dom, dom.document(), needle).unwrap_or_else(|| panic!("no element with id {needle}"))
}

fn computed(page: &str, css: &str, element: &str, property: &str) -> String {
    let dom = StaticDocument::parse(page);
    let styles = resolve_styles(
        &dom,
        &StyleSet::cambium(&[css]),
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
    );
    styles
        .computed_style(by_id(&dom, element), property)
        .unwrap_or_else(|| panic!("no computed {property} for {element}"))
}

const PAGE: &str = "<!doctype html><html><body>\
     <section class='b' id='outer'>\
       <div class='a' id='target' data-k='v'>text</div>\
     </section>\
     </body></html>";

#[test]
fn equal_specificity_rules_in_different_buckets_keep_source_order() {
    assert_eq!(
        computed(
            PAGE,
            "div.a { color: rgb(255, 0, 0); } .b div { color: rgb(0, 0, 255); }",
            "target",
            "color"
        ),
        "rgb(0, 0, 255)",
        "the later rule wins at equal specificity, whichever bucket it sits in"
    );
    assert_eq!(
        computed(
            PAGE,
            ".b div { color: rgb(0, 0, 255); } div.a { color: rgb(255, 0, 0); }",
            "target",
            "color"
        ),
        "rgb(255, 0, 0)",
        "reversing the source order must reverse the winner"
    );
}

#[test]
fn compounds_naming_nothing_indexable_still_reach_every_element() {
    assert_eq!(
        computed(
            PAGE,
            "[data-k] { color: rgb(0, 128, 0); }",
            "target",
            "color"
        ),
        "rgb(0, 128, 0)",
        "an attribute-only compound belongs in the universal bucket"
    );
    assert_eq!(
        computed(PAGE, "* { color: rgb(0, 128, 0); }", "target", "color"),
        "rgb(0, 128, 0)",
        "the universal selector must reach every element"
    );
    assert_eq!(
        computed(
            PAGE,
            ":first-child { color: rgb(0, 128, 0); }",
            "target",
            "color"
        ),
        "rgb(0, 128, 0)",
        "a bare pseudo-class compound belongs in the universal bucket"
    );
}

#[test]
fn a_narrowed_compound_is_bucketed_on_the_name_it_carries() {
    assert_eq!(
        computed(
            PAGE,
            "div[data-k='v'] { color: rgb(0, 128, 0); }",
            "target",
            "color"
        ),
        "rgb(0, 128, 0)",
        "the name bucket must still offer a rule whose compound also tests an attribute"
    );
    assert_eq!(
        computed(
            PAGE,
            "div[data-k='other'] { color: rgb(0, 128, 0); }",
            "target",
            "color"
        ),
        "rgb(0, 0, 0)",
        "being offered is not matching: the attribute test still has to fail the rule"
    );
}

#[test]
fn an_uppercase_type_selector_still_matches_a_lowercase_element() {
    assert_eq!(
        computed(PAGE, "DIV { color: rgb(0, 128, 0); }", "target", "color"),
        "rgb(0, 128, 0)",
        "a type selector's case must not decide which bucket it is found in"
    );
}

#[test]
fn the_key_is_the_rightmost_compound_not_the_leftmost() {
    assert_eq!(
        computed(PAGE, ".b .a { color: rgb(0, 128, 0); }", "target", "color"),
        "rgb(0, 128, 0)",
        "the subject is reached through its own class, not the ancestor's"
    );
    assert_eq!(
        computed(PAGE, ".b .a { color: rgb(0, 128, 0); }", "outer", "color"),
        "rgb(0, 0, 0)",
        "the ancestor carries `.b`, which is not this rule's key, and must not match"
    );
}

#[test]
fn a_rule_is_reachable_through_every_key_in_its_selector_list() {
    assert_eq!(
        computed(
            PAGE,
            ".a, #nothing { color: rgb(0, 128, 0); }",
            "target",
            "color"
        ),
        "rgb(0, 128, 0)",
        "the class key reaches a rule whose list also names an id"
    );
    assert_eq!(
        computed(
            PAGE,
            "#target, .a, div { color: rgb(0, 128, 0); }",
            "target",
            "color"
        ),
        "rgb(0, 128, 0)",
        "an element hitting all three of a rule's buckets matches it once, not thrice"
    );
}

#[test]
fn the_id_bucket_follows_case_sensitive_id_matching() {
    assert_eq!(
        computed(
            PAGE,
            "#target { color: rgb(0, 128, 0); }",
            "target",
            "color"
        ),
        "rgb(0, 128, 0)",
        "an exact id must reach its element"
    );
    assert_eq!(
        computed(
            PAGE,
            "#TARGET { color: rgb(0, 128, 0); }",
            "target",
            "color"
        ),
        "rgb(0, 0, 0)",
        "id matching is case-sensitive, and the bucket must not widen it"
    );
}

#[test]
fn the_ua_sheet_is_bucketed_with_the_rest_and_still_applies() {
    assert_eq!(
        computed(PAGE, "", "target", "display"),
        "block",
        "the UA sheet's type rules must survive bucketing"
    );
}
