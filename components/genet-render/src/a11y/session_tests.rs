use std::collections::HashMap;

use document_session_api::DocumentA11yNodeId;
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LayoutDomMut};

use super::A11yUpdate;
use super::batch::Refusal;
use super::table_fixture::*;
use super::test_host::{Host, normalized};

const FIRST: usize = 500;

fn host() -> Host {
    Host::new(table_dom(FIRST))
}

fn node_id(dom: &ScriptedDom, node: NodeId) -> DocumentA11yNodeId {
    DocumentA11yNodeId::new(dom.opaque_id(node))
}

fn cell(dom: &ScriptedDom, row: usize, cell: usize) -> NodeId {
    let row = by_id(dom, &format!("r{row}"));
    dom.dom_children(row).nth(cell).expect("cell")
}

fn parts(update: A11yUpdate) -> [Vec<DocumentA11yNodeId>; 4] {
    match normalized(update) {
        A11yUpdate::Patched {
            added,
            changed,
            removed,
            moved,
        } => [added, changed, removed, moved],
        A11yUpdate::Rebuilt => panic!("rebuilt"),
    }
}

#[test]
fn the_table_scroll_batch_patches_over_several_frames() {
    let mut host = host();
    for frame in 0..4 {
        let [added, changed, removed, moved] =
            parts(host.admitted(|dom| scroll_down(dom, FIRST + frame)));
        assert_eq!(
            (added.len(), removed.len()),
            (17, 17),
            "one row in, one out"
        );
        assert_eq!(changed, [node_id(&host.dom, by_id(&host.dom, "strip"))]);
        assert!(moved.len() > 400, "kept rows moved with the strip");
    }
    host.admitted(|dom| {
        let strip = by_id(dom, "strip");
        dom.set_attribute(
            strip,
            attr("style"),
            &format!("top: -{}px", (FIRST + 3) * ROW),
        );
        dom.remove(by_id(dom, &format!("r{}", FIRST + 3 + WINDOW)));
        let first = by_id(dom, &format!("r{}", FIRST + 4));
        insert_row(dom, FIRST + 3, Some(first));
    });
}

#[test]
fn two_rows_in_and_two_out_patch() {
    let mut host = host();
    let [added, _, removed, _] = parts(host.admitted(|dom| {
        dom.remove(by_id(dom, &format!("r{FIRST}")));
        dom.remove(by_id(dom, &format!("r{}", FIRST + 1)));
        insert_row(dom, FIRST + WINDOW, None);
        insert_row(dom, FIRST + WINDOW + 1, None);
    }));
    assert_eq!((added.len(), removed.len()), (34, 34));
}

#[test]
fn the_strip_moving_alone_only_moves_bounds() {
    let mut host = host();
    let [added, changed, removed, moved] = parts(host.admitted(|dom| {
        let strip = by_id(dom, "strip");
        dom.set_attribute(strip, attr("style"), "top: -100px");
    }));
    assert!(added.is_empty() && changed.is_empty() && removed.is_empty());
    assert_eq!(moved.len(), WINDOW * 17 + 1);
}

#[test]
fn a_write_that_changes_nothing_reports_nothing() {
    let mut host = host();
    let update = host.admitted(|dom| {
        let row = by_id(dom, &format!("r{}", FIRST + 2));
        dom.set_attribute(row, attr("data-row"), "other");
        dom.set_attribute(row, attr("class"), "grid-row selected");
    });
    assert_eq!(parts(update), [vec![], vec![], vec![], vec![]]);
}

#[test]
fn a_kept_write_reports_the_node_and_the_names_it_feeds() {
    let mut host = host();
    let target = cell(&host.dom, FIRST + 2, 3);
    let row = by_id(&host.dom, &format!("r{}", FIRST + 2));
    let [_, changed, _, _] = parts(host.admitted(|dom| {
        dom.set_attribute(target, attr("aria-label"), "Renamed");
    }));
    // The words in it aren't its name any more, so they are read by themselves.
    let words = host.dom.dom_children(target).next().expect("words");
    let mut expected = [target, row, words].map(|node| node_id(&host.dom, node));
    expected.sort();
    assert_eq!(changed, expected);
    let [_, changed, _, _] = parts(host.admitted(|dom| {
        dom.set_attribute(row, attr("aria-selected"), "true");
    }));
    assert_eq!(changed, [node_id(&host.dom, row)]);
}

#[test]
fn focus_moves_as_node_changes_and_a_removed_focus_is_removed() {
    let mut host = host();
    let first = cell(&host.dom, FIRST, 0);
    let second = cell(&host.dom, FIRST + 1, 0);
    host.focus = Some(first);
    let [_, changed, _, _] = parts(host.admitted(|_| {}));
    assert_eq!(changed, [node_id(&host.dom, first)]);
    host.focus = Some(second);
    let mut both = vec![node_id(&host.dom, first), node_id(&host.dom, second)];
    both.sort();
    assert_eq!(parts(host.admitted(|_| {}))[1], both);
    let leaving = node_id(&host.dom, second);
    let [_, _, removed, _] = parts(host.admitted(|dom| {
        dom.remove(by_id(dom, &format!("r{}", FIRST + 1)));
    }));
    assert!(removed.contains(&leaving));
}

#[test]
fn an_inserted_row_may_reference_inside_itself() {
    let mut host = host();
    host.admitted(|dom| {
        let row = insert_row(dom, FIRST + WINDOW, None);
        let cells: Vec<_> = dom.dom_children(row).collect();
        dom.set_attribute(cells[0], attr("id"), "local-label");
        dom.set_attribute(cells[1], attr("aria-labelledby"), "local-label");
    });
}

pub(super) fn host_with(build: impl FnOnce(&mut ScriptedDom)) -> Host {
    let mut dom = table_dom(FIRST);
    build(&mut dom);
    dom.drain_mutations(&mut Vec::new());
    Host::new(dom)
}

fn body(dom: &ScriptedDom) -> NodeId {
    dom.first_tag(dom.document(), "body").expect("body")
}

pub(super) fn append_html(dom: &mut ScriptedDom, html: &str) {
    let holder = dom.create_element(layout_dom_api::QualName::new(
        None,
        layout_dom_api::Namespace::from("http://www.w3.org/1999/xhtml"),
        "div".into(),
    ));
    let parent = body(dom);
    dom.append_child(parent, holder);
    dom.set_inner_html(holder, html);
}

#[test]
fn an_insertion_renames_a_generic_with_direct_text() {
    let mut host = host_with(|dom| append_html(dom, "<div id=note>Note <span>a</span></div>"));
    let note = node_id(&host.dom, by_id(&host.dom, "note"));
    let [added, changed, _, _] = parts(host.admitted(|dom| {
        let span = dom.create_element(layout_dom_api::QualName::new(
            None,
            layout_dom_api::Namespace::from("http://www.w3.org/1999/xhtml"),
            "span".into(),
        ));
        let note = by_id(dom, "note");
        dom.append_child(note, span);
        let text = dom.create_text(" b");
        dom.append_child(span, text);
    }));
    assert_eq!(added.len(), 1);
    assert_eq!(changed, [note]);
    let name = host.session.node(note).and_then(|n| n.name.clone());
    assert_eq!(name.as_deref(), Some("Note a b"));
}

#[test]
fn refuses_without_a_restyled_set() {
    let mut host = host();
    assert_eq!(
        host.frame_with(|dom| scroll_down(dom, FIRST), false, None),
        A11yUpdate::Rebuilt
    );
    assert_eq!(host.session.refusal(), Some(Refusal::NoRestyledSet));
}

#[test]
fn refuses_when_scroll_offsets_change() {
    let mut host = host();
    let strip = by_id(&host.dom, "strip");
    let offsets = HashMap::from([(strip, (0.0, 10.0))]);
    assert_eq!(
        host.frame_with(|_| {}, true, Some(&offsets)),
        A11yUpdate::Rebuilt
    );
    assert_eq!(host.session.refusal(), Some(Refusal::ScrollOffsetsChanged));
}

#[test]
fn a_box_that_is_ticked_is_read_again_alone() {
    let mut host = host_with(|dom| append_html(dom, "<input id=box type=checkbox>"));
    let checkbox = by_id(&host.dom, "box");
    let update = host.admitted(|dom| assert!(dom.set_form_control_checked(checkbox, true)));
    let [added, changed, removed, _] = parts(update);
    assert_eq!((added.len(), removed.len()), (0, 0));
    assert_eq!(changed, [node_id(&host.dom, checkbox)]);
}

#[test]
fn a_changed_text_is_read_again() {
    let mut host = host();
    let text = dom_text(&host.dom, cell(&host.dom, FIRST, 1));
    host.admitted(|dom| dom.set_text(text, "edited"));
}

fn dom_text(dom: &ScriptedDom, node: NodeId) -> NodeId {
    let mut pending = vec![node];
    while let Some(node) = pending.pop() {
        if dom.kind(node) == layout_dom_api::NodeKind::Text {
            return node;
        }
        pending.extend(dom.dom_children(node));
    }
    panic!("no text")
}

fn changed_names(host: &mut Host, id: &str, edit: impl FnOnce(&mut ScriptedDom)) -> [String; 2] {
    let node = node_id(&host.dom, by_id(&host.dom, id));
    host.admitted(edit);
    let node = host.session.node(node).expect("published").clone();
    [node.name, node.description].map(Option::unwrap_or_default)
}

#[test]
fn a_reference_is_followed_when_it_is_written() {
    let mut host =
        host_with(|dom| append_html(dom, "<p id=help>Help</p><button id=go>Go</button>"));
    let said = changed_names(&mut host, "go", |dom| {
        let go = by_id(dom, "go");
        dom.set_attribute(go, attr("aria-describedby"), "help");
    });
    assert_eq!(said, ["Go", "Help"]);
}

#[test]
fn a_reference_finds_what_is_put_in_and_loses_what_is_taken_out() {
    let html = "<button id=go aria-labelledby=later>Go</button>";
    let mut host = host_with(|dom| append_html(dom, html));
    let said = changed_names(&mut host, "go", |dom| {
        let row = insert_row(dom, FIRST + WINDOW, None);
        dom.set_attribute(row, attr("id"), "later");
        dom.set_attribute(row, attr("aria-label"), "Later");
    });
    assert_eq!(said[0], "Later");
    let said = changed_names(&mut host, "go", |dom| dom.remove(by_id(dom, "later")));
    assert_eq!(said[0], "Go");
}

#[test]
fn a_reference_that_is_put_in_can_name_what_is_outside() {
    let mut host = host_with(|dom| append_html(dom, "<span id=outside>Out</span>"));
    host.admitted(|dom| {
        let row = insert_row(dom, FIRST + WINDOW, None);
        let first = dom.dom_children(row).next().unwrap();
        dom.set_attribute(first, attr("aria-describedby"), "outside");
    });
    host.admitted(|dom| dom.remove(by_id(dom, &format!("r{}", FIRST + WINDOW))));
}

#[test]
fn what_changes_in_a_named_node_changes_who_names_it() {
    let html = "<p id=help>Get <b id=word>help</b></p>\
        <button id=go aria-describedby=help>Go</button>\
        <label id=lab>Name <span id=inner>x</span></label>\
        <label for=field id=for>First</label><input id=field>";
    let mut host = host_with(|dom| append_html(dom, html));
    let said = changed_names(&mut host, "go", |dom| {
        let word = by_id(dom, "word");
        dom.set_attribute(word, attr("aria-label"), "advice");
    });
    assert_eq!(said, ["Go", "Get advice"]);
    let said = changed_names(&mut host, "field", |dom| {
        let text = dom_text(dom, by_id(dom, "for"));
        dom.set_text(text, "Second");
    });
    assert_eq!(said[0], "Second");
}

#[test]
fn a_change_inside_aria_hidden_changes_nothing() {
    let mut host =
        host_with(|dom| append_html(dom, "<div aria-hidden=true><span id=inner>x</span></div>"));
    let update = host.admitted(|dom| {
        let inner = by_id(dom, "inner");
        dom.set_attribute(inner, attr("class"), "y");
    });
    assert_eq!(parts(update).map(|ids| ids.len()), [0; 4]);
}

#[test]
fn refuses_an_insertion_under_a_shadow_host() {
    let mut host = host_with(|dom| {
        append_html(
            dom,
            "<div id=host><template shadowrootmode=open><slot></slot></template></div>",
        );
        let root = dom.document();
        assert_eq!(dom.realize_declarative_shadow_roots(root).len(), 1);
    });
    host.refused(Refusal::ShadowTree, |dom| {
        let host = by_id(dom, "host");
        let span = dom.create_element(layout_dom_api::QualName::new(
            None,
            layout_dom_api::Namespace::from("http://www.w3.org/1999/xhtml"),
            "span".into(),
        ));
        dom.append_child(host, span);
    });
}

#[test]
fn a_kept_node_that_is_hidden_and_shown_goes_and_comes_alone() {
    let mut host = host();
    let target = cell(&host.dom, FIRST, 1);
    let style = |visibility| format!("left: 95px; visibility: {visibility}");
    let hidden = host.admitted(|dom| dom.set_attribute(target, attr("style"), &style("hidden")));
    let shown = host.admitted(|dom| dom.set_attribute(target, attr("style"), &style("visible")));
    let ([_, _, removed, _], [added, ..]) = (parts(hidden), parts(shown));
    assert_eq!(
        (removed.len(), &removed),
        (2, &added),
        "the cell and what is in it"
    );
}

#[test]
fn a_row_that_goes_to_another_place_is_neither_removed_nor_added() {
    let mut host = host();
    let row = by_id(&host.dom, &format!("r{FIRST}"));
    for before in [None, Some(cell(&host.dom, FIRST + 1, 0))] {
        let strip = by_id(&host.dom, "strip");
        let before = before.and_then(|cell| host.dom.parent(cell));
        let update = host.admitted(|dom| dom.insert_before(strip, row, before));
        let [added, changed, removed, _] = parts(update);
        assert_eq!((added.len(), changed.len(), removed.len()), (0, 1, 0));
    }
}

#[test]
fn a_rebuild_leaves_the_session_patchable() {
    let mut host = host();
    let rebuilt = host.frame_with(|dom| scroll_down(dom, FIRST), false, None);
    assert_eq!(rebuilt, A11yUpdate::Rebuilt);
    host.admitted(|dom| scroll_down(dom, FIRST + 1));
}
