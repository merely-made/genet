use genet_scripted_dom::LayerKind;
use layout_dom_api::{LayoutDomMut, QualName};

use super::*;

struct Page(ScriptedDom);

impl Page {
    fn new(body: &str) -> Self {
        Self(ScriptedDom::from_serialized_document(&format!(
            "<!DOCTYPE html><body>{body}</body>"
        )))
    }

    fn by_id(&self, id: &str) -> NodeId {
        self.0.element_by_id(self.0.document(), id).expect(id)
    }

    fn open(&mut self, id: &str, kind: LayerKind, trigger: Option<&str>) {
        let node = self.by_id(id);
        assert!(self.0.enter_top_layer(node, kind));
        if let Some(trigger) = trigger {
            self.0.set_layer_trigger(node, self.by_id(trigger));
        }
    }

    fn next(&self, from: Option<&str>, backwards: bool) -> Option<String> {
        let scope = FocusScope::new(&self.0, self.0.document());
        let next = scope.sequential(from.map(|id| self.by_id(id)), backwards, false)?;
        scope.attr(next, "id").map(str::to_owned)
    }

    fn order(&self, backwards: bool) -> String {
        let mut order = Vec::new();
        let mut at = self.next(None, backwards);
        while let Some(id) = at {
            at = self.next(Some(&id), backwards);
            order.push(id);
        }
        order.join(" ")
    }
}

const POPOVERS: &str = "<button id=b1></button><div popover id=p0><button id=i0></button></div>
    <div popover id=p1><button id=i1></button></div><button id=b2></button>
    <button id=t0></button><button id=t1></button><button id=t2></button>
    <div popover id=p2></div><button id=t3></button><button id=b3></button>";

#[test]
fn an_open_popover_follows_its_button() {
    let mut page = Page::new(POPOVERS);
    assert_eq!(page.order(false), "b1 b2 t0 t1 t2 t3 b3");
    page.open("p0", LayerKind::Popover, None);
    page.open("p1", LayerKind::Popover, Some("t1"));
    page.open("p2", LayerKind::Popover, Some("t2"));
    assert_eq!(page.order(false), "b1 i0 b2 t0 t1 i1 t2 t3 b3");
    assert_eq!(page.order(true), "b3 t3 t2 i1 t1 t0 b2 i0 b1");
    let disabled = QualName::new(None, Namespace::from(""), LocalName::from("disabled"));
    let button = page.by_id("t1");
    page.0.set_attribute(button, disabled, "");
    assert_eq!(page.next(Some("i1"), true).as_deref(), Some("t0"));
    assert_eq!(page.next(Some("t1"), false).as_deref(), Some("i1"));
}

#[test]
fn a_popover_that_holds_its_button_stays_where_it_is() {
    let mut page = Page::new(
        "<button id=a></button><div popover id=p><button id=in></button></div><button id=z></button>",
    );
    page.open("p", LayerKind::Popover, Some("in"));
    assert_eq!(page.order(false), "a in z");
    let mut page = Page::new(
        "<button id=a></button><div popover id=p><button id=in></button></div>
         <div popover id=q><button id=on></button></div><button id=z></button>",
    );
    page.open("p", LayerKind::Popover, Some("on"));
    page.open("q", LayerKind::Popover, Some("in"));
    assert_eq!(page.order(false), "a in on z");
}

#[test]
fn a_dialog_takes_the_focus_but_no_tab() {
    let mut page = Page::new(
        "<button id=a></button><div inert><dialog id=d open><button id=in></button></dialog></div>",
    );
    let dialog = page.by_id("d");
    let is_focusable = |page: &Page, id: &str| {
        FocusScope::new(&page.0, page.0.document()).focusable(page.by_id(id))
    };
    assert!(!is_focusable(&page, "in"));
    page.open("d", LayerKind::Modal, None);
    assert!(is_focusable(&page, "d"));
    assert!(
        is_focusable(&page, "in"),
        "it escapes the inert box around it"
    );
    assert!(!is_focusable(&page, "a"));
    assert_eq!(page.order(false), "in");
    let inert = QualName::new(None, Namespace::from(""), LocalName::from("inert"));
    page.0.set_attribute(dialog, inert, "");
    assert!(!is_focusable(&page, "in"));
    let page = Page::new(
        "<dialog id=d open></dialog><dialog id=e open contenteditable></dialog>
         <dialog id=t open tabindex=0></dialog><dialog id=m open tabindex=-1></dialog>",
    );
    assert_eq!(page.order(false), "e t");
}

#[test]
fn what_opens_chooses_its_focus() {
    let shadow =
        "<template shadowrootmode=open shadowrootdelegatesfocus><button id=x></button></template>";
    let mut page = Page::new(&format!(
        "<dialog id=d open><button id=in></button></dialog>
         <dialog id=w open autofocus><button></button></dialog>
         <div id=p popover><button></button><button id=wants autofocus></button></div>
         <div id=q popover><button></button></div>
         <div id=s popover autofocus>{shadow}</div><div id=t popover>{shadow}</div>"
    ));
    for id in ["p", "q", "s", "t"] {
        page.open(id, LayerKind::Popover, None);
    }
    let scope = FocusScope::new(&page.0, page.0.document());
    let opened = |id: &str, asked_only: bool| {
        let node = scope.opened(page.by_id(id), asked_only)?;
        Some(scope.attr(node, "id").unwrap_or("?"))
    };
    assert_eq!(opened("d", false), Some("in"));
    assert_eq!(opened("w", false), Some("w"));
    assert_eq!(opened("p", true), Some("wants"));
    assert_eq!(opened("q", true), None);
    assert_eq!(opened("s", true), Some("x"));
    assert_eq!(opened("t", true), None);
}
