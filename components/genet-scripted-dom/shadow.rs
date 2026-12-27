use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind, QualName};

use crate::{CustomElementState, NodeId, ScriptedDom};

pub use layout_dom_api::{
    ShadowRootInit, ShadowRootMode, SlotAssignmentMode, may_host_shadow_tree,
};

#[derive(Clone, Debug)]
pub(crate) struct ShadowRootData {
    pub(crate) host: NodeId,
    pub(crate) init: ShadowRootInit,
    pub(crate) slots: Vec<(NodeId, Vec<NodeId>)>,
    pub(crate) manual: Vec<(NodeId, Vec<NodeId>)>,
    pub(crate) declarative: bool,
    is_shown_to_internals: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttachShadowError {
    NotSupported,
    AlreadyAttached,
}

pub enum FlatChildren<'a> {
    Dom(std::iter::Copied<std::slice::Iter<'a, NodeId>>),
}

impl Iterator for FlatChildren<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        match self {
            Self::Dom(iter) => iter.next(),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::Dom(iter) => iter.size_hint(),
        }
    }
}

impl ScriptedDom {
    pub fn attach_shadow(
        &mut self,
        host: NodeId,
        init: ShadowRootInit,
    ) -> Result<NodeId, AttachShadowError> {
        if self.node(host).kind != NodeKind::Element {
            return Err(AttachShadowError::NotSupported);
        }
        if let Some(existing) = self.shadow_root_of(host) {
            let data = &self.shadow_roots[&self.index(existing)];
            if !data.declarative || data.init.mode != init.mode {
                return Err(AttachShadowError::AlreadyAttached);
            }
            self.replace_shadow_children(existing, Vec::new());
            let key = self.index(existing);
            if let Some(data) = self.shadow_roots.get_mut(&key) {
                data.declarative = false;
                data.init = init;
            }
            self.reassign_slots(existing);
            return Ok(existing);
        }
        Ok(self.install_shadow_root(host, init, false))
    }

    pub fn attach_shadow_unchecked(
        &mut self,
        host: NodeId,
        init: ShadowRootInit,
        declarative: bool,
    ) -> NodeId {
        self.install_shadow_root(host, init, declarative)
    }

    pub(crate) fn install_shadow_root(
        &mut self,
        host: NodeId,
        init: ShadowRootInit,
        declarative: bool,
    ) -> NodeId {
        let root = self.push(crate::Node::new(NodeKind::ShadowRoot));
        let root_key = self.index(root);
        let host_key = self.index(host);
        let state = self.custom_element_state(host);
        self.shadow_roots.insert(
            root_key,
            ShadowRootData {
                host,
                init,
                slots: Vec::new(),
                manual: Vec::new(),
                declarative,
                is_shown_to_internals: declarative
                    || matches!(
                        state,
                        CustomElementState::Precustomized | CustomElementState::Custom
                    ),
            },
        );
        self.shadow_hosts.insert(host_key, root);
        self.structure_epoch += 1;
        self.reassign_slots(root);
        root
    }

    pub fn shadow_root_of(&self, host: NodeId) -> Option<NodeId> {
        if self.shadow_hosts.is_empty() {
            return None;
        }
        self.try_index(host)
            .and_then(|key| self.shadow_hosts.get(&key))
            .copied()
    }

    pub fn shadow_root_for_internals(&self, host: NodeId) -> Option<NodeId> {
        let root = self.shadow_root_of(host)?;
        let data = self.shadow_roots.get(&root.raw())?;
        data.is_shown_to_internals.then_some(root)
    }

    pub fn shadow_host_of(&self, root: NodeId) -> Option<NodeId> {
        if self.shadow_roots.is_empty() {
            return None;
        }
        self.try_index(root)
            .and_then(|key| self.shadow_roots.get(&key))
            .map(|data| data.host)
    }

    pub fn shadow_init(&self, root: NodeId) -> Option<ShadowRootInit> {
        self.try_index(root)
            .and_then(|key| self.shadow_roots.get(&key))
            .map(|data| data.init)
    }

    pub fn shadow_is_declarative(&self, root: NodeId) -> bool {
        self.try_index(root)
            .and_then(|key| self.shadow_roots.get(&key))
            .is_some_and(|data| data.declarative)
    }

    pub fn set_shadow_declarative(&mut self, root: NodeId, is_declarative: bool) {
        if let Some(data) = self.shadow_roots.get_mut(&root.raw()) {
            data.declarative = is_declarative;
        }
    }

    pub fn has_shadow_roots(&self) -> bool {
        !self.shadow_roots.is_empty()
    }

    pub fn shadow_root_ids(&self) -> Vec<NodeId> {
        let mut keys: Vec<u64> = self.shadow_roots.keys().copied().collect();
        keys.sort_unstable();
        keys.into_iter().map(NodeId::from_raw).collect()
    }

    pub fn shadow_root_count(&self) -> usize {
        self.shadow_roots.len()
    }

    pub fn assigned_slot_of(&self, node: NodeId) -> Option<NodeId> {
        if self.shadow_hosts.is_empty() {
            return None;
        }
        self.try_index(node)
            .and_then(|key| self.assigned_slots.get(&key))
            .copied()
    }

    pub fn assigned_nodes_of(&self, slot: NodeId) -> Vec<NodeId> {
        if self.slot_assignments.is_empty() {
            return Vec::new();
        }
        self.try_index(slot)
            .and_then(|key| self.slot_assignments.get(&key))
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn assigned_nodes_slice(&self, slot: NodeId) -> Option<&[NodeId]> {
        if self.slot_assignments.is_empty() {
            return None;
        }
        self.try_index(slot)
            .and_then(|key| self.slot_assignments.get(&key))
            .map(Vec::as_slice)
    }

    pub fn containing_shadow_root_of(&self, node: NodeId) -> Option<NodeId> {
        if self.shadow_roots.is_empty() {
            return None;
        }
        let mut current = node;
        loop {
            let entry = self.try_index(current).and_then(|k| self.nodes.get(&k))?;
            match entry.parent {
                Some(parent) => current = parent,
                None => break,
            }
        }
        (self.node(current).kind == NodeKind::ShadowRoot).then_some(current)
    }

    pub fn set_manual_assignment(&mut self, slot: NodeId, nodes: Vec<NodeId>) {
        let Some(root) = self.containing_shadow_root_of(slot) else {
            return;
        };
        let key = self.index(root);
        if let Some(data) = self.shadow_roots.get_mut(&key) {
            data.manual.retain(|(id, _)| *id != slot);
            data.manual.push((slot, nodes));
        }
        self.reassign_slots(root);
    }

    pub fn has_slot_changes(&self) -> bool {
        !self.slot_changes.is_empty()
    }

    pub fn take_slot_changes(&mut self) -> Vec<NodeId> {
        std::mem::take(&mut self.slot_changes)
    }

    pub(crate) fn flat_children_of(&self, id: NodeId) -> FlatChildren<'_> {
        if self.shadow_roots.is_empty() {
            return FlatChildren::Dom(self.node(id).children.iter().copied());
        }
        if let Some(root) = self.shadow_root_of(id) {
            return FlatChildren::Dom(self.node(root).children.iter().copied());
        }
        if let Some(assigned) = self.assigned_nodes_slice(id) {
            if !assigned.is_empty() {
                return FlatChildren::Dom(assigned.iter().copied());
            }
        }
        FlatChildren::Dom(self.node(id).children.iter().copied())
    }

    pub(crate) fn is_slot_element(&self, id: NodeId) -> bool {
        self.node(id).kind == NodeKind::Element
            && self
                .node(id)
                .name
                .as_ref()
                .is_some_and(|name| name.local.as_str() == "slot")
    }

    pub(crate) fn reassign_for(&mut self, node: NodeId) {
        if self.shadow_hosts.is_empty() {
            return;
        }
        if let Some(root) = self.shadow_root_of(node) {
            self.reassign_slots(root);
        }
        if let Some(root) = self.containing_shadow_root_of(node) {
            self.reassign_slots(root);
        }
    }

    pub(crate) fn reassign_for_attribute(&mut self, node: NodeId, name: &QualName) {
        if self.shadow_hosts.is_empty() || !name.ns.as_str().is_empty() {
            return;
        }
        match name.local.as_str() {
            "slot" => {
                if let Some(parent) = self.node(node).parent {
                    self.reassign_for(parent);
                }
            },
            "name" => self.reassign_for(node),
            _ => {},
        }
    }

    pub(crate) fn reassign_for_parent(&mut self, parent: NodeId, child: NodeId) {
        if self.shadow_hosts.is_empty() {
            return;
        }
        self.reassign_for(parent);
        if let Some(key) = self.try_index(child) {
            if self.assigned_slots.contains_key(&key) && self.node(child).parent.is_none() {
                self.assigned_slots.remove(&key);
            }
        }
    }

    pub(crate) fn reassign_slots(&mut self, root: NodeId) {
        let Some(key) = self.try_index(root) else {
            return;
        };
        let Some(data) = self.shadow_roots.get(&key) else {
            return;
        };
        let host = data.host;
        let mode = data.init.slot_assignment;
        let manual = data.manual.clone();
        let previous = data.slots.clone();

        let mut slots = Vec::new();
        self.collect_slots(root, &mut slots);

        let mut table: Vec<(NodeId, Vec<NodeId>)> =
            slots.iter().map(|slot| (*slot, Vec::new())).collect();

        match mode {
            SlotAssignmentMode::Named => {
                let children: Vec<NodeId> = self.node(host).children.clone();
                for child in children {
                    if !self.is_slottable(child) {
                        continue;
                    }
                    let name = self.slot_attribute(child);
                    if let Some(entry) = table
                        .iter_mut()
                        .find(|(slot, _)| self.slot_name(*slot) == name)
                    {
                        entry.1.push(child);
                    }
                }
            },
            SlotAssignmentMode::Manual => {
                for (slot, nodes) in &manual {
                    let Some(entry) = table.iter_mut().find(|(id, _)| id == slot) else {
                        continue;
                    };
                    for node in nodes {
                        if self.is_live(*node)
                            && self.node(*node).parent == Some(host)
                            && self.is_slottable(*node)
                        {
                            entry.1.push(*node);
                        }
                    }
                }
            },
        }

        let host_children: Vec<NodeId> = self.node(host).children.clone();
        for child in host_children {
            if let Some(k) = self.try_index(child) {
                self.assigned_slots.remove(&k);
            }
        }
        for (slot, _) in &previous {
            if let Some(k) = self.try_index(*slot) {
                self.slot_assignments.remove(&k);
            }
        }
        for (slot, nodes) in &table {
            for node in nodes {
                if let Some(k) = self.try_index(*node) {
                    self.assigned_slots.insert(k, *slot);
                }
            }
            if let Some(k) = self.try_index(*slot) {
                if nodes.is_empty() {
                    self.slot_assignments.remove(&k);
                } else {
                    self.slot_assignments.insert(k, nodes.clone());
                }
            }
        }

        for (slot, nodes) in &table {
            let before = previous
                .iter()
                .find(|(id, _)| id == slot)
                .map(|(_, nodes)| nodes.as_slice());
            match before {
                Some(before) if before == nodes.as_slice() => {},
                None if nodes.is_empty() => {},
                _ => self.slot_changes.push(*slot),
            }
        }
        for (slot, nodes) in &previous {
            if !nodes.is_empty() && !table.iter().any(|(id, _)| id == slot) {
                self.slot_changes.push(*slot);
            }
        }

        if let Some(data) = self.shadow_roots.get_mut(&key) {
            data.slots = table;
        }
    }

    fn collect_slots(&self, root: NodeId, out: &mut Vec<NodeId>) {
        let children: Vec<NodeId> = self.node(root).children.clone();
        for child in children {
            if self.node(child).kind != NodeKind::Element {
                continue;
            }
            if self.is_slot_element(child) {
                out.push(child);
            }
            self.collect_slots(child, out);
        }
    }

    fn is_slottable(&self, node: NodeId) -> bool {
        matches!(
            self.node(node).kind,
            NodeKind::Element | NodeKind::Text | NodeKind::CdataSection
        )
    }

    fn slot_attribute(&self, node: NodeId) -> String {
        self.attribute(node, &Namespace::from(""), &LocalName::from("slot"))
            .unwrap_or("")
            .to_owned()
    }

    fn slot_name(&self, slot: NodeId) -> String {
        self.attribute(slot, &Namespace::from(""), &LocalName::from("name"))
            .unwrap_or("")
            .to_owned()
    }

    fn replace_shadow_children(&mut self, root: NodeId, new_children: Vec<NodeId>) {
        let was_connected = self.reaction_recording && self.is_connected(root);
        let existing = std::mem::take(&mut self.node_mut(root).children);
        for child in existing {
            self.cut_held_paths(child);
            self.node_mut(child).parent = None;
            self.own_controls_moved(child);
            self.structure_epoch += 1;
            if was_connected {
                self.record_disconnected(child);
            }
        }
        for child in &new_children {
            self.attach_silent(root, *child);
            if was_connected {
                self.record_connected(*child);
            }
        }
        self.nodes_arrived(&new_children);
    }

    pub(crate) fn prune_shadow_tables(&mut self) {
        if self.shadow_roots.is_empty() && self.assigned_slots.is_empty() {
            return;
        }
        let dead_roots: Vec<u64> = self
            .shadow_roots
            .iter()
            .filter(|(key, data)| {
                !self.nodes.contains_key(key)
                    || self
                        .try_index(data.host)
                        .is_none_or(|k| !self.nodes.contains_key(&k))
            })
            .map(|(key, _)| *key)
            .collect();
        for key in dead_roots {
            if let Some(data) = self.shadow_roots.remove(&key) {
                if let Some(host_key) = self.try_index(data.host) {
                    self.shadow_hosts.remove(&host_key);
                }
            }
        }
        let live_keys = std::mem::take(&mut self.nodes);
        self.shadow_hosts
            .retain(|host, _| live_keys.contains_key(host));
        self.assigned_slots
            .retain(|node, _| live_keys.contains_key(node));
        self.slot_assignments
            .retain(|slot, _| live_keys.contains_key(slot));
        self.nodes = live_keys;
        let live: Vec<NodeId> = self
            .slot_changes
            .iter()
            .copied()
            .filter(|slot| {
                self.try_index(*slot)
                    .is_some_and(|k| self.nodes.contains_key(&k))
            })
            .collect();
        self.slot_changes = live;
    }
}

impl ScriptedDom {
    pub fn template_owner_document(&mut self) -> NodeId {
        if let Some(id) = self.template_document.filter(|id| self.is_live(*id)) {
            return id;
        }
        let id = self.push(crate::Node::new(NodeKind::Document));
        let format = crate::document_format::DocumentFormat {
            syntax: self.document_format(self.root).syntax,
            content_type: "application/xml".into(),
        };
        self.set_document_format(id, format);
        self.template_document = Some(id);
        id
    }

    pub fn template_contents_of(&self, id: NodeId) -> Option<NodeId> {
        if self.template_contents.is_empty() {
            return None;
        }
        self.try_index(id)
            .filter(|key| self.nodes.contains_key(key))
            .and_then(|key| self.template_contents.get(&key))
            .copied()
            .filter(|contents| self.is_live(*contents))
    }

    pub fn template_host_of(&self, fragment: NodeId) -> Option<NodeId> {
        if self.template_contents.is_empty() {
            return None;
        }
        let key = self.try_index(fragment)?;
        self.template_contents
            .iter()
            .find(|(_, contents)| contents.raw() == key)
            .map(|(template, _)| NodeId::from_raw(*template))
            .filter(|template| self.is_live(*template))
    }

    pub fn ensure_template_contents(&mut self, id: NodeId) -> NodeId {
        if let Some(existing) = self.template_contents_of(id) {
            return existing;
        }
        let owner = self.template_owner_document();
        let fragment = self.push(crate::Node::new(NodeKind::DocumentFragment));
        let key = self.index(id);
        self.template_contents.insert(key, fragment);
        let fragment_key = self.index(fragment);
        self.template_content_owners.insert(fragment_key, owner);
        fragment
    }

    pub fn is_in_template_contents(&self, id: NodeId) -> bool {
        if self.template_content_owners.is_empty() {
            return false;
        }
        let mut node = id;
        while let Some(parent) = LayoutDom::parent(self, node) {
            node = parent;
        }
        self.try_index(node)
            .is_some_and(|key| self.template_content_owners.contains_key(&key))
    }

    pub fn template_owner_document_if_any(&self) -> Option<NodeId> {
        self.template_document.filter(|id| self.is_live(*id))
    }

    pub(crate) fn prune_template_tables(&mut self) {
        let mut contents = std::mem::take(&mut self.template_contents);
        contents.retain(|template, fragment| {
            self.nodes.contains_key(template) && self.is_live(*fragment)
        });
        self.template_contents = contents;

        let mut owners = std::mem::take(&mut self.template_content_owners);
        owners.retain(|fragment, owner| self.nodes.contains_key(fragment) && self.is_live(*owner));
        self.template_content_owners = owners;
        self.template_document = self.template_owner_document_if_any();
    }

    pub fn realize_declarative_shadow_roots(&mut self, from: NodeId) -> Vec<NodeId> {
        let mut templates = Vec::new();
        self.collect_declarative_templates(from, &mut templates);
        let mut roots = Vec::new();
        for template in templates {
            if let Some(root) = self.realize_declarative_template(template) {
                roots.push(root);
            }
        }
        for root in &roots {
            self.reassign_slots(*root);
        }
        roots
    }

    fn collect_declarative_templates(&self, node: NodeId, out: &mut Vec<NodeId>) {
        if self.declarative_shadow_init(node).is_some() {
            out.push(node);
        }
        for child in self.node(node).children.clone() {
            self.collect_declarative_templates(child, out);
        }
        if let Some(contents) = self.template_contents_of(node) {
            self.collect_declarative_templates(contents, out);
        }
    }

    fn declarative_shadow_init(&self, node: NodeId) -> Option<ShadowRootInit> {
        if !self.is_element_named(node, "template") {
            return None;
        }
        let attr = |want: &str| {
            self.attribute(node, &Namespace::from(""), &LocalName::from(want))
                .map(str::to_owned)
        };
        let mode = ShadowRootMode::parse(&attr("shadowrootmode")?.to_ascii_lowercase())?;
        let parent = self.node(node).parent?;
        let local = self.node(parent).name.as_ref()?.local.as_str().to_owned();
        if !may_host_shadow_tree(&local) || self.shadow_root_of(parent).is_some() {
            return None;
        }
        Some(ShadowRootInit {
            mode,
            delegates_focus: attr("shadowrootdelegatesfocus").is_some(),
            clonable: attr("shadowrootclonable").is_some(),
            serializable: attr("shadowrootserializable").is_some(),
            slot_assignment: attr("shadowrootslotassignment")
                .and_then(|value| SlotAssignmentMode::parse(&value.to_ascii_lowercase()))
                .unwrap_or(SlotAssignmentMode::Named),
        })
    }

    fn realize_declarative_template(&mut self, template: NodeId) -> Option<NodeId> {
        let init = self.declarative_shadow_init(template)?;
        let host = self.node(template).parent?;
        let root = self.install_shadow_root(host, init, true);
        let keeps_null = self
            .attribute(
                template,
                &Namespace::from(""),
                &LocalName::from("shadowrootcustomelementregistry"),
            )
            .is_some();
        self.set_declarative_registry(root, keeps_null);
        let registry = self.registry_for_children(root);
        if let Some(contents) = self.template_contents_of(template) {
            let children = std::mem::take(&mut self.node_mut(contents).children);
            let is_connected = self.reaction_recording && self.is_connected(root);
            for child in children {
                self.cut_held_paths(child);
                self.node_mut(child).parent = None;
                self.inherit_registries(child, registry);
                self.attach_silent(root, child);
                if is_connected {
                    self.record_connected(child);
                }
            }
        }
        let kids = &mut self.node_mut(host).children;
        if let Some(pos) = kids.iter().position(|c| *c == template) {
            kids.remove(pos);
        }
        self.cut_held_paths(template);
        self.node_mut(template).parent = None;
        self.structure_epoch += 1;
        Some(root)
    }

    fn is_element_named(&self, id: NodeId, local: &str) -> bool {
        self.node(id).kind == NodeKind::Element
            && self
                .node(id)
                .name
                .as_ref()
                .is_some_and(|name| name.local.as_str() == local)
    }
}

#[cfg(test)]
mod template_collection_tests {
    use super::*;
    use layout_dom_api::LayoutDomMut;

    #[test]
    fn template_bookkeeping_returns_to_baseline_after_collection() {
        let mut dom = ScriptedDom::new();
        for _ in 0..1000 {
            let template = dom.create_element(QualName::new(
                None,
                Namespace::from("http://www.w3.org/1999/xhtml"),
                LocalName::from("template"),
            ));
            dom.ensure_template_contents(template);
            dom.collect([]);
            assert!(dom.template_contents.is_empty());
            assert!(dom.template_content_owners.is_empty());
            assert!(dom.template_document.is_none());
        }
    }
}
