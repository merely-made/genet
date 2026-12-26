use std::collections::{BTreeMap, BTreeSet, HashSet};

use layout_dom_api::{FormControlValidity, LayoutDom, LocalName, QualName, ValidityState};

use crate::{
    CustomElementState, FormEntry, FormEntryValue, NodeId, ReactionCandidate, ScriptedDom,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnValue {
    One(FormEntryValue),
    Entries(Vec<FormEntry>),
}

#[derive(Default)]
pub(crate) struct Internals {
    is_form_control: bool,
    value: Option<OwnValue>,
    flags: ValidityState,
    message: String,
    anchor: Option<NodeId>,
    states: BTreeSet<String>,
    defaults: BTreeMap<String, String>,
    links: BTreeMap<String, Vec<NodeId>>,
    default_links: BTreeMap<String, Vec<NodeId>>,
    form: Option<NodeId>,
    is_disabled: bool,
}

#[derive(Default)]
pub(crate) struct OwnControls {
    all: HashSet<NodeId>,
    naming_a_form: BTreeSet<NodeId>,
    moved: Vec<NodeId>,
    are_forms_renamed: bool,
}

impl OwnControls {
    pub(crate) fn is_settled(&self) -> bool {
        self.moved.is_empty() && !self.are_forms_renamed
    }

    pub(crate) fn forget(&mut self, id: NodeId) {
        if self.all.remove(&id) {
            self.naming_a_form.remove(&id);
        }
    }

    pub(crate) fn retain(&mut self, is_kept: impl Fn(NodeId) -> bool) {
        self.all.retain(|id| is_kept(*id));
        self.naming_a_form.retain(|id| is_kept(*id));
    }

    pub(crate) fn hand_over(&mut self, id: NodeId, to: &mut Self) {
        if self.all.remove(&id) {
            to.all.insert(id);
            if self.naming_a_form.remove(&id) {
                to.naming_a_form.insert(id);
            }
            to.moved.push(id);
        }
    }
}

impl ScriptedDom {
    fn internals(&self, id: NodeId) -> Option<&Internals> {
        self.nodes.get(&id.raw())?.internals.as_deref()
    }

    fn internals_mut(&mut self, id: NodeId) -> &mut Internals {
        self.node_mut(id).internals.get_or_insert_default()
    }

    fn named(&self, id: NodeId, attribute: &str) -> Option<&str> {
        self.attribute(id, &markup5ever::ns!(), &LocalName::from(attribute))
    }

    pub fn become_form_control(&mut self, id: NodeId) {
        self.internals_mut(id).is_form_control = true;
        self.own_controls.all.insert(id);
        if self.named(id, "form").is_some() {
            self.own_controls.naming_a_form.insert(id);
        }
    }

    pub fn is_own_control(&self, id: NodeId) -> bool {
        self.internals(id).is_some_and(|own| own.is_form_control)
            && self.custom_element_state(id) == CustomElementState::Custom
    }

    pub fn set_own_value(&mut self, id: NodeId, value: Option<OwnValue>) {
        self.internals_mut(id).value = value;
    }

    pub fn set_own_validity(&mut self, id: NodeId, flags: ValidityState, message: &str) {
        let own = self.internals_mut(id);
        let is_other = own.flags != flags;
        own.flags = flags;
        own.message = message.to_owned();
        if is_other {
            self.own_look_changed(id);
        }
    }

    pub fn set_own_validity_anchor(&mut self, id: NodeId, anchor: Option<NodeId>) {
        self.internals_mut(id).anchor = anchor;
    }

    pub fn own_validity_anchor(&self, id: NodeId) -> Option<NodeId> {
        self.internals(id)?
            .anchor
            .filter(|anchor| self.is_live(*anchor))
    }

    pub(super) fn own_validity(&self, id: NodeId) -> Option<FormControlValidity> {
        let own = self.internals(id).filter(|own| own.is_form_control)?;
        Some(FormControlValidity {
            flags: own.flags,
            will_validate: self.named(id, "readonly").is_none()
                && !self.is_disabled(id)
                && !self.has_datalist_ancestor(id),
            user_validity: false,
        })
    }

    pub(super) fn own_validation_message(&self, id: NodeId) -> Option<String> {
        let own = self.internals(id).filter(|own| own.is_form_control)?;
        Some(own.message.clone())
    }

    pub(super) fn own_entries(&self, id: NodeId) -> Vec<FormEntry> {
        let name = self.named(id, "name").unwrap_or("");
        match self.internals(id).and_then(|own| own.value.clone()) {
            Some(OwnValue::Entries(entries)) => entries,
            Some(OwnValue::One(value)) if !name.is_empty() => vec![FormEntry {
                name: name.to_owned(),
                value,
            }],
            _ => Vec::new(),
        }
    }

    pub fn set_own_state(&mut self, id: NodeId, name: &str, holds: bool) {
        let states = &mut self.internals_mut(id).states;
        let is_other = if holds {
            states.insert(name.to_owned())
        } else {
            states.remove(name)
        };
        if is_other {
            self.own_look_changed(id);
        }
    }

    pub fn has_own_state(&self, id: NodeId, name: &str) -> bool {
        self.internals(id)
            .is_some_and(|own| own.states.contains(name))
    }

    pub fn set_default_attribute(&mut self, id: NodeId, name: &str, value: Option<&str>) {
        let defaults = &mut self.internals_mut(id).defaults;
        let old = match value {
            Some(value) => defaults.insert(name.to_owned(), value.to_owned()),
            None => defaults.remove(name),
        };
        self.own_semantics_changed(id, name, old);
    }

    pub fn own_default_attribute(&self, id: NodeId, name: &str) -> Option<&str> {
        self.internals(id)?.defaults.get(name).map(String::as_str)
    }

    pub(super) fn own_default_attributes(&self, id: NodeId) -> Vec<(&str, &str)> {
        let defaults = self.internals(id).map(|own| &own.defaults);
        let pairs = defaults.into_iter().flatten();
        pairs
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect()
    }

    pub(super) fn says_more_than_its_attributes(&self, id: NodeId) -> bool {
        self.internals(id).is_some_and(|own| {
            !(own.defaults.is_empty() && own.links.is_empty() && own.default_links.is_empty())
        })
    }

    fn own_semantics_changed(&mut self, id: NodeId, name: &str, old_value: Option<String>) {
        self.mutations.push(crate::DomMutation::AttributeChanged {
            node: id,
            name: QualName::new(None, markup5ever::ns!(), LocalName::from(name)),
            old_value,
        });
    }

    pub fn link_elements(
        &mut self,
        id: NodeId,
        name: &str,
        is_default: bool,
        linked: Option<Vec<NodeId>>,
    ) {
        let own = self.internals_mut(id);
        let links = if is_default {
            &mut own.default_links
        } else {
            &mut own.links
        };
        match linked {
            Some(linked) => links.insert(name.to_owned(), linked),
            None => links.remove(name),
        };
        self.own_semantics_changed(id, name, None);
    }

    pub(super) fn linked_instead(&self, id: NodeId, name: &str) -> Option<Vec<NodeId>> {
        let own = self.internals(id)?;
        let linked = match own.links.get(name) {
            Some(linked) => linked,
            None if self.named(id, name).is_some() => return None,
            None => own.default_links.get(name)?,
        };
        Some(self.within_reach(id, linked))
    }

    pub fn default_links(&self, id: NodeId, name: &str) -> Option<Vec<NodeId>> {
        let linked = self.internals(id)?.default_links.get(name)?;
        Some(self.within_reach(id, linked))
    }

    pub fn own_links(&self, id: NodeId, name: &str) -> Option<Vec<NodeId>> {
        if let Some(linked) = self.internals(id).and_then(|own| own.links.get(name)) {
            return Some(self.within_reach(id, linked));
        }
        let said = self.named(id, name)?;
        let root = self.form_control_tree_root(id);
        let named = |name| self.element_by_id(root, name);
        Some(if name == "aria-activedescendant" {
            named(said).into_iter().collect()
        } else {
            said.split_ascii_whitespace().filter_map(named).collect()
        })
    }

    fn within_reach(&self, id: NodeId, linked: &[NodeId]) -> Vec<NodeId> {
        let above = |root: &NodeId| Some(self.form_control_tree_root(self.shadow_host_of(*root)?));
        let roots: Vec<_> =
            std::iter::successors(Some(self.form_control_tree_root(id)), above).collect();
        let is_near =
            |id: &&NodeId| self.is_live(**id) && roots.contains(&self.form_control_tree_root(**id));
        linked.iter().filter(is_near).copied().collect()
    }

    fn own_look_changed(&mut self, id: NodeId) {
        self.mutations
            .push(crate::DomMutation::FormControlInteractionStateChanged { node: id });
    }

    pub(super) fn nodes_arrived(&mut self, arrived: &[NodeId]) {
        self.settle_details(arrived);
        for &root in arrived {
            self.own_controls_moved(root);
        }
    }

    pub(super) fn own_controls_moved(&mut self, root: NodeId) {
        if self.own_controls.all.is_empty() {
            return;
        }
        self.own_controls.moved.push(root);
        if self.html_name(root) == Some("legend") {
            self.own_controls.moved.extend(self.parent(root));
        }
    }

    pub(super) fn own_control_attribute_changed(&mut self, element: NodeId, name: &str) {
        if name.starts_with("aria-")
            && let Some(own) = self.node_mut(element).internals.as_deref_mut()
        {
            own.links.remove(name);
        }
        if self.own_controls.all.is_empty() {
            return;
        }
        let is_own = self.own_controls.all.contains(&element);
        match name {
            "form" if is_own => {
                if self.named(element, "form").is_some() {
                    self.own_controls.naming_a_form.insert(element);
                } else {
                    self.own_controls.naming_a_form.remove(&element);
                }
                self.own_controls.moved.push(element);
            },
            "disabled" if is_own || self.html_name(element) == Some("fieldset") => {
                self.own_controls.moved.push(element);
            },
            "id" => {
                self.own_controls.are_forms_renamed |= !self.own_controls.naming_a_form.is_empty()
            },
            _ => {},
        }
    }

    pub(super) fn settle_own_controls(&mut self) {
        let moved = std::mem::take(&mut self.own_controls.moved);
        let mut are_renamed = std::mem::take(&mut self.own_controls.are_forms_renamed);
        let mut affected = Vec::new();
        for root in moved {
            if !self.is_live(root) {
                continue;
            }
            are_renamed = are_renamed
                || !self.own_controls.naming_a_form.is_empty()
                    && self.below(root).any(|id| self.named(id, "id").is_some());
            affected.extend(self.custom_inclusive_descendants(root));
        }
        if are_renamed {
            affected.extend(self.own_controls.naming_a_form.iter().copied());
        }
        for id in affected {
            self.settle_own_control(id);
        }
    }

    fn settle_own_control(&mut self, id: NodeId) {
        if !self.is_own_control(id) {
            return;
        }
        let form = self.form_control_form_owner(id);
        let is_disabled = self.is_disabled(id);
        let own = self.internals_mut(id);
        let was_in = std::mem::replace(&mut own.form, form);
        let was_disabled = std::mem::replace(&mut own.is_disabled, is_disabled);
        if was_in != form {
            self.reaction_candidates
                .push(ReactionCandidate::FormChanged { node: id, form });
        }
        if was_disabled != is_disabled {
            self.reaction_candidates
                .push(ReactionCandidate::DisabledChanged {
                    node: id,
                    is_disabled,
                });
        }
    }
}

#[cfg(test)]
mod tests;
