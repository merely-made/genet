use genet_document_resources::{ResolvedDocumentResources, ResolvedStylesheet, StylesheetOwner};
use genet_livery::{Device, InteractionStates, StyleSet, resolve_styles};
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};

type Id = <StaticDocument as LayoutDom>::NodeId;

fn find(dom: &StaticDocument, id: Id, needle: &str) -> Option<Id> {
    if dom.attribute(id, &Namespace::from(""), &LocalName::from("id")) == Some(needle) {
        return Some(id);
    }
    dom.dom_children(id)
        .find_map(|child| find(dom, child, needle))
}

fn by_id(dom: &StaticDocument, needle: &str) -> Id {
    if let Some(found) = find(dom, dom.document(), needle) {
        return found;
    }
    for root in dom.shadow_roots() {
        if let Some(found) = find(dom, root, needle) {
            return found;
        }
    }
    panic!("no element with id {needle}");
}

const PAGE: &str = "<!doctype html><html><body>\
     <div id='host'>\
       <template shadowrootmode='open'>\
         <style>span { color: rgb(0, 128, 0); } :host { color: rgb(0, 0, 255); }\
                ::slotted(span) { font-style: italic; }</style>\
         <b id='shadow-b'>chrome</b>\
         <slot name='body'><i id='fallback'>none</i></slot>\
         <slot id='empty-slot'><i id='fallback-default'>nothing</i></slot>\
       </template>\
       <span id='light' slot='body'>content</span>\
     </div>\
     <span id='outside'>outside</span>\
     </body></html>";

fn document() -> StaticDocument {
    StaticDocument::parse(PAGE)
}

fn style_set(dom: &StaticDocument, extra_document_css: &str) -> StyleSet {
    let mut resources = ResolvedDocumentResources::discover(dom, None).stylesheets;
    if !extra_document_css.is_empty() {
        resources.push(ResolvedStylesheet {
            sheet_id: u64::MAX,
            owner: StylesheetOwner::Inline,
            owner_node: None,
            owner_version: 0,
            source_url: None,
            requested_url: None,
            content_type: None,
            media: None,
            imports: Vec::new(),
            import_parent: None,
            text: extra_document_css.to_owned(),
            document_order: u64::MAX,
        });
    }
    StyleSet::cambium_resources(&resources)
}

#[test]
fn declarative_template_becomes_a_shadow_root_with_slot_assignment() {
    let dom = document();
    assert!(dom.has_shadow_trees(), "the post-parse pass built no root");
    assert_eq!(dom.shadow_roots().len(), 1);

    let host = by_id(&dom, "host");
    let root = dom.shadow_root(host).expect("host has a shadow root");
    assert_eq!(dom.kind(root), NodeKind::ShadowRoot);
    assert_eq!(dom.shadow_host(root), Some(host));
    assert_eq!(dom.parent(root), None);
    assert!(
        !dom.dom_children(host).any(|child| child == root),
        "a shadow root must not appear among its host's children"
    );
    assert!(
        find(&dom, dom.document(), "shadow-b").is_none(),
        "a DOM walk must not reach into the shadow tree"
    );

    let light = by_id(&dom, "light");
    let named = dom
        .dom_children(root)
        .find(|id| {
            dom.attribute(*id, &Namespace::from(""), &LocalName::from("name")) == Some("body")
        })
        .expect("named slot");
    assert_eq!(dom.assigned_slot(light), Some(named));
    assert_eq!(dom.assigned_nodes(named), vec![light]);

    let empty = by_id(&dom, "empty-slot");
    assert!(dom.assigned_nodes(empty).is_empty());
}

#[test]
fn flat_children_splice_the_shadow_tree_in_and_the_light_dom_out() {
    let dom = document();
    let host = by_id(&dom, "host");
    let root = dom.shadow_root(host).expect("root");

    let flat: Vec<_> = dom.flat_children(host).collect();
    let shadow: Vec<_> = dom.dom_children(root).collect();
    assert_eq!(flat, shadow);
    assert!(
        !flat.contains(&by_id(&dom, "light")),
        "a slotted child reaches the flat tree through its slot, not its host"
    );

    let named = dom.assigned_slot(by_id(&dom, "light")).expect("slot");
    assert_eq!(
        dom.flat_children(named).collect::<Vec<_>>(),
        vec![by_id(&dom, "light")]
    );
    let empty = by_id(&dom, "empty-slot");
    assert_eq!(
        dom.flat_children(empty).collect::<Vec<_>>(),
        dom.dom_children(empty).collect::<Vec<_>>()
    );

    let plain = StaticDocument::parse("<!doctype html><html><body><p><i>x</i></p></body></html>");
    assert!(!plain.has_shadow_trees());
    let mut stack = vec![plain.document()];
    while let Some(id) = stack.pop() {
        assert_eq!(
            plain.flat_children(id).collect::<Vec<_>>(),
            plain.dom_children(id).collect::<Vec<_>>()
        );
        stack.extend(plain.dom_children(id));
    }
}

#[test]
fn a_shadow_tree_styles_itself_and_the_document_does_not_reach_in() {
    let dom = document();
    let styles = resolve_styles(
        &dom,
        &style_set(
            &dom,
            "span { font-weight: bold; } b { color: rgb(255, 0, 0); }",
        ),
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
    );

    let shadow_b = by_id(&dom, "shadow-b");
    assert_eq!(
        styles.computed_style(shadow_b, "color").as_deref(),
        Some("rgb(0, 0, 255)"),
        "the document's `b` rule must not cross in; `<b>` inherits :host's blue"
    );
    assert_eq!(
        styles
            .computed_style(by_id(&dom, "outside"), "color")
            .as_deref(),
        Some("rgb(0, 0, 0)"),
        "a shadow tree's stylesheet must not leak into the document"
    );

    let host = by_id(&dom, "host");
    assert_eq!(
        styles.computed_style(host, "color").as_deref(),
        Some("rgb(0, 0, 255)"),
        ":host must style the host element"
    );

    let light = by_id(&dom, "light");
    assert_eq!(
        styles.computed_style(light, "font-style").as_deref(),
        Some("italic"),
        "::slotted() must reach the assigned light-DOM element"
    );
    let outside = by_id(&dom, "outside");
    assert_eq!(
        styles.computed_style(outside, "font-style").as_deref(),
        Some("normal")
    );
    assert_eq!(
        styles.computed_style(light, "font-weight").as_deref(),
        Some("700")
    );
}

#[test]
fn inheritance_follows_the_flat_tree() {
    let dom = StaticDocument::parse(
        "<!doctype html><html><body>\
         <div id='host'>\
           <template shadowrootmode='open'>\
             <style>#wrap { color: rgb(0, 128, 0); }</style>\
             <div id='wrap'><slot></slot></div>\
           </template>\
           <span id='light'>content</span>\
         </div></body></html>",
    );
    let styles = resolve_styles(
        &dom,
        &style_set(&dom, ""),
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
    );
    let light = by_id(&dom, "light");
    assert_eq!(
        styles.computed_style(light, "color").as_deref(),
        Some("rgb(0, 128, 0)"),
        "a slotted element inherits from its slot's flat-tree parent"
    );
}

#[test]
fn slotted_content_and_fallback_content_both_get_boxes() {
    let dom = document();
    let styles = resolve_styles(
        &dom,
        &style_set(&dom, ""),
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
    );
    for id in ["shadow-b", "light", "fallback-default", "host", "outside"] {
        assert!(
            styles.computed_style(by_id(&dom, id), "display").is_some(),
            "{id} should have been styled"
        );
    }
    let named = dom.assigned_slot(by_id(&dom, "light")).expect("slot");
    assert_eq!(
        styles.computed_style(named, "display").as_deref(),
        Some("contents")
    );
    let fallback = by_id(&dom, "fallback");
    assert!(
        styles.computed_style(fallback, "display").is_none(),
        "fallback content of a filled slot must not be rendered"
    );
}

#[test]
fn exportparts_renames_a_part_for_the_outer_scope() {
    let dom = StaticDocument::parse(
        "<!doctype html><html><body>\
         <div id='outer'><template shadowrootmode='open'>\
           <div id='inner' exportparts='knob: handle, plain'><template shadowrootmode='open'>\
             <i id='knob' part='knob'>k</i><i id='plain' part='plain'>p</i>\
           </template></div>\
         </template></div>\
         </body></html>",
    );
    let styles = resolve_styles(
        &dom,
        &style_set(
            &dom,
            "#outer::part(handle) { color: rgb(255, 0, 0); } \
             #outer::part(knob) { font-style: italic; } \
             #outer::part(plain) { color: rgb(0, 128, 0); }",
        ),
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
    );
    let knob = by_id(&dom, "knob");
    assert_eq!(
        styles.computed_style(knob, "color").as_deref(),
        Some("rgb(255, 0, 0)"),
        "the exported name must reach the renamed part"
    );
    assert_eq!(
        styles.computed_style(knob, "font-style").as_deref(),
        Some("normal"),
        "the inner name is not visible from the outer scope"
    );
    assert_eq!(
        styles
            .computed_style(by_id(&dom, "plain"), "color")
            .as_deref(),
        Some("rgb(0, 128, 0)"),
        "an unrenamed export forwards under its own name"
    );
}
