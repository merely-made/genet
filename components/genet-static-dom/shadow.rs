use std::collections::HashMap;

use layout_dom_api::{ShadowRootInit, ShadowRootMode, SlotAssignmentMode, may_host_shadow_tree};

use crate::{StaticDocument, StaticNode, StaticNodeId, StaticNodeKind};

#[derive(Clone, Debug, Default)]
pub(crate) struct ShadowTables {
    pub(crate) hosts: HashMap<StaticNodeId, StaticNodeId>,
    pub(crate) assigned_slot: HashMap<StaticNodeId, StaticNodeId>,
    pub(crate) assignment: HashMap<StaticNodeId, Vec<StaticNodeId>>,
}

impl ShadowTables {
    pub(crate) fn is_empty(&self) -> bool {
        self.hosts.is_empty()
    }
}

impl StaticDocument {
    pub(crate) fn realize_declarative_shadow_roots(&mut self) {
        let templates = self.declarative_templates();
        if templates.is_empty() {
            return;
        }
        for template in templates {
            self.realize_one(template);
        }
        let roots: Vec<StaticNodeId> = self.shadow.hosts.values().copied().collect();
        for root in roots {
            self.assign_slottables(root);
        }
    }

    fn declarative_templates(&self) -> Vec<StaticNodeId> {
        let mut found = Vec::new();
        let mut pending = vec![self.document];
        while let Some(node) = pending.pop() {
            if self.declarative_shadow_init(node).is_some() {
                found.push(node);
            }
            pending.extend(self.template_contents(node));
            pending.extend(self.nodes[node.0].children.iter().rev());
        }
        found
    }

    fn declarative_shadow_init(&self, node: StaticNodeId) -> Option<ShadowRootInit> {
        let StaticNodeKind::Element { name, attrs, .. } = &self.nodes[node.0].kind else {
            return None;
        };
        if name.local.as_str() != "template" {
            return None;
        }
        let attr = |want: &str| {
            attrs
                .iter()
                .find(|a| a.name.ns.as_str().is_empty() && a.name.local.as_str() == want)
                .map(|a| a.value.as_ref())
        };
        let mode = ShadowRootMode::parse(&attr("shadowrootmode")?.to_ascii_lowercase())?;
        let parent = self.nodes[node.0].parent?;
        let parent_local = match &self.nodes[parent.0].kind {
            StaticNodeKind::Element { name, .. } => name.local.as_str().to_owned(),
            _ => return None,
        };
        if !may_host_shadow_tree(&parent_local) || self.shadow.hosts.contains_key(&parent) {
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

    fn realize_one(&mut self, template: StaticNodeId) {
        let Some(init) = self.declarative_shadow_init(template) else {
            return;
        };
        let Some(host) = self.nodes[template.0].parent else {
            return;
        };
        let contents = self.template_contents(template);
        let root = StaticNodeId(self.nodes.len());
        self.nodes.push(StaticNode {
            parent: None,
            children: Vec::new(),
            kind: StaticNodeKind::ShadowRoot { host, init },
        });
        if let Some(contents) = contents {
            let children = std::mem::take(&mut self.nodes[contents.0].children);
            for child in &children {
                self.nodes[child.0].parent = Some(root);
            }
            self.nodes[root.0].children = children;
        }
        self.nodes[host.0]
            .children
            .retain(|child| *child != template);
        self.nodes[template.0].parent = None;
        self.shadow.hosts.insert(host, root);
    }

    fn assign_slottables(&mut self, root: StaticNodeId) {
        let StaticNodeKind::ShadowRoot { host, init } = self.nodes[root.0].kind.clone() else {
            return;
        };
        let slots = self.slots_under(root);
        if slots.is_empty() {
            return;
        }
        if init.slot_assignment == SlotAssignmentMode::Manual {
            return;
        }
        for child in self.nodes[host.0].children.clone() {
            if !matches!(
                self.nodes[child.0].kind,
                StaticNodeKind::Element { .. }
                    | StaticNodeKind::Text(_)
                    | StaticNodeKind::CdataSection(_)
            ) {
                continue;
            }
            let name = self
                .attribute_value(child, "slot")
                .unwrap_or_default()
                .to_owned();
            let Some(slot) = slots
                .iter()
                .copied()
                .find(|slot| self.attribute_value(*slot, "name").unwrap_or_default() == name)
            else {
                continue;
            };
            self.shadow.assignment.entry(slot).or_default().push(child);
            self.shadow.assigned_slot.insert(child, slot);
        }
    }

    fn slots_under(&self, root: StaticNodeId) -> Vec<StaticNodeId> {
        let mut slots = Vec::new();
        let mut pending: Vec<StaticNodeId> = self.nodes[root.0].children.clone();
        pending.reverse();
        while let Some(node) = pending.pop() {
            let StaticNodeKind::Element { name, .. } = &self.nodes[node.0].kind else {
                continue;
            };
            if name.local.as_str() == "slot" {
                slots.push(node);
            }
            pending.extend(self.nodes[node.0].children.iter().rev());
        }
        slots
    }

    fn attribute_value(&self, id: StaticNodeId, local: &str) -> Option<&str> {
        let StaticNodeKind::Element { attrs, .. } = &self.nodes[id.0].kind else {
            return None;
        };
        attrs
            .iter()
            .find(|a| a.name.ns.as_str().is_empty() && a.name.local.as_str() == local)
            .map(|a| a.value.as_ref())
    }

    pub fn shadow_root_of(&self, host: StaticNodeId) -> Option<StaticNodeId> {
        self.shadow.hosts.get(&host).copied()
    }

    pub fn shadow_host_of(&self, root: StaticNodeId) -> Option<StaticNodeId> {
        match &self.nodes[root.0].kind {
            StaticNodeKind::ShadowRoot { host, .. } => Some(*host),
            _ => None,
        }
    }

    pub fn shadow_init_of(&self, root: StaticNodeId) -> Option<ShadowRootInit> {
        match &self.nodes[root.0].kind {
            StaticNodeKind::ShadowRoot { init, .. } => Some(*init),
            _ => None,
        }
    }

    pub fn shadow_root_ids(&self) -> Vec<StaticNodeId> {
        let mut roots: Vec<StaticNodeId> = self.shadow.hosts.values().copied().collect();
        roots.sort_unstable_by_key(|id| id.0);
        roots
    }

    pub fn has_shadow_roots(&self) -> bool {
        !self.shadow.is_empty()
    }

    pub fn assigned_slot_of(&self, node: StaticNodeId) -> Option<StaticNodeId> {
        self.shadow.assigned_slot.get(&node).copied()
    }

    pub fn assigned_nodes_of(&self, slot: StaticNodeId) -> &[StaticNodeId] {
        self.shadow
            .assignment
            .get(&slot)
            .map_or(&[][..], Vec::as_slice)
    }

    pub(crate) fn flat_children_of(&self, id: StaticNodeId) -> std::slice::Iter<'_, StaticNodeId> {
        if self.shadow.is_empty() {
            return self.nodes[id.0].children.iter();
        }
        if let Some(root) = self.shadow.hosts.get(&id) {
            return self.nodes[root.0].children.iter();
        }
        match self.shadow.assignment.get(&id) {
            Some(assigned) if !assigned.is_empty() => assigned.iter(),
            _ => self.nodes[id.0].children.iter(),
        }
    }
}
