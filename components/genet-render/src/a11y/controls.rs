//! What HTML's own form controls say about themselves.
use layout_dom_api::LayoutDom;

use super::attributes::{attr, html_tag};

/// The kinds of `input` that hold no text to read out. Every other kind is a line of text.
const OTHER: &[&str] = &[
    "button",
    "checkbox",
    "color",
    "date",
    "datetime-local",
    "file",
    "hidden",
    "image",
    "month",
    "number",
    "password",
    "radio",
    "range",
    "reset",
    "submit",
    "time",
    "week",
];

pub(super) fn text_control_value<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<String> {
    let state = || dom.form_control_state(node).map(|state| state.value);
    match html_tag(dom, node)? {
        "textarea" => Some(state().unwrap_or_else(|| descendant_text(dom, node))),
        "input" => {
            let kind = attr(dom, node, "type").unwrap_or("text");
            if OTHER.iter().any(|other| kind.eq_ignore_ascii_case(other)) {
                return None;
            }
            Some(state().unwrap_or_else(|| {
                attr(dom, node, "value").map_or_else(|| descendant_text(dom, node), str::to_owned)
            }))
        },
        _ => None,
    }
}

pub(super) fn native_checked<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<bool> {
    if !html_tag(dom, node)?.eq_ignore_ascii_case("input") {
        return None;
    }
    let kind = attr(dom, node, "type")?;
    ["checkbox", "radio"]
        .iter()
        .any(|known| kind.eq_ignore_ascii_case(known))
        .then(|| {
            dom.form_control_state(node).map_or_else(
                || attr(dom, node, "checked").is_some(),
                |state| state.checked,
            )
        })
}

pub(super) fn descendant_text<D: LayoutDom>(dom: &D, node: D::NodeId) -> String {
    dom.dom_children(node)
        .map(|child| {
            if dom.kind(child).is_text() {
                dom.text(child).unwrap_or("").to_owned()
            } else {
                descendant_text(dom, child)
            }
        })
        .collect()
}

pub(super) fn is_native_control<D: LayoutDom>(dom: &D, node: D::NodeId) -> bool {
    match dom.element_name(node).map(|name| name.local.as_str()) {
        Some("button" | "input" | "select" | "textarea") => true,
        Some("a") => attr(dom, node, "href").is_some(),
        _ => false,
    }
}
