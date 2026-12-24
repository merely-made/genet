use layout_dom_api::LayoutDomMut;

use super::A11yUpdate;
use super::table_fixture::{attr, by_id};
use super::test_host::Host;
use super::test_page::page;

const SELECT: &str = "<div role=combobox tabindex=0 id=box aria-label=Size aria-controls=list \
    aria-expanded=true aria-activedescendant=o3>Small</div>\
    <div role=listbox id=list aria-label=Size>";

fn open_select() -> Host {
    let names = [
        "Tiny", "Small", "Medium", "Large", "Huge", "Vast", "A4", "A5", "A6", "B4", "B5", "B6",
    ];
    let options: String = names
        .iter()
        .zip(1..)
        .map(|(name, at)| {
            let selected = at == 2;
            format!("<div role=option id=o{at} aria-selected={selected}>{name}</div>")
        })
        .collect();
    page(&format!("{SELECT}{options}</div>"))
}

#[test]
fn an_open_select_reads_out_all_that_is_known_of_it() {
    let mut page = open_select();
    page.focus = Some(by_id(&page.dom, "box"));
    page.changed(|_| {});
    let tree = page.consumed();
    let state = tree.state();
    let field = state.focus_in_tree();
    // The platforms take the highlighted option for what has the focus.
    let option = field.active_descendant().expect("a highlighted option");
    assert!(option.is_focused());
    assert_eq!(option.label().as_deref(), Some("Medium"));
    let everything =
        |_: &accesskit_consumer::NodeRef<'_>| accesskit_consumer::FilterResult::Include;
    assert_eq!(option.position_in_set(), Some(2));
    assert_eq!(option.size_of_set_from_container(&everything), Some(12));
    assert_eq!(option.is_selected(), Some(false));
    assert_eq!(field.label().as_deref(), Some("Size"));
    assert_eq!(field.value().as_deref(), Some("Small"));
    assert_eq!(field.data().is_expanded(), Some(true));
    assert_eq!(field.has_popup(), Some(accesskit::HasPopup::Listbox));
    let lists: Vec<_> = field.controls().map(|list| list.role()).collect();
    assert_eq!(lists, [accesskit::Role::ListBox]);
}

#[test]
fn a_list_that_goes_takes_what_names_it_along() {
    let mut page = open_select();
    assert_eq!(page.read("box").relations.controls, [page.id("list")]);
    assert_eq!(
        page.read("box").relations.active_descendant,
        Some(page.id("o3"))
    );
    let list = by_id(&page.dom, "list");
    let update = page.changed(|dom| dom.remove(list));
    assert_eq!(page.read("box").relations, Default::default());
    assert!(page.native("box").controls().is_empty());
    let A11yUpdate::Patched { changed, .. } = update else {
        panic!("rebuilt: {:?}", page.session.refusal());
    };
    assert_eq!(changed.len(), 2, "the box and what holds both");
    assert!(changed.contains(&page.id("box")));
}

#[test]
fn what_is_put_out_of_sight_is_not_named_any_more() {
    let mut page = page(
        "<div id=from><p id=part>Old</p></div><div id=to aria-hidden=true></div>\
         <div role=button id=t aria-controls=part>T</div>",
    );
    assert_eq!(page.read("t").relations.controls, [page.id("part")]);
    let [from, part, to] = ["from", "part", "to"].map(|id| by_id(&page.dom, id));
    page.admitted(|dom| {
        dom.set_dom_text_content(from, "New".into());
        dom.append_child(to, part);
    });
    assert!(page.find("part").is_none());
    assert!(page.read("t").relations.controls.is_empty());
    page.admitted(|dom| dom.append_child(from, part));
    assert_eq!(page.read("t").relations.controls, [page.id("part")]);
}

#[test]
fn a_highlight_that_moves_changes_the_field_alone() {
    let mut page = open_select();
    let field = by_id(&page.dom, "box");
    let update = page.admitted(|dom| dom.set_attribute(field, attr("aria-activedescendant"), "o4"));
    assert_eq!(
        page.read("box").relations.active_descendant,
        Some(page.id("o4"))
    );
    let A11yUpdate::Patched { changed, .. } = update else {
        unreachable!("admitted");
    };
    assert_eq!(changed, [page.id("box")]);
}

#[test]
fn every_way_to_name_another() {
    let page = page(
        "<div role=button id=t aria-controls='a b' aria-details=c aria-flowto='d a' \
         aria-labelledby=a aria-describedby='b c'>T</div>\
         <div id=a>A</div><div id=b>B</div><div id=c>C</div><div id=d>D</div>",
    );
    let [a, b, c, d] = ["a", "b", "c", "d"].map(|id| page.id(id));
    let relations = &page.read("t").relations;
    assert_eq!(relations.controls, [a, b]);
    assert_eq!(relations.details, [c]);
    assert_eq!(relations.flows_to, [d, a]);
    assert_eq!(relations.labelled_by, [a]);
    assert_eq!(relations.described_by, [b, c]);
    let native = page.native("t");
    let ids = |ids: &[accesskit::NodeId]| ids.iter().map(|id| id.0).collect::<Vec<_>>();
    assert_eq!(ids(native.controls()), [a.get(), b.get()]);
    assert_eq!(ids(native.flow_to()), [d.get(), a.get()]);
}

#[test]
fn an_error_message_counts_while_there_is_an_error() {
    let mut page = page(
        "<div role=textbox id=t aria-errormessage='m n'></div><div id=m>Too long</div>\
         <div id=n>Not a name</div>",
    );
    let field = by_id(&page.dom, "t");
    assert!(page.read("t").relations.error_messages.is_empty());
    for (said, shown) in [
        ("true", true),
        ("false", false),
        ("spelling", true),
        ("", false),
    ] {
        page.admitted(|dom| dom.set_attribute(field, attr("aria-invalid"), said));
        let messages = &page.read("t").relations.error_messages;
        assert_eq!(messages.len(), if shown { 2 } else { 0 }, "{said}");
    }
}

#[test]
fn what_is_not_published_is_not_named() {
    let page = page(
        "<div role=button id=t aria-controls='gone hidden a' aria-activedescendant=hidden>T</div>\
         <div id=hidden style='display:none'>Hidden</div><div id=a>A</div>\
         <div role=button id=u aria-controls='gone'>U</div>",
    );
    assert_eq!(page.read("t").relations.controls, [page.id("a")]);
    assert_eq!(page.read("t").relations.active_descendant, None);
    assert_eq!(page.read("u").relations, Default::default());
    // Nobody's lookup of what a node names comes back empty.
    let tree = page.consumed();
    let mut pending = vec![tree.state().root()];
    while let Some(node) = pending.pop() {
        node.controls().for_each(drop);
        pending.extend(node.children());
    }
}
