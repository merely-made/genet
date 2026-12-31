use std::collections::{HashMap, HashSet};

use layout_dom_api::{
    DomMutation, LayoutDom, LocalName, Namespace, NodeKind, QualName, SlotAssignmentMode,
};

use crate::{NodeId, ScriptedDom, place_among};

#[derive(Default)]
pub(crate) struct Slots {
    assigned: HashMap<u64, Vec<NodeId>>,
    slot_of: HashMap<u64, NodeId>,
    chosen: HashMap<u64, Vec<NodeId>>,
    chosen_slot: HashMap<u64, NodeId>,
    first_named: HashMap<u64, HashMap<String, NodeId>>,
    changed: Vec<NodeId>,
    is_changed: HashSet<u64>,
    is_announced: bool,
}

impl Slots {
    fn slot_of(&self, node: NodeId) -> Option<NodeId> {
        self.slot_of.get(&node.raw()).copied()
    }

    fn signal(&mut self, slot: NodeId) {
        if self.is_changed.insert(slot.raw()) {
            self.changed.push(slot);
        }
    }

    fn set(&mut self, slot: NodeId, nodes: Vec<NodeId>) -> bool {
        let before = self.assigned.get(&slot.raw());
        if before.map_or(&[][..], Vec::as_slice) == nodes.as_slice() {
            return false;
        }
        for node in self.assigned.remove(&slot.raw()).unwrap_or_default() {
            if self.slot_of(node) == Some(slot) {
                self.slot_of.remove(&node.raw());
            }
        }
        for node in &nodes {
            self.slot_of.insert(node.raw(), slot);
        }
        if !nodes.is_empty() {
            self.assigned.insert(slot.raw(), nodes);
        }
        self.signal(slot);
        true
    }

    fn release(&mut self, nodes: &[NodeId]) {
        let mut left = Vec::new();
        for node in nodes {
            if let Some(slot) = self.slot_of.remove(&node.raw())
                && !left.contains(&slot)
            {
                left.push(slot);
            }
        }
        for slot in left {
            let Some(held) = self.assigned.get_mut(&slot.raw()) else {
                continue;
            };
            match nodes {
                [node] => {
                    if let Some(at) = place_among(held, *node) {
                        held.remove(at);
                    }
                },
                _ => held.retain(|node| self.slot_of.get(&node.raw()) == Some(&slot)),
            }
            if held.is_empty() {
                self.assigned.remove(&slot.raw());
            }
            self.signal(slot);
        }
    }

    pub(crate) fn crosses(&self, node: NodeId, is_inside: impl Fn(&NodeId) -> bool) -> bool {
        self.slot_of(node).is_some_and(|slot| !is_inside(&slot))
            || self
                .assigned
                .get(&node.raw())
                .is_some_and(|nodes| !nodes.iter().all(is_inside))
    }

    pub(crate) fn hand_over(&mut self, node: NodeId, to: &mut Self) {
        let key = node.raw();
        self.first_named.remove(&key);
        if let Some(nodes) = self.assigned.remove(&key) {
            to.assigned.insert(key, nodes);
        }
        if let Some(slot) = self.slot_of.remove(&key) {
            to.slot_of.insert(key, slot);
        }
        if let Some(nodes) = self.chosen.remove(&key) {
            to.chosen.insert(key, nodes);
        }
        if let Some(slot) = self.chosen_slot.remove(&key) {
            to.chosen_slot.insert(key, slot);
        }
        if self.is_changed.remove(&key) {
            self.changed.retain(|slot| *slot != node);
            to.signal(node);
        }
    }

    pub(crate) fn forget_dead(&mut self, is_live: impl Fn(&u64) -> bool) {
        let holds = |node: &NodeId| is_live(&node.raw());
        self.assigned.retain(|slot, _| is_live(slot));
        self.slot_of
            .retain(|node, slot| is_live(node) && holds(slot));
        self.chosen.retain(|slot, nodes| {
            nodes.retain(holds);
            is_live(slot) && !nodes.is_empty()
        });
        self.chosen_slot.retain(|node, _| is_live(node));
        self.first_named.retain(|root, _| is_live(root));
        self.changed.retain(holds);
        self.is_changed.retain(&is_live);
    }
}

impl ScriptedDom {
    pub fn assigned_slot_of(&self, node: NodeId) -> Option<NodeId> {
        self.slots.slot_of(node)
    }

    pub fn assigned_nodes_of(&self, slot: NodeId) -> Vec<NodeId> {
        self.assigned_nodes_slice(slot).unwrap_or_default().to_vec()
    }

    pub(crate) fn assigned_nodes_slice(&self, slot: NodeId) -> Option<&[NodeId]> {
        self.slots.assigned.get(&slot.raw()).map(Vec::as_slice)
    }

    pub fn flattened_slottables(&self, slot: NodeId) -> Vec<NodeId> {
        let mut found = Vec::new();
        let mut open = vec![slot];
        while let Some(node) = open.pop() {
            let is_slot = node == slot || self.is_slot_element(node);
            if !is_slot || self.containing_shadow_root_of(node).is_none() {
                if node != slot {
                    found.push(node);
                }
                continue;
            }
            match self.assigned_nodes_slice(node) {
                Some(nodes) => open.extend(nodes.iter().rev()),
                None => {
                    let kids = self.node(node).children.iter().rev();
                    open.extend(kids.filter(|kid| self.is_slottable(**kid)));
                },
            }
        }
        found
    }

    pub fn has_slot_changes(&self) -> bool {
        !self.slots.is_announced && !self.slots.changed.is_empty()
    }

    pub fn announce_slot_changes(&mut self) -> bool {
        let is_new = self.has_slot_changes();
        self.slots.is_announced |= is_new;
        is_new
    }

    pub fn take_slot_changes(&mut self) -> Vec<NodeId> {
        self.slots.is_announced = false;
        self.slots.is_changed.clear();
        std::mem::take(&mut self.slots.changed)
    }

    pub fn choose_slottables(&mut self, slot: NodeId, nodes: Vec<NodeId>) {
        let slots = &mut self.slots;
        for node in slots.chosen.remove(&slot.raw()).unwrap_or_default() {
            if slots.chosen_slot.get(&node.raw()) == Some(&slot) {
                slots.chosen_slot.remove(&node.raw());
            }
        }
        let (mut chosen, mut others) = (Vec::new(), Vec::new());
        for node in nodes {
            match slots.chosen_slot.insert(node.raw(), slot) {
                Some(before) if before == slot => continue,
                Some(before) => {
                    if let Some(held) = slots.chosen.get_mut(&before.raw()) {
                        held.retain(|held| *held != node);
                    }
                    if !others.contains(&before) {
                        others.push(before);
                    }
                },
                None => {},
            }
            chosen.push(node);
        }
        slots.chosen.insert(slot.raw(), chosen);
        match self.containing_shadow_root_of(slot) {
            Some(root) if !others.is_empty() => self.assign_tree(root),
            _ => self.assign_chosen(slot),
        }
        for other in others {
            self.assign_chosen(other);
        }
    }

    pub(crate) fn slots_after_insert(&mut self, parent: NodeId, added: &[NodeId]) {
        if self.shadow_hosts.is_empty() || added.is_empty() {
            return;
        }
        if let Some(root) = self.shadow_root_of(parent) {
            self.assign_added(root, parent, added);
        }
        let Some(root) = self.containing_shadow_root_of(parent) else {
            return;
        };
        self.signal_fallback(parent);
        if !self.slots_within(added).is_empty() {
            self.assign_tree(root);
        }
    }

    pub(crate) fn slots_after_remove(&mut self, parent: NodeId, removed: &[NodeId]) {
        if self.shadow_hosts.is_empty() || removed.is_empty() {
            return;
        }
        self.slots.release(removed);
        let Some(root) = self.containing_shadow_root_of(parent) else {
            return;
        };
        self.signal_fallback(parent);
        let gone = self.slots_within(removed);
        if gone.is_empty() {
            return;
        }
        self.assign_tree(root);
        for slot in gone {
            self.slots.set(slot, Vec::new());
        }
    }

    pub(crate) fn slots_after_move(&mut self, from: Option<NodeId>, parent: NodeId, child: NodeId) {
        if let Some(from) = from {
            self.slots_after_remove(from, &[child]);
        }
        self.slots_after_insert(parent, &[child]);
    }

    pub(crate) fn slots_after_attribute(&mut self, node: NodeId, name: &QualName) {
        if self.shadow_hosts.is_empty() || !name.ns.as_str().is_empty() {
            return;
        }
        match name.local.as_str() {
            "slot" => {
                let Some(host) = self.node(node).parent else {
                    return;
                };
                let Some(root) = self.shadow_root_of(host) else {
                    return;
                };
                if self.is_assigned_by_hand(root)
                    || self.slot_for(root, node) == self.assigned_slot_of(node)
                {
                    return;
                }
                self.slots.release(&[node]);
                self.assign_child(root, host, node);
                self.record_slotted(host);
            },
            "name" if self.is_slot_element(node) => {
                if let Some(root) = self.containing_shadow_root_of(node) {
                    self.assign_tree(root);
                }
            },
            _ => {},
        }
    }

    pub(crate) fn assign_tree(&mut self, root: NodeId) {
        let Some(data) = self.shadow_roots.get(&root.raw()) else {
            return;
        };
        let (host, mode) = (data.host, data.init.slot_assignment);
        let slots = self.slots_within(&[root]);
        let mut wanted = vec![Vec::new(); slots.len()];
        match mode {
            SlotAssignmentMode::Manual => {
                for (nodes, slot) in wanted.iter_mut().zip(&slots) {
                    *nodes = self.chosen_children(*slot, host);
                }
            },
            SlotAssignmentMode::Named => {
                let mut places = HashMap::new();
                for (place, slot) in slots.iter().enumerate() {
                    let name = self.own_attribute(*slot, "name");
                    places.entry(name.to_owned()).or_insert(place);
                }
                for child in &self.node(host).children {
                    if self.is_slottable(*child)
                        && let Some(place) = places.get(self.own_attribute(*child, "slot"))
                    {
                        wanted[*place].push(*child);
                    }
                }
                let first = places.into_iter().map(|(name, at)| (name, slots[at]));
                self.slots.first_named.insert(root.raw(), first.collect());
            },
        }
        let mut is_other = false;
        for (slot, nodes) in slots.into_iter().zip(wanted) {
            is_other |= self.slots.set(slot, nodes);
        }
        if is_other {
            self.record_slotted(host);
        }
    }

    fn assign_added(&mut self, root: NodeId, host: NodeId, added: &[NodeId]) {
        if self.is_assigned_by_hand(root) {
            let mut slots: Vec<NodeId> = Vec::new();
            for node in added {
                if let Some(slot) = self.slots.chosen_slot.get(&node.raw())
                    && !slots.contains(slot)
                {
                    slots.push(*slot);
                }
            }
            for slot in slots {
                self.assign_chosen(slot);
            }
        } else if let [child] = added {
            self.assign_child(root, host, *child);
        } else {
            self.assign_tree(root);
        }
    }

    fn assign_child(&mut self, root: NodeId, host: NodeId, child: NodeId) {
        let Some(slot) = self.slot_for(root, child) else {
            return;
        };
        let kids = &self.nodes[&host.raw()].children;
        let held = self.slots.assigned.entry(slot.raw()).or_default();
        if kids.last() == Some(&child) {
            held.push(child);
        } else {
            let slot_of = &self.slots.slot_of;
            let before = place_among(kids, child).and_then(|at| {
                let mut before = kids[..at].iter().rev();
                before.find(|kid| slot_of.get(&kid.raw()) == Some(&slot))
            });
            let at = before.and_then(|kid| place_among(held, *kid));
            held.insert(at.map_or(0, |at| at + 1), child);
        }
        self.slots.slot_of.insert(child.raw(), slot);
        self.slots.signal(slot);
    }

    fn assign_chosen(&mut self, slot: NodeId) {
        let Some(root) = self
            .is_live(slot)
            .then(|| self.containing_shadow_root_of(slot))
            .flatten()
            .filter(|root| self.is_assigned_by_hand(*root))
        else {
            return;
        };
        let host = self.shadow_roots[&root.raw()].host;
        let nodes = self.chosen_children(slot, host);
        if self.slots.set(slot, nodes) {
            self.record_slotted(host);
        }
    }

    fn chosen_children(&self, slot: NodeId, host: NodeId) -> Vec<NodeId> {
        let chosen = self.slots.chosen.get(&slot.raw()).into_iter().flatten();
        chosen
            .copied()
            .filter(|node| {
                self.slots.chosen_slot.get(&node.raw()) == Some(&slot)
                    && self.is_live(*node)
                    && self.node(*node).parent == Some(host)
                    && self.is_slottable(*node)
            })
            .collect()
    }

    fn slot_for(&mut self, root: NodeId, node: NodeId) -> Option<NodeId> {
        if !self.is_slottable(node) {
            return None;
        }
        if !self.slots.first_named.contains_key(&root.raw()) {
            let mut first = HashMap::new();
            for slot in self.slots_within(&[root]) {
                let name = self.own_attribute(slot, "name").to_owned();
                first.entry(name).or_insert(slot);
            }
            self.slots.first_named.insert(root.raw(), first);
        }
        let name = self.own_attribute(node, "slot");
        self.slots.first_named[&root.raw()].get(name).copied()
    }

    fn slots_within(&self, roots: &[NodeId]) -> Vec<NodeId> {
        let mut found = Vec::new();
        if !self.has_slot_elements() {
            return found;
        }
        let mut open: Vec<NodeId> = roots.iter().rev().copied().collect();
        while let Some(node) = open.pop() {
            if self.is_slot_element(node) {
                found.push(node);
            }
            open.extend(self.node(node).children.iter().rev());
        }
        found
    }

    fn signal_fallback(&mut self, parent: NodeId) {
        if self.is_slot_element(parent) && !self.slots.assigned.contains_key(&parent.raw()) {
            self.slots.signal(parent);
        }
    }

    fn record_slotted(&mut self, host: NodeId) {
        self.structure_epoch += 1;
        self.mutations
            .push(DomMutation::SubtreeReplaced { node: host });
    }

    fn is_assigned_by_hand(&self, root: NodeId) -> bool {
        self.shadow_roots
            .get(&root.raw())
            .is_some_and(|data| data.init.slot_assignment == SlotAssignmentMode::Manual)
    }

    fn is_slottable(&self, node: NodeId) -> bool {
        matches!(
            self.node(node).kind,
            NodeKind::Element | NodeKind::Text | NodeKind::CdataSection
        )
    }

    fn own_attribute(&self, node: NodeId, name: &str) -> &str {
        self.attribute(node, &Namespace::from(""), &LocalName::from(name))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
