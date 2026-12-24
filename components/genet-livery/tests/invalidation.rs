use genet_livery::{Device, IncrementalStyle, InteractionStates, StyleSet, resolve_styles};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{
    DomMutation, LayoutDom, LayoutDomMut, LocalName, Namespace, NodeKind, QualName,
    ShadowRootInit, ShadowRootMode, SlotAssignmentMode,
};
use livery::selector::StatePseudoClass;

fn attr(name: &str) -> QualName {
    QualName::new(None, Namespace::from(""), LocalName::from(name))
}

fn by_id(dom: &ScriptedDom, expected: &str) -> NodeId {
    fn find(dom: &ScriptedDom, node: NodeId, expected: &str) -> Option<NodeId> {
        if dom.kind(node) == NodeKind::Element
            && dom.attribute(node, &Namespace::from(""), &LocalName::from("id")) == Some(expected)
        {
            return Some(node);
        }
        dom.dom_children(node)
            .find_map(|child| find(dom, child, expected))
    }
    find(dom, dom.document(), expected).expect("fixture id")
}

fn assert_matches_full(
    dom: &ScriptedDom,
    incremental: &IncrementalStyle<NodeId>,
    styles: &StyleSet,
    states: &InteractionStates<NodeId>,
) {
    let full = resolve_styles(dom, styles, &Device::screen(800.0, 600.0), states);
    fn compare(
        dom: &ScriptedDom,
        node: NodeId,
        incremental: &IncrementalStyle<NodeId>,
        full: &genet_livery::StylePlane<NodeId>,
    ) {
        if dom.kind(node) == NodeKind::Element {
            assert_eq!(incremental.styles().get(node), full.get(node));
            assert_eq!(
                incremental.styles().custom_properties(node),
                full.custom_properties(node)
            );
        }
        for child in dom.dom_children(node) {
            compare(dom, child, incremental, full);
        }
    }
    compare(dom, dom.document(), incremental, &full);
}

#[test]
fn title_change_on_a_retired_element_preserves_the_live_batch() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id='retired'></div><div id='live'></div></body></html>",
    );
    let styles = StyleSet::cambium(&[".changed { color: #008000; }"]);
    let states = InteractionStates::default();
    let device = Device::screen(800.0, 600.0);
    let mut session = IncrementalStyle::new();
    let mut mutations = Vec::new();
    dom.drain_mutations(&mut mutations);
    session.update(&dom, &styles, &device, &states, &mutations);

    let retired = by_id(&dom, "retired");
    let live = by_id(&dom, "live");
    dom.set_attribute(retired, attr("title"), "before removal");
    dom.remove(retired);
    dom.set_attribute(live, attr("class"), "changed");
    mutations.clear();
    dom.drain_mutations(&mut mutations);
    assert!(!dom.is_live(retired));
    session.update(&dom, &styles, &device, &states, &mutations);

    assert!(session.styles().get(retired).is_none());
    assert_matches_full(&dom, &session, &styles, &states);
}

#[test]
fn class_snapshot_restyles_one_branch_and_preserves_sibling_matching() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body>\
         <main id='left'>\
           <section id='target' class='off'><span id='leaf' class='leaf'></span></section>\
           <section id='peer' class='peer'><span></span></section>\
         </main>\
         <aside id='right'><div><span></span></div></aside>\
         </body></html>",
    );
    let mut discarded = Vec::new();
    dom.drain_mutations(&mut discarded);
    let styles =
        StyleSet::cambium(&[".on .leaf { color: #0000ff; } .on + .peer { color: #008000; }"]);
    let states = InteractionStates::default();
    let device = Device::screen(800.0, 600.0);
    let mut session = IncrementalStyle::new();
    let initial = session.update(&dom, &styles, &device, &states, &[]);
    assert!(initial.full_document);

    let target = by_id(&dom, "target");
    dom.set_attribute(target, attr("class"), "warming");
    dom.set_attribute(target, attr("class"), "on");
    dom.set_attribute(target, attr("data-mode"), "ready");
    let mut mutations = Vec::<DomMutation<NodeId>>::new();
    dom.drain_mutations(&mut mutations);
    let stats = session.update(&dom, &styles, &device, &states, &mutations);

    assert_eq!(
        stats.snapshots, 1,
        "writes coalesce to one old-state snapshot"
    );
    assert_eq!(session.snapshots()[0].changed_attributes.len(), 2);
    let class = session.snapshots()[0]
        .changed_attributes
        .iter()
        .find(|attribute| attribute.name.local.as_str() == "class")
        .expect("class snapshot");
    assert_eq!(class.old_value.as_deref(), Some("off"));
    assert_eq!(stats.hints, 2, "the target and the sibling after it");
    assert_eq!(stats.restyled_elements, 4);
    assert!(stats.restyled_elements < stats.total_elements);
    assert!(!stats.full_document);
    assert_eq!(
        session
            .styles()
            .computed_style(by_id(&dom, "leaf"), "color"),
        Some("rgb(0, 0, 255)".to_string())
    );
    assert_eq!(
        session
            .styles()
            .computed_style(by_id(&dom, "peer"), "color"),
        Some("rgb(0, 128, 0)".to_string())
    );
    assert_matches_full(&dom, &session, &styles, &states);
}

#[test]
fn class_invalidation_recomputes_k6a_fragmentation_values() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id='target' class='narrow'></div></body></html>",
    );
    let mut discarded = Vec::new();
    dom.drain_mutations(&mut discarded);
    let styles = StyleSet::cambium(
        &[".narrow { columns: 2; break-inside: avoid; orphans: 2; } \
         .wide { columns: 20px; break-inside: avoid-column; orphans: 4; }"],
    );
    let device = Device::screen(800.0, 600.0);
    let states = InteractionStates::default();
    let mut session = IncrementalStyle::new();
    session.update(&dom, &styles, &device, &states, &[]);
    let target = by_id(&dom, "target");
    assert_eq!(
        session.styles().computed_style(target, "column-count"),
        Some("2".to_string())
    );
    assert_eq!(
        session.styles().computed_style(target, "orphans"),
        Some("2".to_string())
    );

    dom.set_attribute(target, attr("class"), "wide");
    let mut mutations = Vec::new();
    dom.drain_mutations(&mut mutations);
    session.update(&dom, &styles, &device, &states, &mutations);
    assert_eq!(
        session.styles().computed_style(target, "column-width"),
        Some("20px".to_string())
    );
    assert_eq!(
        session.styles().computed_style(target, "break-inside"),
        Some("avoid-column".to_string())
    );
    assert_eq!(
        session.styles().computed_style(target, "orphans"),
        Some("4".to_string())
    );
    assert_matches_full(&dom, &session, &styles, &states);
}

#[test]
fn interaction_state_restyles_only_the_stateful_subtree() {
    let dom = ScriptedDom::from_serialized_document(
        "<html><body>\
         <button id='target'><span id='leaf' class='leaf'></span></button>\
         <aside><span></span></aside>\
         </body></html>",
    );
    let styles = StyleSet::cambium(&["button:hover .leaf { color: #0000ff; }"]);
    let mut states = InteractionStates::default();
    let device = Device::screen(800.0, 600.0);
    let mut session = IncrementalStyle::new();
    session.update(&dom, &styles, &device, &states, &[]);

    states.set(by_id(&dom, "target"), StatePseudoClass::Hover, true);
    let stats = session.update(&dom, &styles, &device, &states, &[]);

    assert_eq!(stats.snapshots, 1);
    assert_eq!(stats.hints, 1);
    assert_eq!(stats.restyled_elements, 2);
    assert!(stats.selector_elements < stats.total_elements);
    assert!(!stats.full_document);
    assert_eq!(
        session
            .styles()
            .computed_style(by_id(&dom, "leaf"), "color"),
        Some("rgb(0, 0, 255)".to_string())
    );
    assert_matches_full(&dom, &session, &styles, &states);
}

#[test]
fn structural_selector_restyles_what_changed_place_after_insert_and_remove() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><ul id='list'><li id='first'></li></ul><aside></aside></body></html>",
    );
    let mut discarded = Vec::new();
    dom.drain_mutations(&mut discarded);
    let styles = StyleSet::cambium(&["li:last-child { color: #0000ff; }"]);
    let states = InteractionStates::default();
    let device = Device::screen(800.0, 600.0);
    let mut session = IncrementalStyle::new();
    session.update(&dom, &styles, &device, &states, &[]);

    let list = by_id(&dom, "list");
    let first = by_id(&dom, "first");
    let second = dom.create_element(dom.element_name(first).expect("li name").clone());
    dom.set_attribute(second, attr("id"), "second");
    dom.append_child(list, second);
    let mut mutations = Vec::new();
    dom.drain_mutations(&mut mutations);
    let inserted = session.update(&dom, &styles, &device, &states, &mutations);

    assert_eq!(inserted.hints, 2);
    assert_eq!(inserted.restyled_elements, 2);
    assert!(inserted.restyled_elements < inserted.total_elements);
    assert_eq!(
        session.styles().computed_style(first, "color"),
        Some("rgb(0, 0, 0)".to_string())
    );
    assert_eq!(
        session.styles().computed_style(second, "color"),
        Some("rgb(0, 0, 255)".to_string())
    );
    assert_matches_full(&dom, &session, &styles, &states);

    dom.remove(second);
    mutations.clear();
    dom.drain_mutations(&mut mutations);
    let removed = session.update(&dom, &styles, &device, &states, &mutations);

    assert_eq!(removed.hints, 1);
    assert_eq!(removed.restyled_elements, 1);
    assert!(removed.restyled_elements < removed.total_elements);
    assert_eq!(
        session.styles().computed_style(first, "color"),
        Some("rgb(0, 0, 255)".to_string())
    );
    assert_matches_full(&dom, &session, &styles, &states);
}

#[test]
fn stylesheet_generation_makes_document_wide_work_explicit() {
    let dom = ScriptedDom::from_serialized_document(
        "<html><body><main id='left'></main><aside id='right'></aside></body></html>",
    );
    let mut styles = StyleSet::cambium(&["#left { color: #0000ff; }"]);
    let states = InteractionStates::default();
    let device = Device::screen(800.0, 600.0);
    let mut session = IncrementalStyle::new();
    session.update(&dom, &styles, &device, &states, &[]);

    styles
        .insert_author_rule(0, "#right { color: #008000; }", 1)
        .expect("insert rule");
    let stats = session.update(&dom, &styles, &device, &states, &[]);

    assert!(stats.stylesheet_invalidated);
    assert!(stats.full_document);
    assert_eq!(stats.restyled_elements, stats.total_elements);
    assert_eq!(
        session
            .styles()
            .computed_style(by_id(&dom, "right"), "color"),
        Some("rgb(0, 128, 0)".to_string())
    );
}

fn settled(css: &str, html: &str) -> (ScriptedDom, StyleSet, IncrementalStyle<NodeId>) {
    let mut dom = ScriptedDom::from_serialized_document(html);
    let styles = StyleSet::cambium(&[css]);
    let mut session = IncrementalStyle::new();
    let mut mutations = Vec::new();
    dom.drain_mutations(&mut mutations);
    session.update(
        &dom,
        &styles,
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
        &mutations,
    );
    (dom, styles, session)
}

#[test]
fn has_follows_changes_below_and_beside_its_anchor() {
    let html = "<html><body><main id='main'><section id='section'><p id='p'><b id='b'>x</b></p>\
                </section><aside id='aside'><i id='i'></i></aside><p id='tail'></p></main></body></html>";
    let css = "section:has(.on) { color: #ff0000 } section:has(~ aside > .near) p { color: #00ff00 } \
               main:not(:has(em)) > #tail { color: #0000ff } p:has(:hover) { width: 7px } \
               aside:has(> :empty) { height: 9px } section:has(+ aside + p:last-child) { left: 3px }";
    let steps: [(&str, fn(&mut ScriptedDom)); 7] = [
        ("class below", |dom| {
            let node = by_id(dom, "b");
            dom.set_attribute(node, attr("class"), "on");
        }),
        ("class in a later sibling", |dom| {
            let node = by_id(dom, "i");
            dom.set_attribute(node, attr("class"), "near");
        }),
        ("insertion", |dom| {
            let em = dom.create_element(QualName::new(
                None,
                Namespace::from("http://www.w3.org/1999/xhtml"),
                LocalName::from("em"),
            ));
            let text = dom.create_text("em");
            dom.append_child(em, text);
            let parent = by_id(dom, "aside");
            dom.append_child(parent, em);
        }),
        ("text", |dom| {
            let text = dom.create_text("words");
            let parent = by_id(dom, "i");
            dom.append_child(parent, text);
        }),
        ("sibling insertion", |dom| {
            let em = dom.create_element(QualName::new(
                None,
                Namespace::from("http://www.w3.org/1999/xhtml"),
                LocalName::from("div"),
            ));
            let parent = by_id(dom, "main");
            dom.append_child(parent, em);
        }),
        ("removal", |dom| {
            let node = by_id(dom, "b");
            dom.remove(node);
        }),
        ("class removal", |dom| {
            let node = by_id(dom, "i");
            dom.remove_attribute(node, attr("class"));
        }),
    ];
    let (mut dom, styles, mut session) = settled(css, html);
    let states = InteractionStates::default();
    let device = Device::screen(800.0, 600.0);
    for (step, change) in steps {
        let before = resolve_styles(&dom, &styles, &device, &states);
        change(&mut dom);
        let mut mutations = Vec::new();
        dom.drain_mutations(&mut mutations);
        session.update(&dom, &styles, &device, &states, &mutations);
        assert_matches_full(&dom, &session, &styles, &states);
        let after = resolve_styles(&dom, &styles, &device, &states);
        assert_ne!(before, after, "{step} changed nothing");
    }
}

#[test]
fn has_follows_interaction_state() {
    let (dom, styles, mut session) = settled(
        "main:has(b:hover) p { color: #ff0000 }",
        "<html><body><main><b id='b'>x</b><p id='p'>y</p></main></body></html>",
    );
    let mut states = InteractionStates::default();
    states.set(by_id(&dom, "b"), StatePseudoClass::Hover, true);
    let before = session.styles().get(by_id(&dom, "p")).cloned();
    session.update(&dom, &styles, &Device::screen(800.0, 600.0), &states, &[]);
    assert_ne!(before.as_ref(), session.styles().get(by_id(&dom, "p")));
    assert_matches_full(&dom, &session, &styles, &states);
}

#[test]
fn an_unrelated_class_change_leaves_has_anchors_alone() {
    let (mut dom, styles, mut session) = settled(
        "body:has(.modal) { color: #ff0000 }",
        "<html><body><main><b id='b'>x</b></main><p>y</p></body></html>",
    );
    let states = InteractionStates::default();
    let device = Device::screen(800.0, 600.0);
    let node = by_id(&dom, "b");
    let mut mutations = Vec::new();
    dom.set_attribute(node, attr("class"), "other");
    dom.drain_mutations(&mut mutations);
    let stats = session.update(&dom, &styles, &device, &states, &mutations);
    assert_eq!(stats.restyled_elements, 1);
    dom.set_attribute(node, attr("class"), "modal other");
    mutations.clear();
    dom.drain_mutations(&mut mutations);
    let stats = session.update(&dom, &styles, &device, &states, &mutations);
    assert!(stats.restyled_elements > 1);
    assert_matches_full(&dom, &session, &styles, &states);
}

#[test]
fn slotted_content_inherits_from_a_changed_slot() {
    let html = |name: &str| {
        QualName::new(
            None,
            Namespace::from("http://www.w3.org/1999/xhtml"),
            LocalName::from(name),
        )
    };
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=host><b id=light><i id=deep>text</i></b></div></body></html>",
    );
    let host = by_id(&dom, "host");
    let init = ShadowRootInit {
        mode: ShadowRootMode::Open,
        delegates_focus: false,
        clonable: false,
        serializable: false,
        slot_assignment: SlotAssignmentMode::Named,
    };
    let root = dom
        .attach_shadow(host, init)
        .expect("a div hosts a shadow root");
    let wrapper = dom.create_element(html("p"));
    let slot = dom.create_element(html("slot"));
    dom.append_child(root, wrapper);
    dom.append_child(wrapper, slot);
    let styles = StyleSet::cambium(&["b { width: 2em } i { height: 2em }"]);
    let states = InteractionStates::default();
    let device = Device::screen(800.0, 600.0);
    let mut session = IncrementalStyle::new();
    let mut mutations = Vec::new();
    dom.drain_mutations(&mut mutations);
    session.update(&dom, &styles, &device, &states, &mutations);
    for (node, style, width) in [
        (slot, "font-size: 20px; color: red", "40px"),
        (wrapper, "font-size: 30px", "40px"),
        (slot, "color: blue", "60px"),
        (host, "font-size: 10px", "60px"),
        (wrapper, "", "20px"),
    ] {
        dom.set_attribute(node, attr("style"), style);
        mutations.clear();
        dom.drain_mutations(&mut mutations);
        session.update(&dom, &styles, &device, &states, &mutations);
        assert_matches_full(&dom, &session, &styles, &states);
        let light = session.styles().get(by_id(&dom, "light")).unwrap();
        assert_eq!(light.width.to_string(), width, "{style}");
    }
}
