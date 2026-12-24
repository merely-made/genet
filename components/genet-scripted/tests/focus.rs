#![cfg(feature = "livery")]
//! Where the focus is in a page with scripts, for its styles, its scripts and its scroll position.

use genet_scripted::LiveryScriptedDocument;
use genet_scripted_dom::NodeId;
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use script_engine_api::ScriptEngine;

const PAGE: &str = r#"<!doctype html><style>
    body { margin: 0; }
    p, button, input, #area { display: block; width: 80px; height: 20px; margin: 0; border: 0; padding: 0; opacity: 1; }
    :focus-visible { opacity: 0.5; }
    #area { overflow: auto; }
    .gap { height: 900px; }
</style><p id=text>text</p><button id=button><b id=label>one</b></button><input id=field>
<div id=area><div class=gap></div><button id=held>two</button></div>
<div class=gap></div><button id=far>three</button>"#;

struct Page<E: ScriptEngine>(LiveryScriptedDocument<E>);

impl<E: ScriptEngine> Page<E> {
    fn new() -> Self {
        let mut document = LiveryScriptedDocument::<E>::parse(PAGE).unwrap();
        document.frame(200, 100);
        document
            .evaluate("for (const e of document.querySelectorAll('[id]')) globalThis[e.id] = e;")
            .unwrap();
        Self(document)
    }

    fn node(&self, id: &str) -> NodeId {
        fn find(dom: &genet_scripted_dom::ScriptedDom, node: NodeId, id: &str) -> Option<NodeId> {
            let name = (Namespace::default(), LocalName::from("id"));
            if dom.attribute(node, &name.0, &name.1).as_deref() == Some(id) {
                return Some(node);
            }
            dom.dom_children(node)
                .find_map(|child| find(dom, child, id))
        }
        self.0
            .with_dom(|dom| find(dom, dom.document(), id))
            .expect("a named element")
    }

    fn press(&mut self, id: &str) -> String {
        self.0.focus_host_node(self.node(id));
        self.focus()
    }

    fn tab(&mut self, backward: bool) -> String {
        self.0.move_host_focus(backward);
        self.focus()
    }

    fn run(&mut self, script: &str) -> String {
        self.0.evaluate(script).unwrap();
        self.focus()
    }

    /// The active element and then, where they are, that selectors and styles show its focus.
    fn focus(&mut self) -> String {
        self.0
            .evaluate_to_string(
                "[document.activeElement.id || 'body',
                  document.querySelector(':focus-visible') && 'asked',
                  getComputedStyle(document.activeElement).opacity == 0.5 && 'styled',
                 ].filter(Boolean).join(' ')",
            )
            .unwrap()
    }

    fn scrolled(&mut self) -> (f32, String) {
        self.0.frame(200, 100);
        let area = self
            .0
            .evaluate_to_string("String(Math.round(area.scrollTop))");
        (self.0.scroll().1, area.unwrap())
    }
}

fn shows<E: ScriptEngine>() {
    let mut page = Page::<E>::new();
    assert_eq!(page.focus(), "body");
    assert_eq!(
        page.press("label"),
        "button",
        "a press on what a button holds"
    );
    assert_eq!(page.tab(false), "field asked styled");
    assert_eq!(page.tab(true), "button asked styled");
    assert_eq!(
        page.press("field"),
        "field asked styled",
        "a text field, always"
    );
    assert_eq!(page.press("button"), "button");
    assert_eq!(page.press("text"), "body", "a paragraph can't have it");
}

fn scripts<E: ScriptEngine>() {
    let mut page = Page::<E>::new();
    assert_eq!(page.run("button.focus()"), "button asked styled");
    page.press("button");
    page.press("field");
    page.press("button");
    assert_eq!(page.run("far.focus()"), "far", "as before it moved");
    assert_eq!(
        page.run("button.focus({ focusVisible: true })"),
        "button asked styled"
    );
    assert_eq!(page.run("field.focus({ focusVisible: false })"), "field");
    page.press("text");
    assert_eq!(
        page.run("button.focus()"),
        "button asked styled",
        "nothing was pressed that has it"
    );
    assert_eq!(page.run("button.blur()"), "body");
    assert_eq!(
        page.0
            .evaluate_to_string("document.querySelector(':FOCUS') === null")
            .unwrap(),
        "true"
    );
}

fn scrolls<E: ScriptEngine>() {
    let mut page = Page::<E>::new();
    page.run("far.focus({ preventScroll: true })");
    assert_eq!(page.scrolled().0, 0.0);
    page.run("far.focus()");
    let (bottom, _) = page.scrolled();
    assert!(
        bottom > 800.0,
        "also when it has the focus already: {bottom}"
    );
    assert_eq!(
        page.0
            .evaluate_to_string("scrollTo(0, 0); far.focus(); String(scrollY)")
            .unwrap(),
        bottom.to_string(),
        "a script sees it at once"
    );
    page.run("held.focus({ preventScroll: true })");
    assert_eq!(page.scrolled(), (bottom, "0".into()));
    page.tab(true);
    page.tab(false);
    let (top, inside) = page.scrolled();
    assert!(top < 100.0, "Tab shows what it reaches: {top}");
    assert_eq!(inside, "900", "in what holds it too");
}

macro_rules! checks {
    ($engine:ty) => {
        #[test]
        fn styles_and_selectors_agree_on_when_it_shows() {
            super::shows::<$engine>();
        }
        #[test]
        fn a_script_carries_on_what_the_person_did() {
            super::scripts::<$engine>();
        }
        #[test]
        fn what_gets_it_scrolls_into_view() {
            super::scrolls::<$engine>();
        }
    };
}

mod bole {
    checks!(script_engine_boa::BoaEngine);
}

#[cfg(genet_vano)]
mod vano {
    checks!(script_engine_nova::NovaEngine);
}
