use std::cell::RefCell;
use std::rc::Rc;

use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, 
    LayoutDomMut, LocalName, Namespace, QualName, ShadowRootInit, ShadowRootMode,
};

use crate::*;

fn el(dom: &mut ScriptedDom, name: &str) -> NodeId {
    dom.create_element(QualName::new(None, Namespace::from("http://www.w3.org/1999/xhtml"), LocalName::from(name)))
}

fn spec(token: u64, ty: &str, capture: bool) -> ListenerSpec {
    ListenerSpec {
        owner: Owner::SCRIPT,
        token,
        event_type: ty.into(),
        capture,
        once: false,
        passive: false,
    }
}

fn init(ty: &str, bubbles: bool) -> EventInit {
    EventInit {
        event_type: ty.into(),
        bubbles,
        stop_propagation: false,
        stop_immediate: false,
        canceled: false,
        activation_event: false,
    }
}

type Hook = Box<dyn FnMut(u64, &Invocation<'_>) -> InvokeResult>;

struct Rec {
    log: Vec<(u64, TargetKey, Option<TargetKey>, Phase)>,
    hook: Hook,
}

impl Rec {
    fn new() -> Self {
        Rec {
            log: Vec::new(),
            hook: Box::new(|_, _| InvokeResult::default()),
        }
    }
    fn tokens(&self) -> Vec<u64> {
        self.log.iter().map(|e| e.0).collect()
    }
}

impl Invoker for Rec {
    fn invoke(&mut self, call: Invocation<'_>) -> InvokeResult {
        self.log
            .push((call.listener.token, call.current_target, call.target, call.phase));
        (self.hook)(call.listener.token, &call)
    }
}

fn run(
    reg: &RefCell<Registry>,
    dom: &ScriptedDom,
    target: TargetKey,
    window: Option<u64>,
    ev: &EventInit,
    rec: &mut Rec,
) -> DispatchOutcome {
    let path = build_path(dom, target, window, &ev.event_type, true);
    dispatch(reg, path, ev, rec)
}

struct Tree {
    dom: ScriptedDom,
    outer: NodeId,
    inner: NodeId,
}

fn tree() -> Tree {
    let mut dom = ScriptedDom::new();
    let root = dom.document();
    let outer = el(&mut dom, "div");
    let inner = el(&mut dom, "span");
    dom.append_child(root, outer);
    dom.append_child(outer, inner);
    Tree { dom, outer, inner }
}

#[test]
fn capture_target_bubble_order_with_window() {
    let t = tree();
    let reg = RefCell::new(Registry::new());
    let (doc, w) = (TargetKey::Node(t.dom.document()), TargetKey::Window(9));
    let (o, i) = (TargetKey::Node(t.outer), TargetKey::Node(t.inner));
    {
        let mut r = reg.borrow_mut();
        r.add(w, spec(1, "x", true));
        r.add(w, spec(2, "x", false));
        r.add(doc, spec(3, "x", false));
        r.add(o, spec(4, "x", true));
        r.add(o, spec(5, "x", false));
        r.add(i, spec(6, "x", false));
        r.add(i, spec(7, "x", true));
    }
    let mut rec = Rec::new();
    run(&reg, &t.dom, i, Some(9), &init("x", true), &mut rec);
    assert_eq!(rec.tokens(), vec![1, 4, 7, 6, 5, 3, 2]);
    let phases: Vec<_> = rec.log.iter().map(|e| e.3).collect();
    assert_eq!(phases[2], Phase::AtTarget);
    assert_eq!(phases[3], Phase::AtTarget);
    assert_eq!(phases[4], Phase::Bubbling);
    assert_eq!(rec.log[0].2, Some(i));
}

#[test]
fn non_bubbling_event_skips_bubble_phase_above_target() {
    let t = tree();
    let reg = RefCell::new(Registry::new());
    let (o, i) = (TargetKey::Node(t.outer), TargetKey::Node(t.inner));
    reg.borrow_mut().add(o, spec(1, "x", false));
    reg.borrow_mut().add(o, spec(2, "x", true));
    reg.borrow_mut().add(i, spec(3, "x", false));
    let mut rec = Rec::new();
    run(&reg, &t.dom, i, None, &init("x", false), &mut rec);
    assert_eq!(rec.tokens(), vec![2, 3]);
}

#[test]
fn stop_propagation_finishes_node_stop_immediate_does_not() {
    let t = tree();
    let reg = RefCell::new(Registry::new());
    let (o, i) = (TargetKey::Node(t.outer), TargetKey::Node(t.inner));
    for token in 1..=2 {
        reg.borrow_mut().add(i, spec(token, "x", false));
    }
    reg.borrow_mut().add(o, spec(3, "x", false));
    let mut rec = Rec::new();
    rec.hook = Box::new(|token, _| InvokeResult {
        stop_propagation: token == 1,
        ..Default::default()
    });
    run(&reg, &t.dom, i, None, &init("x", true), &mut rec);
    assert_eq!(rec.tokens(), vec![1, 2]);
    let mut rec = Rec::new();
    rec.hook = Box::new(|token, _| InvokeResult {
        stop_immediate: token == 1,
        ..Default::default()
    });
    run(&reg, &t.dom, i, None, &init("x", true), &mut rec);
    assert_eq!(rec.tokens(), vec![1]);
}

#[test]
fn preset_stop_flag_runs_nothing() {
    let t = tree();
    let reg = RefCell::new(Registry::new());
    let i = TargetKey::Node(t.inner);
    reg.borrow_mut().add(i, spec(1, "x", false));
    let mut ev = init("x", true);
    ev.stop_propagation = true;
    let mut rec = Rec::new();
    run(&reg, &t.dom, i, None, &ev, &mut rec);
    assert!(rec.log.is_empty());
}

#[test]
fn once_removes_before_call_and_removal_skips_pending() {
    let t = tree();
    let reg = Rc::new(RefCell::new(Registry::new()));
    let i = TargetKey::Node(t.inner);
    reg.borrow_mut().add(
        i,
        ListenerSpec {
            once: true,
            ..spec(1, "x", false)
        },
    );
    reg.borrow_mut().add(i, spec(2, "x", false));
    reg.borrow_mut().add(i, spec(3, "x", false));
    let mut rec = Rec::new();
    rec.hook = Box::new({
        let reg = reg.clone();
        move |token, _| {
            if token == 2 {
                reg.borrow_mut().remove(i, Owner::SCRIPT, 3, "x", false);
            }
            InvokeResult::default()
        }
    });
    run(&reg, &t.dom, i, None, &init("x", true), &mut rec);
    assert_eq!(rec.tokens(), vec![1, 2]);
    let mut rec = Rec::new();
    run(&reg, &t.dom, i, None, &init("x", true), &mut rec);
    assert_eq!(rec.tokens(), vec![2], "the once listener and the removed one are gone");
}

#[test]
fn duplicate_listener_is_ignored_and_remove_reports() {
    let mut r = Registry::new();
    let t = TargetKey::Object(1);
    assert!(r.add(t, spec(1, "x", false)).is_some());
    assert!(r.add(t, spec(1, "x", false)).is_none());
    assert!(r.add(t, spec(1, "x", true)).is_some());
    assert!(r.has_type("x"));
    assert!(r.remove(t, Owner::SCRIPT, 1, "x", false));
    assert!(!r.remove(t, Owner::SCRIPT, 1, "x", false));
    assert!(r.token_in_use(t, Owner::SCRIPT, 1));
    r.remove(t, Owner::SCRIPT, 1, "x", true);
    assert!(!r.has_type("x"));
    assert!(!r.token_in_use(t, Owner::SCRIPT, 1));
}

fn shadow_tree(mode: ShadowRootMode) -> (ScriptedDom, NodeId, NodeId, NodeId) {
    let mut dom = ScriptedDom::new();
    let root = dom.document();
    let host = el(&mut dom, "div");
    dom.append_child(root, host);
    let sr = dom
        .attach_shadow(
            host,
            ShadowRootInit {
                mode,
                ..Default::default()
            },
        )
        .unwrap();
    let inner = el(&mut dom, "span");
    dom.append_child(sr, inner);
    (dom, host, sr, inner)
}

#[test]
fn composed_event_retargets_to_host_outside_the_shadow_tree() {
    let (dom, host, sr, inner) = shadow_tree(ShadowRootMode::Open);
    let reg = RefCell::new(Registry::new());
    let (h, s, i) = (TargetKey::Node(host), TargetKey::Node(sr), TargetKey::Node(inner));
    {
        let mut r = reg.borrow_mut();
        r.add(i, spec(1, "x", false));
        r.add(s, spec(2, "x", false));
        r.add(h, spec(3, "x", false));
    }
    let mut rec = Rec::new();
    run(&reg, &dom, i, None, &init("x", true), &mut rec);
    assert_eq!(rec.tokens(), vec![1, 2, 3]);
    assert_eq!(rec.log[1].2, Some(i), "inside the tree the real target");
    assert_eq!(rec.log[2].2, Some(h), "outside, the host");
    assert_eq!(rec.log[2].3, Phase::AtTarget, "host is at-target for its own level");
}

#[test]
fn non_composed_event_stops_at_the_shadow_root() {
    let (dom, host, sr, inner) = shadow_tree(ShadowRootMode::Open);
    let reg = RefCell::new(Registry::new());
    reg.borrow_mut().add(TargetKey::Node(sr), spec(1, "x", false));
    reg.borrow_mut().add(TargetKey::Node(host), spec(2, "x", false));
    let path = build_path(&dom, TargetKey::Node(inner), None, "x", false);
    let mut rec = Rec::new();
    dispatch(&reg, path, &init("x", true), &mut rec);
    assert_eq!(rec.tokens(), vec![1]);
}

#[test]
fn composed_path_hides_closed_tree_from_outside() {
    let (dom, host, sr, inner) = shadow_tree(ShadowRootMode::Closed);
    let (h, s, i) = (TargetKey::Node(host), TargetKey::Node(sr), TargetKey::Node(inner));
    let doc = TargetKey::Node(dom.document());
    let path = build_path(&dom, i, Some(4), "x", true);
    let w = TargetKey::Window(4);
    assert_eq!(composed_path(&path.items, i), vec![i, s, h, doc, w]);
    assert_eq!(composed_path(&path.items, h), vec![h, doc, w]);
    assert_eq!(composed_path(&path.items, s), vec![i, s, h, doc, w]);
    assert!(!path.clear_targets, "the path exits through the host, whose root is the document");
    let sealed = build_path(&dom, i, Some(4), "x", false);
    assert!(sealed.clear_targets, "a path ending inside the shadow tree nulls event.target afterwards");
}

fn dispatch_with(
    dom: &ScriptedDom,
    target: NodeId,
    related: NodeId,
    bubbles: bool,
) -> (Vec<(TargetKey, Option<TargetKey>)>, DispatchOutcome) {
    let mut path = build_path(dom, TargetKey::Node(target), Some(4), "x", true);
    path.relate(dom, &RelatedNode::new(dom, related));
    let places = path.items.iter().map(|item| (item.target, item.related)).collect();
    let registry = RefCell::new(Registry::new());
    (places, dispatch(&registry, path, &init("x", bubbles), &mut Rec::new()))
}

#[test]
fn a_related_node_that_is_the_target_itself_goes_all_the_way_up() {
    let t = tree();
    let inner = Some(TargetKey::Node(t.inner));
    let (places, outcome) = dispatch_with(&t.dom, t.inner, t.inner, true);
    let expected = [
        (TargetKey::Node(t.inner), inner),
        (TargetKey::Node(t.outer), inner),
        (TargetKey::Node(t.dom.document()), inner),
        (TargetKey::Window(4), inner),
    ];
    assert_eq!(places, expected);
    assert_eq!((outcome.last_target, outcome.last_related), (inner, inner));
    assert!(!outcome.clear_targets);
}

#[test]
fn a_path_ends_where_the_related_node_would_be_the_target() {
    let (dom, host, sr, inner) = shadow_tree(ShadowRootMode::Open);
    let (h, s, i) = (TargetKey::Node(host), TargetKey::Node(sr), TargetKey::Node(inner));
    for (related, seen) in [(inner, i), (sr, s), (host, h)] {
        let (places, outcome) = dispatch_with(&dom, inner, related, true);
        assert_eq!(places, [(i, Some(seen)), (s, Some(seen))]);
        assert!(outcome.clear_targets, "the target stays inside the shadow tree");
    }
    for related in [inner, sr] {
        let (places, outcome) = dispatch_with(&dom, host, related, true);
        assert_eq!(places, []);
        assert_eq!((outcome.last_target, outcome.last_related), (None, None));
        assert!(!outcome.clear_targets);
    }
}

#[test]
fn an_event_ends_with_the_targets_that_the_outermost_tree_saw() {
    let (mut dom, host, sr, inner) = shadow_tree(ShadowRootMode::Closed);
    let other = el(&mut dom, "p");
    let body = dom.document();
    dom.append_child(host, other);
    let (h, i, o) = (TargetKey::Node(host), TargetKey::Node(inner), TargetKey::Node(other));
    for bubbles in [true, false] {
        let (places, outcome) = dispatch_with(&dom, inner, other, bubbles);
        assert_eq!(places.len(), 5);
        assert_eq!((outcome.last_target, outcome.last_related), (Some(h), Some(o)));
        assert!(!outcome.clear_targets);

        let (places, outcome) = dispatch_with(&dom, other, inner, bubbles);
        assert_eq!(places[0], (o, Some(h)));
        assert_eq!((outcome.last_target, outcome.last_related), (Some(o), Some(h)));
        assert!(!outcome.clear_targets);
    }
    let (places, _) = dispatch_with(&dom, sr, inner, true);
    assert_eq!(places, [(TargetKey::Node(sr), Some(i))]);
    let (places, _) = dispatch_with(&dom, body, inner, true);
    assert_eq!(places, [(TargetKey::Node(body), Some(h)), (TargetKey::Window(4), Some(h))]);
}

#[test]
fn assigned_node_path_goes_through_the_slot() {
    let mut dom = ScriptedDom::new();
    let root = dom.document();
    let host = el(&mut dom, "div");
    dom.append_child(root, host);
    let light = el(&mut dom, "span");
    dom.append_child(host, light);
    let sr = dom.attach_shadow(host, ShadowRootInit::default()).unwrap();
    let slot = el(&mut dom, "slot");
    dom.append_child(sr, slot);
    assert_eq!(dom.assigned_slot_of(light), Some(slot));
    let path = build_path(&dom, TargetKey::Node(light), None, "x", true);
    let order: Vec<_> = path.items.iter().map(|p| p.target).collect();
    assert_eq!(
        order[..4],
        [
            TargetKey::Node(light),
            TargetKey::Node(slot),
            TargetKey::Node(sr),
            TargetKey::Node(host)
        ]
    );
}

#[test]
fn non_node_target_has_a_single_item_path() {
    let dom = ScriptedDom::new();
    let reg = RefCell::new(Registry::new());
    let t = TargetKey::Object(5);
    reg.borrow_mut().add(t, spec(1, "x", false));
    reg.borrow_mut().add(t, spec(2, "x", true));
    let mut rec = Rec::new();
    run(&reg, &dom, t, None, &init("x", true), &mut rec);
    assert_eq!(rec.tokens(), vec![2, 1]);
}

#[test]
fn document_does_not_reach_window_for_load() {
    let t = tree();
    let path = build_path(&t.dom, TargetKey::Node(t.inner), Some(1), "load", true);
    assert!(!path.items.iter().any(|p| p.target == TargetKey::Window(1)));
}

#[test]
fn the_focus_shows_unless_a_press_put_it_there() {
    use crate::focus::FocusCue;
    let mut cue = FocusCue::default();
    cue.moved(false, None);
    assert!(cue.shows(), "a script moved it before anyone did anything");
    cue.press(true);
    cue.moved(false, None);
    assert!(!cue.shows());
    cue.moved(false, None);
    assert!(!cue.shows(), "a script carries on what the press began");
    cue.moved(true, None);
    assert!(cue.shows(), "where a person types it always does");
    cue.moved(false, None);
    assert!(!cue.shows());
    cue.key();
    assert!(cue.shows());
    cue.moved(false, None);
    assert!(cue.shows());
    cue.moved(true, Some(false));
    assert!(!cue.shows(), "a script may ask for either");
    cue.press(false);
    cue.moved(false, None);
    assert!(
        cue.shows(),
        "the last press was on nothing that can have it"
    );
}

#[test]
fn text_is_typed_into_fields_and_editable_elements() {
    let mut dom = ScriptedDom::new();
    let attr = |name: &str| QualName::new(None, Namespace::from(""), LocalName::from(name));
    for (tag, name, value, takes) in [
        ("input", "type", "", true),
        ("input", "type", "Search", true),
        ("input", "type", "datetime-local", true),
        ("input", "type", "nonsense", true),
        ("input", "type", "CHECKBOX", false),
        ("input", "type", "range", false),
        ("textarea", "id", "a", true),
        ("select", "id", "b", false),
        ("div", "contenteditable", "", true),
        ("div", "contenteditable", "false", false),
        ("button", "tabindex", "0", false),
    ] {
        let node = el(&mut dom, tag);
        dom.set_attribute(node, attr(name), value);
        let scope = crate::focus::FocusScope::new(&dom, dom.document());
        assert_eq!(scope.takes_text(node), takes, "{tag} {name}={value}");
    }
}
