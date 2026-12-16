// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! HTML activation. One token per dispatch, never a pending action on a
//! document: a listener may synchronously click a different radio or move it.
use super::{NodeId, ScriptedDom, collect_descendants};
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, QualName};

#[derive(Clone, Copy)]
pub enum Activation {
    Checkbox { checked: bool, indeterminate: bool },
    Radio { prior: Option<NodeId> },
    Other,
}

pub enum Effect {
    None,
    InputChange,
    Submit,
    Reset,
    Forward(NodeId),
    Toggle(NodeId, bool),
    Navigate(String, Option<String>),
}

impl ScriptedDom {
    pub fn input_indeterminate(&self, id: NodeId) -> bool {
        self.node(id).indeterminate
    }

    pub fn set_input_indeterminate(&mut self, id: NodeId, value: bool) {
        if self.is_html_input(id) && self.node(id).indeterminate != value {
            self.node_mut(id).indeterminate = value;
            self.mutations
                .push(crate::DomMutation::FormControlStateChanged { node: id });
        }
    }

    fn same_radio_group(&self, a: NodeId, b: NodeId) -> bool {
        self.is_live(b)
            && self.is_html_input(b)
            && self.input_type(b) == "radio"
            && (a == b
                || (self
                    .input_attribute(a, "name")
                    .is_some_and(|s| !s.is_empty())
                    && self.input_attribute(a, "name") == self.input_attribute(b, "name")
                    && self.form_control_tree_root(a) == self.form_control_tree_root(b)
                    && self.form_control_form_owner(a) == self.form_control_form_owner(b)))
    }

    fn summary_owner(&self, id: NodeId) -> Option<NodeId> {
        let parent = self.parent(id)?;
        (self.html_name(parent) == Some("details")
            && self
                .dom_children(parent)
                .find(|&n| self.html_name(n) == Some("summary"))
                == Some(id))
        .then_some(parent)
    }

    pub fn is_labelable(&self, id: NodeId) -> bool {
        match self.html_name(id) {
            Some("input") => self.input_type(id) != "hidden",
            Some("button" | "meter" | "output" | "progress" | "select" | "textarea") => true,
            _ => false,
        }
    }

    pub fn label_control(&self, label: NodeId) -> Option<NodeId> {
        let mut nodes = Vec::new();
        if let Some(name) = self.input_attribute(label, "for") {
            if name.is_empty() {
                return None;
            }
            collect_descendants(self, self.form_control_tree_root(label), &mut nodes);
            nodes
                .into_iter()
                .find(|&n| self.input_attribute(n, "id") == Some(name))
                .filter(|&n| self.is_labelable(n))
        } else {
            collect_descendants(self, label, &mut nodes);
            nodes.into_iter().find(|&n| self.is_labelable(n))
        }
    }

    /// Reverse association in tree order. Resolve duplicate IDs once, not by
    /// walking the entire tree afresh for each explicit label.
    pub fn control_labels(&self, id: NodeId) -> Vec<NodeId> {
        if !self.is_labelable(id) {
            return Vec::new();
        }
        let root = self.form_control_tree_root(id);
        let mut nodes = Vec::new();
        collect_descendants(self, root, &mut nodes);
        let explicit = self.input_attribute(id, "id").filter(|name| {
            !name.is_empty()
                && nodes
                    .iter()
                    .find(|&&n| self.input_attribute(n, "id") == Some(*name))
                    == Some(&id)
        });
        nodes
            .into_iter()
            .filter(|&node| {
                self.html_name(node) == Some("label")
                    && match self.input_attribute(node, "for") {
                        Some(name) => explicit == Some(name),
                        None => self.label_control(node) == Some(id),
                    }
            })
            .collect()
    }

    fn interactive_between(&self, parent: NodeId, mut child: NodeId) -> bool {
        while child != parent && self.is_live(child) {
            let interactive = match self.html_name(child) {
                Some("input") => self.input_type(child) != "hidden",
                Some(
                    "button" | "select" | "textarea" | "label" | "details" | "embed" | "iframe",
                ) => true,
                Some("a") => self.input_attribute(child, "href").is_some(),
                Some("audio" | "video") => self.input_attribute(child, "controls").is_some(),
                Some("img") => self.input_attribute(child, "usemap").is_some(),
                _ => false,
            };
            if interactive {
                return true;
            }
            let Some(next) = self.parent(child) else {
                break;
            };
            child = next;
        }
        false
    }

    /// HTML keyboard defaults are for host input, not dispatchEvent(KeyboardEvent).
    pub fn activation_keys(&self, id: NodeId) -> (bool, bool) {
        match self.html_name(id) {
            Some("input") => match self.input_type(id).as_str() {
                "checkbox" | "radio" => (false, true),
                "submit" | "reset" | "button" | "image" | "file" => (true, true),
                _ => (false, false),
            },
            Some("button") => (true, true),
            Some("summary") if self.summary_owner(id).is_some() => (true, true),
            Some("a" | "area") => (self.input_attribute(id, "href").is_some(), false),
            _ => (false, false),
        }
    }

    /// Invoked on the first activation target on the event path, before capture.
    pub fn begin_activation(&mut self, id: NodeId) -> Option<Activation> {
        match self.html_name(id)? {
            "input" if self.input_type(id) == "hidden" => return None,
            "input" if !self.is_disabled(id) => match self.input_type(id).as_str() {
                "checkbox" => {
                    let checked = self.form_control_state(id)?.checked;
                    let indeterminate = self.input_indeterminate(id);
                    self.set_form_control_checked(id, !checked);
                    self.set_input_indeterminate(id, false);
                    return Some(Activation::Checkbox {
                        checked,
                        indeterminate,
                    });
                },
                "radio" => {
                    let prior = self
                        .checked_radios
                        .iter()
                        .copied()
                        .find(|&n| self.same_radio_group(id, n));
                    self.set_form_control_checked(id, true);
                    return Some(Activation::Radio { prior });
                },
                _ => {},
            },
            "input" | "button" | "label" | "select" | "textarea" => {},
            "summary" if self.summary_owner(id).is_some() => {},
            "a" | "area" if self.input_attribute(id, "href").is_some() => {},
            _ => return None,
        }
        Some(Activation::Other)
    }

    /// Resolve live type, disabled state, owner, link and label *after* listeners.
    pub fn finish_activation(
        &mut self,
        id: NodeId,
        origin: NodeId,
        token: Activation,
        canceled: bool,
    ) -> Effect {
        if canceled {
            match token {
                Activation::Checkbox {
                    checked,
                    indeterminate,
                } => {
                    self.set_form_control_checked(id, checked);
                    self.set_input_indeterminate(id, indeterminate);
                },
                Activation::Radio { prior } => {
                    if let Some(peer) = prior.filter(|&n| self.same_radio_group(id, n)) {
                        self.set_form_control_checked(peer, true);
                    } else {
                        self.set_form_control_checked(id, false);
                    }
                },
                Activation::Other => {},
            }
            return Effect::None;
        }
        if self.form_control_is_disabled(id) == Some(true) {
            return Effect::None;
        }
        if self.is_form_submit_button(id) {
            return Effect::Submit;
        }
        match self.html_name(id) {
            Some("input") => match self.input_type(id).as_str() {
                "checkbox" if self.is_connected_through_shadow_hosts(id) => Effect::InputChange,
                "radio"
                    if self.is_connected_through_shadow_hosts(id)
                        && matches!(token, Activation::Radio { prior } if prior != Some(id)) =>
                {
                    Effect::InputChange
                },
                "reset" => Effect::Reset,
                _ => Effect::None,
            },
            Some("button")
                if self
                    .input_attribute(id, "type")
                    .is_some_and(|s| s.eq_ignore_ascii_case("reset")) =>
            {
                Effect::Reset
            },
            Some("label") if !self.interactive_between(id, origin) => self
                .label_control(id)
                .filter(|&n| n != origin && self.form_control_is_disabled(n) != Some(true))
                .map_or(Effect::None, Effect::Forward),
            Some("summary") if !self.interactive_between(id, origin) => {
                let Some(details) = self.summary_owner(id) else {
                    return Effect::None;
                };
                let open = self.input_attribute(details, "open").is_none();
                let name = QualName::new(None, markup5ever::ns!(), LocalName::from("open"));
                if open {
                    self.set_attribute(details, name, "");
                } else {
                    self.remove_attribute(details, name);
                }
                Effect::Toggle(details, open)
            },
            Some("a" | "area") => self
                .input_attribute(id, "href")
                .map_or(Effect::None, |url| {
                    Effect::Navigate(
                        url.to_owned(),
                        self.input_attribute(id, "target").map(str::to_owned),
                    )
                }),
            _ => Effect::None,
        }
    }
}
