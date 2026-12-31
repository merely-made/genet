use layout_dom_api::{LayoutDomMut, ShadowRootInit};

use super::*;

fn html(local: &str) -> QualName {
    let ns = Namespace::from("http://www.w3.org/1999/xhtml");
    QualName::new(None, ns, LocalName::from(local))
}

fn plain(local: &str) -> QualName {
    QualName::new(None, Namespace::from(""), LocalName::from(local))
}

struct Page {
    dom: ScriptedDom,
    host: NodeId,
    root: NodeId,
}

impl Page {
    fn new(slot_assignment: SlotAssignmentMode) -> Self {
        let mut dom = ScriptedDom::new();
        let host = dom.create_element(html("div"));
        dom.append_child(dom.document(), host);
        let init = ShadowRootInit {
            slot_assignment,
            ..ShadowRootInit::default()
        };
        let root = dom.attach_shadow(host, init).unwrap();
        Self { dom, host, root }
    }

    fn slot(&mut self, name: &str) -> NodeId {
        let slot = self.dom.create_element(html("slot"));
        self.dom.set_attribute(slot, plain("name"), name);
        self.dom.append_child(self.root, slot);
        slot
    }

    fn child(&mut self, slot: &str) -> NodeId {
        let child = self.dom.create_element(html("p"));
        self.dom.set_attribute(child, plain("slot"), slot);
        self.dom.append_child(self.host, child);
        child
    }

    fn held(&self, slot: NodeId) -> Vec<NodeId> {
        self.dom.assigned_nodes_of(slot)
    }

    fn agrees(&mut self) {
        let before = (
            self.dom.slots.assigned.clone(),
            self.dom.slots.slot_of.clone(),
        );
        self.dom.assign_tree(self.root);
        let after = (
            self.dom.slots.assigned.clone(),
            self.dom.slots.slot_of.clone(),
        );
        assert_eq!(before, after);
    }
}

#[test]
fn children_keep_their_order_wherever_they_are_put() {
    let mut page = Page::new(SlotAssignmentMode::Named);
    let (one, two) = (page.slot(""), page.slot("two"));
    let first = page.child("");
    let other = page.child("two");
    let last = page.child("");
    let middle = page.dom.create_text("middle");
    page.dom.insert_before(page.host, middle, Some(last));
    let front = page.dom.create_text("front");
    page.dom.insert_before(page.host, front, Some(first));
    assert_eq!(page.held(one), [front, first, middle, last]);
    assert_eq!(page.held(two), [other]);
    page.agrees();
    page.dom.append_child(page.host, first);
    assert_eq!(page.held(one), [front, middle, last, first]);
    page.dom
        .set_attribute(middle_of(&page), plain("slot"), "two");
    assert_eq!(page.held(two), [other, last]);
    page.agrees();
    page.dom.remove_child(front);
    assert_eq!(page.dom.assigned_slot_of(front), None);
    assert_eq!(page.held(one), [middle, first]);
    page.agrees();
}

fn middle_of(page: &Page) -> NodeId {
    let kids: Vec<NodeId> = page.dom.dom_children(page.host).collect();
    kids[kids.len() - 2]
}

#[test]
fn the_first_slot_of_a_name_takes_the_children() {
    let mut page = Page::new(SlotAssignmentMode::Named);
    let late = page.slot("a");
    let child = page.child("a");
    assert_eq!(page.held(late), [child]);
    let early = page.dom.create_element(html("slot"));
    page.dom.set_attribute(early, plain("name"), "a");
    page.dom.take_slot_changes();
    page.dom.insert_before(page.root, early, Some(late));
    assert_eq!((page.held(early), page.held(late)), (vec![child], vec![]));
    assert_eq!(page.dom.take_slot_changes(), [early, late]);
    page.dom.set_attribute(early, plain("name"), "b");
    assert_eq!((page.held(early), page.held(late)), (vec![], vec![child]));
    page.dom.set_attribute(early, plain("name"), "a");
    page.dom.take_slot_changes();
    page.dom.remove_child(early);
    assert_eq!((page.held(early), page.held(late)), (vec![], vec![child]));
    assert_eq!(page.dom.take_slot_changes(), [late, early]);
    page.agrees();
}

#[test]
fn a_change_is_told_once_until_it_is_taken() {
    let mut page = Page::new(SlotAssignmentMode::Named);
    let slot = page.slot("");
    assert!(!page.dom.has_slot_changes());
    page.child("");
    page.child("");
    assert!(page.dom.announce_slot_changes());
    page.child("");
    assert!(!page.dom.has_slot_changes() && !page.dom.announce_slot_changes());
    assert_eq!(page.dom.take_slot_changes(), [slot]);
    let empty = page.slot("empty");
    assert!(!page.dom.has_slot_changes());
    let fallback = page.dom.create_text("fallback");
    page.dom.append_child(empty, fallback);
    assert_eq!(page.dom.take_slot_changes(), [empty]);
    let hidden = page.dom.create_text("hidden");
    page.dom.append_child(slot, hidden);
    assert!(!page.dom.has_slot_changes());
}

#[test]
fn a_choice_by_hand_outlives_moves() {
    let mut page = Page::new(SlotAssignmentMode::Manual);
    let (one, two) = (page.slot(""), page.slot(""));
    let (a, b) = (page.child(""), page.child(""));
    let away = page.dom.create_element(html("i"));
    page.dom.choose_slottables(one, vec![b, away, a, b]);
    assert_eq!(page.held(one), [b, a]);
    page.dom.append_child(page.host, away);
    assert_eq!(page.held(one), [b, away, a]);
    page.dom.take_slot_changes();
    page.dom.choose_slottables(two, vec![a]);
    assert_eq!((page.held(one), page.held(two)), (vec![b, away], vec![a]));
    assert_eq!(page.dom.take_slot_changes(), [one, two]);
    page.dom.remove_child(one);
    assert_eq!(
        (page.held(one), page.dom.assigned_slot_of(b)),
        (vec![], None)
    );
    page.dom.append_child(page.root, one);
    assert_eq!(page.held(one), [b, away]);
    page.agrees();
}

#[test]
fn nested_slots_are_flattened_with_their_fallback() {
    let mut page = Page::new(SlotAssignmentMode::Named);
    let outer = page.slot("");
    let inner = page.dom.create_element(html("slot"));
    let (text, comment) = (page.dom.create_text("x"), page.dom.create_comment("c"));
    page.dom.append_child(inner, text);
    page.dom.append_child(inner, comment);
    page.dom.append_child(outer, inner);
    assert_eq!(page.dom.flattened_slottables(outer), [text]);
    let child = page.child("");
    assert_eq!(page.dom.flattened_slottables(outer), [child]);
    page.dom.remove_child(outer);
    assert_eq!(page.dom.flattened_slottables(outer), []);
}
