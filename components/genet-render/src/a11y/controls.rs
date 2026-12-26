//! What HTML's own form controls say about themselves.
use document_session_api::DocumentA11yToggled as Toggled;
use layout_dom_api::{FormControl, LayoutDom, flat_parent};

use super::attributes::{attr, html_tag, number, tag};
use super::html::is_first_in;

/// The drop-down around an option or a group of them. It shows only its choice, so what is in it
/// has no box.
pub(super) fn drop_down_around<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<D::NodeId> {
    if !matches!(html_tag(dom, node), Some("option" | "optgroup")) {
        return None;
    }
    let around = std::iter::successors(flat_parent(dom, node), |node| flat_parent(dom, *node));
    let mut selects = around.filter(|node| html_tag(dom, *node) == Some("select"));
    let is_drop_down = |node| matches!(FormControl::of(dom, node), Some(FormControl::DropDown));
    selects.next().filter(|select| is_drop_down(*select))
}

/// The kinds of `input`. Any other is a line of text.
const KINDS: &[&str] = &[
    "button",
    "checkbox",
    "color",
    "date",
    "datetime-local",
    "email",
    "file",
    "hidden",
    "image",
    "month",
    "number",
    "password",
    "radio",
    "range",
    "reset",
    "search",
    "submit",
    "tel",
    "text",
    "time",
    "url",
    "week",
];

/// What kind of `input` a node is.
pub(super) fn input_kind<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<&'static str> {
    if tag(dom, node) != Some("input") {
        return None;
    }
    let said = attr(dom, node, "type").unwrap_or_default();
    let mut kinds = KINDS.iter().copied();
    kinds
        .find(|kind| said.eq_ignore_ascii_case(kind))
        .or(Some("text"))
}

fn html_input_kind<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<&'static str> {
    html_tag(dom, node).and_then(|_| input_kind(dom, node))
}

fn written<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<String> {
    let state = dom.form_control_state(node).map(|state| state.value);
    state.or_else(|| attr(dom, node, "value").map(str::to_owned))
}

/// The text of a field that people write text into.
pub(super) fn text_control_value<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<String> {
    if html_tag(dom, node) == Some("textarea") {
        let state = dom.form_control_state(node).map(|state| state.value);
        return Some(state.unwrap_or_else(|| descendant_text(dom, node)));
    }
    match html_input_kind(dom, node)? {
        "email" | "search" | "tel" | "text" | "url" => {
            Some(written(dom, node).unwrap_or_else(|| descendant_text(dom, node)))
        },
        _ => None,
    }
}

/// What is set in a field for a day, a time or a colour.
pub(super) fn picked_value<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<String> {
    match html_input_kind(dom, node)? {
        "color" | "date" | "datetime-local" | "month" | "time" | "week" => written(dom, node),
        _ => None,
    }
}

pub(super) fn native_checked<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<Toggled> {
    let kind = html_input_kind(dom, node).filter(|kind| matches!(*kind, "checkbox" | "radio"))?;
    if kind == "checkbox" && dom.form_control_indeterminate(node) {
        return Some(Toggled::Mixed);
    }
    let on = dom.form_control_state(node).map_or_else(
        || attr(dom, node, "checked").is_some(),
        |state| state.checked,
    );
    Some(if on { Toggled::On } else { Toggled::Off })
}

pub(super) fn native_selected<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<bool> {
    (tag(dom, node) == Some("option")).then(|| {
        dom.option_selected_state(node).map_or_else(
            || attr(dom, node, "selected").is_some(),
            |state| state.selected,
        )
    })
}

/// Whether what a control holds isn't admitted, and whoever filled it in can know.
pub(super) fn is_refused<D: LayoutDom>(dom: &D, node: D::NodeId) -> bool {
    dom.form_control_validity(node).is_some_and(|validity| {
        validity.will_validate && validity.user_validity && !validity.flags.valid()
    })
}

/// A number in its range.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Numbers {
    pub(super) now: Option<f64>,
    pub(super) least: Option<f64>,
    pub(super) most: Option<f64>,
    pub(super) step: Option<f64>,
}

pub(super) fn native_numbers<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<Numbers> {
    let said = |name| attr(dom, node, name).and_then(number);
    let between = |now: Option<f64>, least: f64, most: f64| {
        let most = most.max(least);
        Numbers {
            now: now.map(|now| now.clamp(least, most)),
            least: Some(least),
            most: Some(most),
            step: None,
        }
    };
    let step = || match attr(dom, node, "step") {
        Some(step) if step.trim().eq_ignore_ascii_case("any") => None,
        step => step
            .and_then(number)
            .filter(|step| *step > 0.0)
            .or(Some(1.0)),
    };
    Some(match html_tag(dom, node)? {
        "input" => match input_kind(dom, node)? {
            "number" => Numbers {
                now: written(dom, node).as_deref().and_then(number),
                least: said("min"),
                most: said("max"),
                step: step(),
            },
            "range" => {
                let least = said("min").unwrap_or(0.0);
                let most = said("max").unwrap_or(100.0).max(least);
                let now = written(dom, node).as_deref().and_then(number);
                let now = now.unwrap_or(least + (most - least) / 2.0);
                Numbers {
                    step: step(),
                    ..between(Some(now), least, most)
                }
            },
            _ => return None,
        },
        "meter" => between(
            said("value").or(Some(0.0)),
            said("min").unwrap_or(0.0),
            said("max").unwrap_or(1.0),
        ),
        "progress" => between(
            attr(dom, node, "value").map(|value| number(value).unwrap_or(0.0)),
            0.0,
            said("max").filter(|most| *most > 0.0).unwrap_or(1.0),
        ),
        _ => return None,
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
    match tag(dom, node) {
        Some("button" | "input" | "select" | "textarea") => true,
        Some("a" | "area") => attr(dom, node, "href").is_some(),
        Some("summary") => is_first_in(dom, node, "details"),
        _ => false,
    }
}

/// Whether people write into an element that isn't a field.
pub(super) fn is_written_into<D: LayoutDom>(dom: &D, node: D::NodeId) -> bool {
    attr(dom, node, "contenteditable").is_some_and(|said| {
        let said = said.trim();
        ["", "true", "plaintext-only"]
            .iter()
            .any(|on| said.eq_ignore_ascii_case(on))
    })
}

/// Whether HTML lets an element have the focus.
pub(super) fn is_focusable<D: LayoutDom>(dom: &D, node: D::NodeId) -> bool {
    is_native_control(dom, node) || is_written_into(dom, node) || has_tabindex(dom, node)
}

pub(super) fn has_tabindex<D: LayoutDom>(dom: &D, node: D::NodeId) -> bool {
    attr(dom, node, "tabindex").is_some_and(|said| said.trim().parse::<i64>().is_ok())
}
