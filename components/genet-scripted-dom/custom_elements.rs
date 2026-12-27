use layout_dom_api::is_custom_element_name;
use markup5ever::{Prefix, ns};

use crate::{ElementRegistry, Node, NodeId, NodeKind, QualName, ScriptedDom};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CustomElementState {
    Undefined,
    Failed,
    #[default]
    Uncustomized,
    Precustomized,
    Custom,
}

impl CustomElementState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Undefined => "undefined",
            Self::Failed => "failed",
            Self::Uncustomized => "uncustomized",
            Self::Precustomized => "precustomized",
            Self::Custom => "custom",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "undefined" => Self::Undefined,
            "failed" => Self::Failed,
            "uncustomized" => Self::Uncustomized,
            "precustomized" => Self::Precustomized,
            "custom" => Self::Custom,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReactionCandidate {
    Upgradable(NodeId),
    Connected(NodeId),
    Disconnected(NodeId),
    Moved(NodeId),
    Adopted {
        node: NodeId,
        old_document: NodeId,
        new_document: NodeId,
    },
    AttributeChanged {
        node: NodeId,
        name: QualName,
        old_value: Option<String>,
        new_value: Option<String>,
    },
    FormChanged {
        node: NodeId,
        form: Option<NodeId>,
    },
    DisabledChanged {
        node: NodeId,
        is_disabled: bool,
    },
    RegistryUsed {
        document: NodeId,
        registry: u32,
    },
}

impl ReactionCandidate {
    pub fn node(&self) -> NodeId {
        match self {
            Self::Upgradable(node)
            | Self::Connected(node)
            | Self::Disconnected(node)
            | Self::Moved(node) => *node,
            Self::Adopted { node, .. }
            | Self::AttributeChanged { node, .. }
            | Self::FormChanged { node, .. }
            | Self::DisabledChanged { node, .. }
            | Self::RegistryUsed { document: node, .. } => *node,
        }
    }
}

impl Node {
    pub(crate) fn is_attribute(&self) -> Option<Box<str>> {
        let is_html = self.name.as_ref().is_some_and(|name| name.ns == ns!(html));
        self.attrs
            .iter()
            .find(|entry| is_html && entry.name.ns == ns!() && &*entry.name.local == "is")
            .map(|entry| entry.value.as_str().into())
    }

    pub(crate) fn settle_custom_state(&mut self) {
        let may_be_custom = self.is_value.is_some()
            || self
                .name
                .as_ref()
                .is_some_and(|name| name.ns == ns!(html) && is_custom_element_name(&name.local));
        if may_be_custom && self.custom_state == CustomElementState::Uncustomized {
            self.custom_state = CustomElementState::Undefined;
        }
    }
}

impl ScriptedDom {
    pub fn is_value(&self, id: NodeId) -> Option<&str> {
        self.nodes.get(&id.raw())?.is_value.as_deref()
    }

    pub fn set_is_value(&mut self, id: NodeId, value: &str) {
        if let Some(node) = self.nodes.get_mut(&id.raw()) {
            node.is_value = Some(value.into());
            node.settle_custom_state();
        }
    }

    pub fn take_is_value_from_attributes(&mut self, id: NodeId) {
        if let Some(value) = self.nodes.get(&id.raw()).and_then(Node::is_attribute) {
            self.set_is_value(id, &value);
        }
    }

    pub fn set_name_prefix(&mut self, id: NodeId, prefix: &str) {
        if let Some(node) = self.nodes.get_mut(&id.raw())
            && let Some(name) = node.name.clone()
        {
            node.set_name_key(QualName::new(
                Some(Prefix::from(prefix)),
                name.ns,
                name.local,
            ));
        }
    }

    pub fn upgrade_candidates(
        &self,
        root: NodeId,
        registry: Option<ElementRegistry>,
    ) -> Vec<NodeId> {
        let mut found = self.shadow_including(root, |node| {
            node.kind == NodeKind::Element && node.custom_state == CustomElementState::Undefined
        });
        found.retain(|&id| {
            self.may_be_upgraded(id)
                && registry.is_none_or(|registry| self.registry(id) == registry)
        });
        found
    }

    pub fn upgrade_candidates_named(
        &self,
        root: NodeId,
        registry: Option<ElementRegistry>,
        local: &str,
        is_value: Option<&str>,
    ) -> Vec<NodeId> {
        let mut found = self.upgrade_candidates(root, registry);
        found.retain(|&id| {
            let name = self.qualified_node_name_key(id);
            name.is_some_and(|name| &*name.local == local)
                && (is_value.is_none() || self.is_value(id) == is_value)
        });
        found
    }

    pub fn custom_element_state(&self, id: NodeId) -> CustomElementState {
        self.nodes
            .get(&id.raw())
            .map(|node| node.custom_state)
            .unwrap_or_default()
    }

    pub fn set_custom_element_state(&mut self, id: NodeId, state: CustomElementState) -> bool {
        match self.nodes.get_mut(&id.raw()) {
            Some(node) if node.kind == NodeKind::Element => {
                let before = std::mem::replace(&mut node.custom_state, state);
                if (before == CustomElementState::Custom) != (state == CustomElementState::Custom) {
                    self.mutations
                        .push(crate::DomMutation::FormControlInteractionStateChanged { node: id });
                    self.own_controls_moved(id);
                }
                true
            },
            _ => false,
        }
    }

    pub fn set_reaction_recording(&mut self, on: bool) {
        self.reaction_recording = on;
        if !on {
            self.reaction_candidates.clear();
        }
    }

    pub fn is_recording_reactions(&self) -> bool {
        self.reaction_recording
    }

    pub fn has_reaction_candidates(&self) -> bool {
        !self.reaction_candidates.is_empty() || !self.own_controls.is_settled()
    }

    pub fn take_reaction_candidates(&mut self) -> Vec<ReactionCandidate> {
        self.settle_own_controls();
        std::mem::take(&mut self.reaction_candidates)
    }

    pub fn is_connected(&self, id: NodeId) -> bool {
        self.document_around(id).is_some()
    }

    pub(crate) fn document_around(&self, id: NodeId) -> Option<NodeId> {
        let mut cursor = id;
        loop {
            let node = self.nodes.get(&cursor.raw())?;
            match node.parent.or_else(|| self.shadow_host_of(cursor)) {
                Some(above) => cursor = above,
                None => return (node.kind == NodeKind::Document).then_some(cursor),
            }
        }
    }

    pub fn record_adopted(&mut self, root: NodeId, old_document: NodeId, new_document: NodeId) {
        if !self.reaction_recording || old_document == new_document {
            return;
        }
        for node in self.custom_inclusive_descendants(root) {
            self.reaction_candidates.push(ReactionCandidate::Adopted {
                node,
                old_document,
                new_document,
            });
        }
    }

    pub(crate) fn record_connected(&mut self, root: NodeId) {
        if !self.reaction_recording {
            return;
        }
        let mut document = None;
        for node in self.shadow_including(root, |node| {
            matches!(node.registry, ElementRegistry::Scoped(_))
                || matches!(
                    node.custom_state,
                    CustomElementState::Custom | CustomElementState::Undefined
                )
        }) {
            if matches!(self.registry(node), ElementRegistry::Scoped(_)) {
                document = document.or_else(|| self.document_around(root));
                if let Some(document) = document {
                    self.use_registry(document, self.registry(node));
                }
            }
            if self.custom_element_state(node) == CustomElementState::Custom {
                self.reaction_candidates
                    .push(ReactionCandidate::Connected(node));
            } else if self.may_be_upgraded(node) {
                self.reaction_candidates
                    .push(ReactionCandidate::Upgradable(node));
            }
        }
    }

    pub(crate) fn record_disconnected(&mut self, root: NodeId) {
        self.record_customs(root, ReactionCandidate::Disconnected);
    }

    pub(crate) fn record_moved(&mut self, root: NodeId) {
        self.record_customs(root, ReactionCandidate::Moved);
    }

    fn record_customs(&mut self, root: NodeId, fact: fn(NodeId) -> ReactionCandidate) {
        if self.reaction_recording {
            let customs = self.custom_inclusive_descendants(root);
            self.reaction_candidates
                .extend(customs.into_iter().map(fact));
        }
    }

    pub(crate) fn record_attribute_reaction(
        &mut self,
        node: NodeId,
        name: &QualName,
        old_value: Option<String>,
        new_value: Option<String>,
    ) {
        if !self.reaction_recording || self.custom_element_state(node) != CustomElementState::Custom
        {
            return;
        }
        self.reaction_candidates
            .push(ReactionCandidate::AttributeChanged {
                node,
                name: name.clone(),
                old_value,
                new_value,
            });
    }

    pub(crate) fn custom_inclusive_descendants(&self, root: NodeId) -> Vec<NodeId> {
        self.shadow_including(root, |node| node.custom_state == CustomElementState::Custom)
    }

    pub(crate) fn shadow_including(
        &self,
        root: NodeId,
        is_wanted: impl Fn(&Node) -> bool,
    ) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            let Some(node) = self.nodes.get(&id.raw()) else {
                continue;
            };
            if is_wanted(node) {
                out.push(id);
            }
            stack.extend(node.children.iter().rev().copied());
            if let Some(shadow) = self.shadow_root_of(id) {
                stack.push(shadow);
            }
        }
        out
    }

    pub(crate) fn move_reaction_candidates_to(
        &mut self,
        destination: &mut Self,
        members: &std::collections::HashSet<u64>,
    ) {
        if self.reaction_candidates.is_empty() {
            return;
        }
        let (moved, kept): (Vec<_>, Vec<_>) = self
            .reaction_candidates
            .drain(..)
            .partition(|c| members.contains(&c.node().raw()));
        self.reaction_candidates = kept;
        destination.reaction_candidates.extend(moved);
    }
}

#[cfg(test)]
mod creation_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use layout_dom_api::{
        LayoutDom, LayoutDomMut, ShadowRootInit, ShadowRootMode, SlotAssignmentMode,
    };
    use markup5ever::{LocalName, Namespace};

    fn qual(local: &str) -> QualName {
        QualName::new(None, Namespace::from(""), LocalName::from(local))
    }

    fn custom(dom: &mut ScriptedDom, local: &str) -> NodeId {
        let id = dom.create_element(qual(local));
        assert!(dom.set_custom_element_state(id, CustomElementState::Custom));
        id
    }

    fn open_root(dom: &mut ScriptedDom, host: NodeId) -> NodeId {
        dom.attach_shadow_unchecked(
            host,
            ShadowRootInit {
                mode: ShadowRootMode::Open,
                delegates_focus: false,
                clonable: false,
                serializable: false,
                slot_assignment: SlotAssignmentMode::Named,
            },
            false,
        )
    }

    #[test]
    fn nothing_is_recorded_until_a_definition_turns_recording_on() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let el = custom(&mut dom, "x-a");
        dom.append_child(root, el);
        dom.set_attribute(el, qual("id"), "one");
        assert!(!dom.has_reaction_candidates());
    }

    #[test]
    fn a_move_between_connected_parents_is_disconnected_then_connected() {
        let mut dom = ScriptedDom::new();
        dom.set_reaction_recording(true);
        let root = dom.document();
        let first = dom.create_element(qual("div"));
        let second = dom.create_element(qual("div"));
        dom.append_child(root, first);
        dom.append_child(root, second);
        let el = custom(&mut dom, "x-a");
        dom.append_child(first, el);
        dom.insert_before(second, el, None);
        assert_eq!(
            dom.take_reaction_candidates(),
            vec![
                ReactionCandidate::Connected(el),
                ReactionCandidate::Disconnected(el),
                ReactionCandidate::Connected(el),
            ]
        );
    }

    #[test]
    fn detached_trees_record_no_connection() {
        let mut dom = ScriptedDom::new();
        dom.set_reaction_recording(true);
        let parent = dom.create_element(qual("div"));
        let el = custom(&mut dom, "x-a");
        dom.append_child(parent, el);
        dom.remove_child(el);
        assert!(dom.take_reaction_candidates().is_empty());
    }

    #[test]
    fn connection_walks_shadow_including_tree_order() {
        let mut dom = ScriptedDom::new();
        dom.set_reaction_recording(true);
        let root = dom.document();
        let host = custom(&mut dom, "x-host");
        let shadow = open_root(&mut dom, host);
        let inner = custom(&mut dom, "x-inner");
        dom.append_child(shadow, inner);
        let child = custom(&mut dom, "x-child");
        dom.append_child(host, child);
        assert!(dom.take_reaction_candidates().is_empty());
        dom.append_child(root, host);
        assert_eq!(
            dom.take_reaction_candidates(),
            vec![
                ReactionCandidate::Connected(host),
                ReactionCandidate::Connected(inner),
                ReactionCandidate::Connected(child),
            ]
        );
    }

    #[test]
    fn attribute_changes_carry_old_and_new_values_for_custom_elements_only() {
        let mut dom = ScriptedDom::new();
        dom.set_reaction_recording(true);
        let plain = dom.create_element(qual("div"));
        dom.set_attribute(plain, qual("id"), "x");
        let el = custom(&mut dom, "x-a");
        dom.set_attribute(el, qual("id"), "one");
        dom.set_attribute(el, qual("id"), "one");
        dom.remove_attribute(el, qual("id"));
        let changed = |old: Option<&str>, new: Option<&str>| ReactionCandidate::AttributeChanged {
            node: el,
            name: qual("id"),
            old_value: old.map(str::to_owned),
            new_value: new.map(str::to_owned),
        };
        assert_eq!(
            dom.take_reaction_candidates(),
            vec![
                changed(None, Some("one")),
                changed(Some("one"), Some("one")),
                changed(Some("one"), None),
            ]
        );
    }

    #[test]
    fn a_pending_candidate_keeps_its_removed_element_alive() {
        let mut dom = ScriptedDom::new();
        dom.set_reaction_recording(true);
        let root = dom.document();
        let el = custom(&mut dom, "x-a");
        dom.append_child(root, el);
        dom.take_reaction_candidates();
        LayoutDomMut::remove(&mut dom, el);
        assert!(
            dom.is_live(el),
            "removal freed a node a reaction still names"
        );
        dom.collect(std::iter::empty());
        assert!(
            dom.is_live(el),
            "collection freed a node a reaction still names"
        );
        assert_eq!(
            dom.take_reaction_candidates(),
            vec![ReactionCandidate::Disconnected(el)]
        );
        dom.collect(std::iter::empty());
        assert!(!dom.is_live(el));
    }

    #[test]
    fn replacing_children_records_disconnection_of_the_old_ones() {
        let mut dom = ScriptedDom::new();
        dom.set_reaction_recording(true);
        let root = dom.document();
        let parent = dom.create_element(qual("div"));
        dom.append_child(root, parent);
        let el = custom(&mut dom, "x-a");
        dom.append_child(parent, el);
        dom.take_reaction_candidates();
        dom.set_inner_html(parent, "<p>new</p>");
        assert_eq!(
            dom.take_reaction_candidates(),
            vec![ReactionCandidate::Disconnected(el)]
        );
        assert!(dom.is_live(el));
    }
}
