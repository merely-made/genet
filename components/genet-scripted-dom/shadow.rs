use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};

use crate::{CustomElementState, NodeId, ScriptedDom};

pub use layout_dom_api::{
    ShadowRootInit, ShadowRootMode, SlotAssignmentMode, may_host_shadow_tree,
};

#[derive(Clone, Debug)]
pub(crate) struct ShadowRootData {
    pub(crate) host: NodeId,
    pub(crate) init: ShadowRootInit,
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
        self.html_name(id) == Some("slot")
    }

    fn replace_shadow_children(&mut self, root: NodeId, new_children: Vec<NodeId>) {
        let was_connected = self.reaction_recording && self.is_connected(root);
        let existing = std::mem::take(&mut self.node_mut(root).children);
        for child in existing.iter().copied() {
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
        self.slots_after_remove(root, &existing);
        self.slots_after_insert(root, &new_children);
        self.nodes_arrived(&new_children);
    }

    pub(crate) fn prune_shadow_tables(&mut self) {
        let nodes = &self.nodes;
        self.slots.forget_dead(|key| nodes.contains_key(key));
        if self.shadow_roots.is_empty() {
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
        self.nodes = live_keys;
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
            self.assign_tree(*root);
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
    use layout_dom_api::{LayoutDomMut, QualName};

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
