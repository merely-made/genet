//! What selectors ask about elements, on a page without scripts and on one with them.

use genet_livery::{InteractionStates, SelectorTree};
use genet_scripted_dom::ScriptedDom;
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use livery::selector::SelectorList;

const FORM: &str = r#"<!DOCTYPE html><html lang="en"><body>
<form>
  <fieldset id="closed" disabled>
    <legend><input id="in-legend"></legend>
    <legend><input id="in-second-legend"></legend>
    <input id="inside">
  </fieldset>
  <input id="box" type="checkbox" checked><input id="box-off" type="checkbox">
  <input id="radio" type="radio" name="r">
  <input id="name" required placeholder="Name">
  <input id="filled" value="x" placeholder="Name">
  <input id="fixed" readonly>
  <textarea id="note"></textarea>
  <select id="pick"><optgroup id="group" disabled><option id="one">1</option></optgroup>
    <option id="two" selected>2</option></select>
  <button id="send">Send</button><button id="send-too">Send</button>
  <progress id="working"></progress><progress id="half" value="0.5"></progress>
</form></body></html>"#;

const PAGE: &str = r##"<!DOCTYPE html><html lang="en"><body>
<a id="link" href="/x">x</a><a id="name">x</a>
<svg id="drawing"><a id="drawn" href="#x"></a></svg>
<details id="shown" open></details><details id="hidden"></details>
<x-card id="card"></x-card>
<h2 id="title">x</h2><div headingoffset="2"><h3 id="deep">x</h3></div>
<p id="french" lang="fr-CA"><span id="nested">x</span></p><p id="unknown" lang="">x</p>
<div id="right" dir="rtl"><i id="in-right">x</i><b id="back" dir="ltr">x</b></div>
<div id="found" dir="auto">123 א a</div>
<div id="text" contenteditable></div>
</body></html>"##;

fn ids<D: LayoutDom>(dom: &D, selector: &str) -> Vec<String>
where
    D::NodeId: Copy + Eq + std::hash::Hash,
{
    let list = SelectorList::parse(selector).unwrap_or_else(|error| panic!("{selector}: {error}"));
    let states = InteractionStates::default();
    let tree = SelectorTree::new(dom, &states);
    let mut found = Vec::new();
    let mut waiting = vec![dom.document()];
    while let Some(id) = waiting.pop() {
        let name = dom.attribute(id, &Namespace::from(""), &LocalName::from("id"));
        if let (Some(element), Some(name)) = (tree.element(id), name)
            && list.matching_specificity(&element).is_some()
        {
            found.push(name.to_owned());
        }
        let from = waiting.len();
        waiting.extend(dom.dom_children(id));
        waiting[from..].reverse();
    }
    found
}

fn check(markup: &str, cases: &[(&str, &[&str])]) {
    let still = StaticDocument::parse(markup);
    let scripted = ScriptedDom::from_serialized_document(markup);
    for (selector, expected) in cases {
        assert_eq!(
            ids(&still, selector),
            *expected,
            "{selector}, without scripts"
        );
        assert_eq!(
            ids(&scripted, selector),
            *expected,
            "{selector}, with scripts"
        );
    }
}

#[test]
fn a_selector_asks_about_a_form() {
    check(
        FORM,
        &[
            (
                ":disabled",
                &["closed", "in-second-legend", "inside", "group", "one"],
            ),
            (
                "input:enabled",
                &[
                    "in-legend",
                    "box",
                    "box-off",
                    "radio",
                    "name",
                    "filled",
                    "fixed",
                ],
            ),
            (":checked", &["box", "two"]),
            (":indeterminate", &["radio", "working"]),
            (":default", &["box", "two", "send"]),
            (":required", &["name"]),
            (":optional:not(input)", &["note", "pick"]),
            (":placeholder-shown", &["name"]),
            (":read-write", &["in-legend", "name", "filled", "note"]),
            ("textarea:read-only, #fixed:read-only", &["fixed"]),
            (":user-invalid, :user-valid, :autofill", &[]),
        ],
    );
}

#[test]
fn a_selector_asks_about_a_page() {
    check(
        PAGE,
        &[
            (":link", &["link", "drawn"]),
            (":any-link", &["link", "drawn"]),
            (":visited, :modal, :popover-open, :fullscreen", &[]),
            (":open", &["shown"]),
            ("body :not(:defined)", &["card"]),
            (":heading", &["title", "deep"]),
            (":heading(2, 7)", &["title"]),
            (":heading(5)", &["deep"]),
            (":lang(fr)", &["french", "nested"]),
            (":lang('*-CA')", &["french", "nested"]),
            ("p:lang('')", &["unknown"]),
            ("p:lang(en)", &[]),
            (":dir(rtl):not([dir=auto])", &["right", "in-right"]),
            ("b:dir(ltr)", &["back"]),
            ("b:dir(sideways)", &[]),
            (":read-write", &["text"]),
            (":state(ready), ::marker", &[]),
        ],
    );
}

#[test]
fn what_only_a_document_with_form_state_knows() {
    let known = |markup: &str, selector: &str| {
        let still = StaticDocument::parse(markup);
        let scripted = ScriptedDom::from_serialized_document(markup);
        (ids(&still, selector).len(), ids(&scripted, selector))
    };
    assert_eq!(known(FORM, "input:invalid"), (0, vec!["name".to_owned()]));
    assert_eq!(
        known(PAGE, "div:dir(rtl)[dir=auto]"),
        (0, vec!["found".to_owned()])
    );
}

#[test]
fn a_selector_that_asks_wrongly_is_invalid() {
    for selector in [
        ":lang()",
        ":lang(1)",
        ":lang(fr, )",
        ":dir()",
        ":dir(ltr rtl)",
        ":heading()",
        ":heading(x)",
        ":heading(1.5)",
        ":state()",
        ":disabled()",
        ":link(a)",
        ":playing-somewhere",
    ] {
        assert!(SelectorList::parse(selector).is_err(), "{selector}");
    }
}
