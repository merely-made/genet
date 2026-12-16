// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::{matching::nodes, *};

fn parse(html: &str) -> ParsedRevision {
    ParsedRevision {
        dom: ScriptedDom::from_serialized_document(html),
        facts: ParsedSourceFacts::default(),
    }
}

fn setup(html: &str) -> (SourceReconciler, ScriptedDom) {
    let old = parse(html);
    let live = parse(html).dom;
    let joined = nodes(&old.dom).into_iter().zip(nodes(&live)).collect();
    (SourceReconciler::new(old, joined), live)
}

fn find(dom: &ScriptedDom, id: &str) -> NodeId {
    nodes(dom)
        .into_iter()
        .find(|node| attribute(dom, *node, "id") == Some(id))
        .unwrap()
}

fn attribute<'a>(dom: &'a ScriptedDom, node: NodeId, name: &str) -> Option<&'a str> {
    dom.attribute(node, &Namespace::default(), &LocalName::from(name))
}

fn set(dom: &mut ScriptedDom, node: NodeId, name: &str, value: &str) {
    dom.set_attribute(
        node,
        QualName::new(None, Namespace::default(), LocalName::from(name)),
        value,
    );
}

#[test]
fn keyed_reordering_preserves_each_live_value_while_other_fields_merge() {
    let (mut state, mut live) = setup("<div id=parent><input id=a class=source><input id=b></div>");
    let (a, b) = (find(&live, "a"), find(&live, "b"));
    let mut changes = Vec::new();
    live.drain_mutations(&mut changes);
    set(&mut live, a, "class", "handler");
    live.set_form_control_value(a, "live A").unwrap();
    live.set_form_control_value(b, "live B").unwrap();
    changes.clear();
    live.drain_mutations(&mut changes);
    for mutation in &changes {
        state.script_changes().observe(mutation);
    }
    let candidate =
        parse("<div id=parent><input id=b><input id=a class=inspector title=edit></div>");
    let report = state.apply(candidate, &mut live, None, |_, _| {}).unwrap();
    assert!(
        report
            .skipped
            .iter()
            .any(|(_, cause)| *cause == SkipReason::ScriptChangedField)
    );
    assert_eq!(
        live.dom_children(find(&live, "parent")).collect::<Vec<_>>(),
        [b, a]
    );
    assert_eq!(attribute(&live, a, "class"), Some("handler"));
    assert_eq!(attribute(&live, a, "title"), Some("edit"));
    assert_eq!(live.form_control_value(a).as_deref(), Some("live A"));
    assert_eq!(live.form_control_value(b).as_deref(), Some("live B"));
}

#[test]
fn inserting_a_wrapper_moves_the_existing_keyed_control_into_it() {
    let (mut state, mut live) = setup("<main id=parent><input id=keep value=default></main>");
    let keep = find(&live, "keep");
    live.set_form_control_value(keep, "dirty").unwrap();
    let candidate =
        parse("<main id=parent><section id=wrapper><input id=keep value=default></section></main>");
    let result = state.apply(candidate, &mut live, None, |_, _| {}).unwrap();
    assert!(result.skipped.is_empty());
    assert_eq!(find(&live, "keep"), keep);
    assert_eq!(live.parent(keep), Some(find(&live, "wrapper")));
    assert_eq!(live.form_control_value(keep).as_deref(), Some("dirty"));
}

#[test]
fn script_removed_and_moved_nodes_are_reported_without_recreating_them() {
    let (mut state, mut live) = setup(
        "<main id=home><p id=removed>A</p><p id=moved>B</p></main><aside id=parking></aside>",
    );
    let (removed, moved, parking) = (
        find(&live, "removed"),
        find(&live, "moved"),
        find(&live, "parking"),
    );
    let mut changes = Vec::new();
    live.drain_mutations(&mut changes);
    live.remove_child(removed);
    live.move_before(parking, moved, None);
    changes.clear();
    live.drain_mutations(&mut changes);
    for mutation in &changes {
        state.script_changes().observe(mutation);
    }
    let report = state.apply(parse("<main id=home><p id=removed title=new>A</p><p id=moved title=new>B</p></main><aside id=parking></aside>"), &mut live, None, |_, _| {}).unwrap();
    assert_eq!(
        report
            .skipped
            .iter()
            .map(|(_, reason)| *reason)
            .collect::<Vec<_>>(),
        [SkipReason::ScriptMovedOrRemoved; 2]
    );
    assert_eq!(live.parent(moved), Some(parking));
    assert_eq!(attribute(&live, moved, "title"), None);
}

#[test]
fn wrong_typed_prediction_is_refused_before_writes() {
    let (mut state, mut live) = setup("<main id=target>old</main>");
    let wrong = state.differences(&parse("<main id=target>different</main>"));
    assert_eq!(
        state
            .apply(
                parse("<main id=target>actual</main>"),
                &mut live,
                Some(&wrong),
                |_, _| {}
            )
            .err(),
        Some(PredictionMismatch)
    );
    let text = live.dom_children(find(&live, "target")).next().unwrap();
    assert_eq!(live.text(text), Some("old"));
}

#[test]
fn a_parked_live_region_survives_removal_and_source_undo() {
    let original = "<main id=area></main>";
    let (mut state, mut live) = setup(original);
    let area = find(&live, "area");
    let region = live.create_element(QualName::new(
        None,
        Namespace::from("http://www.w3.org/1999/xhtml"),
        LocalName::from("section"),
    ));
    let text = live.create_text("live state");
    live.append_child(region, text);
    live.append_child(area, region);
    let parked = live.create_fragment();
    state
        .apply(
            parse("<p>unmounted</p>"),
            &mut live,
            None,
            |dom, removing| {
                if removing == area {
                    dom.move_before(parked, region, None);
                }
            },
        )
        .unwrap();
    assert_eq!(live.parent(region), Some(parked));
    assert_eq!(live.text(text), Some("live state"));
    state
        .apply(parse(original), &mut live, None, |_, _| {})
        .unwrap();
    let restored = find(&live, "area");
    assert_ne!(restored, area);
    live.move_before(restored, region, None);
    assert_eq!(live.parent(text), Some(region));
    assert_eq!(live.text(text), Some("live state"));
}

#[test]
fn source_text_and_attribute_writes_remain_marked_after_a_retained_reader_drains() {
    let (mut state, mut live) = setup("<p id=a class=source>old</p>");
    state.observe_live(&mut live);
    let a = find(&live, "a");
    let text = live.dom_children(a).next().unwrap();
    set(&mut live, a, "class", "script");
    live.set_text(text, "live");
    live.drain_mutations(&mut Vec::new());
    let report = state
        .apply(
            parse("<p id=a class=edit title=other>new source</p>"),
            &mut live,
            None,
            |_, _| {},
        )
        .unwrap();
    assert_eq!(
        report
            .skipped
            .iter()
            .map(|(_, reason)| *reason)
            .collect::<Vec<_>>(),
        [SkipReason::ScriptChangedField; 2]
    );
    assert_eq!(attribute(&live, a, "class"), Some("script"));
    assert_eq!(attribute(&live, a, "title"), Some("other"));
    assert_eq!(live.text(text), Some("live"));
}
