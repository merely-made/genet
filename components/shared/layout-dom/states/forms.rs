use super::{ancestors, attribute, descendants, has, html_name};
use crate::LayoutDom;

const INPUT_TYPES: [&str; 22] = [
    "text",
    "search",
    "tel",
    "url",
    "email",
    "password",
    "number",
    "date",
    "month",
    "week",
    "time",
    "datetime-local",
    "checkbox",
    "radio",
    "file",
    "hidden",
    "range",
    "color",
    "submit",
    "image",
    "reset",
    "button",
];
const WITH_PLACEHOLDER: usize = 7;
const TYPED_INTO: usize = 12;
const CAN_BE_REQUIRED: usize = 15;

pub(super) struct Validity {
    pub(super) valid: bool,
    pub(super) by_user: bool,
}

pub(super) struct InputType(usize);

impl InputType {
    pub(super) fn of<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> Self {
        let written = attribute(dom, id, "type").unwrap_or_default();
        let known = |name: &&str| name.eq_ignore_ascii_case(written);
        Self(INPUT_TYPES.iter().position(known).unwrap_or(0))
    }

    pub(super) fn name(&self) -> &'static str {
        INPUT_TYPES[self.0]
    }
}

/// The control that `label` names, when it is a label that names one.
pub(crate) fn labeled_control<D: LayoutDom + ?Sized>(
    dom: &D,
    label: D::NodeId,
) -> Option<D::NodeId> {
    if html_name(dom, label) != Some("label") {
        return None;
    }
    let Some(name) = attribute(dom, label, "for") else {
        return descendants(dom, label).find(|&id| is_labelable(dom, id));
    };
    let root = std::iter::once(label).chain(ancestors(dom, label)).last()?;
    descendants(dom, root)
        .find(|&id| attribute(dom, id, "id") == Some(name))
        .filter(|&id| !name.is_empty() && is_labelable(dom, id))
}

fn is_labelable<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> bool {
    match html_name(dom, id) {
        Some("input") => InputType::of(dom, id).name() != "hidden",
        Some("button" | "meter" | "output" | "progress" | "select" | "textarea") => true,
        Some(name) => is_own_control(dom, id, name),
        None => false,
    }
}

fn is_own_control<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId, name: &str) -> bool {
    name.contains('-') && dom.form_control_validity(id).is_some()
}

pub(super) fn is_disabled<D: LayoutDom + ?Sized>(
    dom: &D,
    id: D::NodeId,
    name: &str,
) -> Option<bool> {
    let own = has(dom, id, "disabled");
    match name {
        "button" | "input" | "select" | "textarea" | "fieldset" => {
            Some(own || is_in_disabled_fieldset(dom, id))
        },
        "option" => Some(!can_be_chosen(dom, id) || is_in_disabled_select(dom, id)),
        "optgroup" => Some(own || is_in_disabled_select(dom, id)),
        _ => is_own_control(dom, id, name).then(|| own || is_in_disabled_fieldset(dom, id)),
    }
}

/// Whether a `select` that nobody touched may start with this option.
pub(super) fn can_be_chosen<D: LayoutDom + ?Sized>(dom: &D, option: D::NodeId) -> bool {
    !has(dom, option, "disabled") && !is_in_disabled_group(dom, option)
}

fn is_in_disabled_fieldset<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> bool {
    let mut inside = id;
    ancestors(dom, id).any(|ancestor| {
        let child = std::mem::replace(&mut inside, ancestor);
        html_name(dom, ancestor) == Some("fieldset")
            && has(dom, ancestor, "disabled")
            && first_legend(dom, ancestor) != Some(child)
    })
}

fn first_legend<D: LayoutDom + ?Sized>(dom: &D, fieldset: D::NodeId) -> Option<D::NodeId> {
    let mut children = dom.dom_children(fieldset);
    children.find(|&child| html_name(dom, child) == Some("legend"))
}

fn is_in_disabled_group<D: LayoutDom + ?Sized>(dom: &D, option: D::NodeId) -> bool {
    for ancestor in ancestors(dom, option) {
        match html_name(dom, ancestor) {
            Some("select" | "hr" | "datalist" | "option") => return false,
            Some("optgroup") => return has(dom, ancestor, "disabled"),
            _ => {},
        }
    }
    false
}

fn is_in_disabled_select<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> bool {
    for ancestor in ancestors(dom, id) {
        match html_name(dom, ancestor) {
            Some("select") => return is_disabled(dom, ancestor, "select") == Some(true),
            Some("hr" | "datalist" | "option") => return false,
            _ => {},
        }
    }
    false
}

pub(super) fn is_checked<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId, name: &str) -> bool {
    match name {
        "input" => {
            matches!(InputType::of(dom, id).name(), "checkbox" | "radio") && is_ticked(dom, id)
        },
        "option" => dom
            .option_selected_state(id)
            .map_or_else(|| has(dom, id, "selected"), |state| state.selected),
        _ => false,
    }
}

fn is_ticked<D: LayoutDom + ?Sized>(dom: &D, input: D::NodeId) -> bool {
    dom.form_control_state(input)
        .map_or_else(|| has(dom, input, "checked"), |state| state.checked)
}

pub(super) fn is_indeterminate<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId, name: &str) -> bool {
    match name {
        "progress" => !has(dom, id, "value"),
        "input" if InputType::of(dom, id).name() == "radio" => !is_group_ticked(dom, id),
        _ => false,
    }
}

fn is_group_ticked<D: LayoutDom + ?Sized>(dom: &D, radio: D::NodeId) -> bool {
    if is_ticked(dom, radio) {
        return true;
    }
    let group = attribute(dom, radio, "name").filter(|group| !group.is_empty());
    let Some(group) = group else {
        return false;
    };
    let form = form_owner(dom, radio);
    descendants(dom, dom.node_tree_root(radio)).any(|id| {
        html_name(dom, id) == Some("input")
            && attribute(dom, id, "name") == Some(group)
            && InputType::of(dom, id).name() == "radio"
            && is_ticked(dom, id)
            && form_owner(dom, id) == form
    })
}

pub(super) fn is_default<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId, name: &str) -> bool {
    match name {
        "option" => has(dom, id, "selected"),
        "input" if matches!(InputType::of(dom, id).name(), "checkbox" | "radio") => {
            has(dom, id, "checked")
        },
        "input" | "button" if submits(dom, id) => form_owner(dom, id).is_some_and(|form| {
            let first = descendants(dom, dom.node_tree_root(form))
                .find(|&button| submits(dom, button) && form_owner(dom, button) == Some(form));
            first == Some(id)
        }),
        _ => false,
    }
}

fn submits<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> bool {
    match html_name(dom, id) {
        Some("input") => matches!(InputType::of(dom, id).name(), "submit" | "image"),
        Some("button") => {
            let written = attribute(dom, id, "type").unwrap_or_default();
            let is = |name: &str| written.eq_ignore_ascii_case(name);
            is("submit")
                || !is("button")
                    && !is("reset")
                    && !has(dom, id, "command")
                    && !has(dom, id, "commandfor")
                    && dom.parent(id).and_then(|parent| html_name(dom, parent)) != Some("select")
        },
        _ => false,
    }
}

pub(super) fn is_required<D: LayoutDom + ?Sized>(
    dom: &D,
    id: D::NodeId,
    name: &str,
) -> Option<bool> {
    match name {
        "select" | "textarea" => Some(has(dom, id, "required")),
        "input" => {
            let applies = InputType::of(dom, id).0 < CAN_BE_REQUIRED;
            Some(applies && has(dom, id, "required"))
        },
        _ => None,
    }
}

pub(super) fn is_alterable<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId, name: &str) -> bool {
    let field = match name {
        "input" => InputType::of(dom, id).0 < TYPED_INTO,
        "textarea" => true,
        _ => return is_editable(dom, id),
    };
    field && !has(dom, id, "readonly") && is_disabled(dom, id, name) == Some(false)
}

fn is_editable<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> bool {
    let mut from = std::iter::once(id).chain(ancestors(dom, id));
    from.find_map(|at| {
        html_name(dom, at)?;
        let written = attribute(dom, at, "contenteditable")?;
        let is = |value: &str| written.eq_ignore_ascii_case(value);
        match () {
            () if written.is_empty() || is("true") || is("plaintext-only") => Some(true),
            () if is("false") => Some(false),
            () => None,
        }
    })
    .unwrap_or(false)
}

pub(super) fn shows_placeholder<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId, name: &str) -> bool {
    let text_field = match name {
        "input" => InputType::of(dom, id).0 < WITH_PLACEHOLDER,
        "textarea" => true,
        _ => return false,
    };
    text_field
        && has(dom, id, "placeholder")
        && match dom.form_control_editing_value(id) {
            Some(editing) => editing.value.is_empty(),
            None if name == "input" => attribute(dom, id, "value").is_none_or(str::is_empty),
            None => dom.child_text_content(id).is_empty(),
        }
}

pub(super) fn validity<D: LayoutDom + ?Sized>(
    dom: &D,
    id: D::NodeId,
    name: &str,
) -> Option<Validity> {
    if !matches!(name, "form" | "fieldset") {
        let status = dom.form_control_validity(id)?;
        return status.will_validate.then(|| Validity {
            valid: status.flags.valid(),
            by_user: status.user_validity && matches!(name, "input" | "textarea" | "select"),
        });
    }
    let form = name == "form";
    let root = if form { dom.node_tree_root(id) } else { id };
    let mut all_known = true;
    for control in descendants(dom, root) {
        let Some(name) = html_name(dom, control) else {
            continue;
        };
        let status = dom.form_control_validity(control);
        let is_control = matches!(
            name,
            "input" | "textarea" | "select" | "button" | "fieldset" | "object"
        );
        if !(status.is_some() || is_control) || form && form_owner(dom, control) != Some(id) {
            continue;
        }
        match status {
            Some(status) if status.will_validate && !status.flags.valid() => {
                return Some(Validity {
                    valid: false,
                    by_user: false,
                });
            },
            Some(_) => {},
            None => all_known = false,
        }
    }
    all_known.then_some(Validity {
        valid: true,
        by_user: false,
    })
}

fn form_owner<D: LayoutDom + ?Sized>(dom: &D, control: D::NodeId) -> Option<D::NodeId> {
    if let Some(form) = dom.form_control_form_owner(control) {
        return Some(form);
    }
    if let Some(wanted) = attribute(dom, control, "form") {
        let named = descendants(dom, dom.node_tree_root(control))
            .find(|&id| attribute(dom, id, "id") == Some(wanted));
        return named.filter(|&form| html_name(dom, form) == Some("form"));
    }
    ancestors(dom, control).find(|&ancestor| html_name(dom, ancestor) == Some("form"))
}
