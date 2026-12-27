use std::collections::HashSet;

use crate::{NodeId, NodeKind, ScriptedDom};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SubtreeTransferError {
    MissingNode,
    AttachedRoot,
    UnsupportedNode,
    AssociatedState,
    PendingSourceWork,
    DestinationCollision,
    InvalidTree,
    EpochExhausted,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Origin {
    Child,
    ShadowRoot,
    TemplateContents,
    Attribute(NodeId),
}

impl ScriptedDom {
    pub fn preflight_subtree_transfer_to(
        &self,
        destination: &Self,
        root: NodeId,
    ) -> Result<Vec<NodeId>, SubtreeTransferError> {
        use SubtreeTransferError as Error;
        let root_node = self.nodes.get(&root.raw()).ok_or(Error::MissingNode)?;
        let root_parent = root_node.parent;
        if self.observed_group.is_some() {
            return Err(Error::PendingSourceWork);
        }
        self.structure_epoch
            .checked_add(
                if root_parent.is_some() || root_node.attribute_owner.is_some() {
                    2
                } else {
                    1
                },
            )
            .ok_or(Error::EpochExhausted)?;
        destination
            .structure_epoch
            .checked_add(1)
            .ok_or(Error::EpochExhausted)?;
        let mut ancestry = HashSet::new();
        let mut cursor = root;
        while let Some(parent) = self
            .nodes
            .get(&cursor.raw())
            .ok_or(Error::MissingNode)?
            .parent
        {
            if !ancestry.insert(cursor) {
                return Err(Error::InvalidTree);
            }
            let parent_node = self.nodes.get(&parent.raw()).ok_or(Error::MissingNode)?;
            if parent_node
                .children
                .iter()
                .filter(|&&child| child == cursor)
                .count()
                != 1
            {
                return Err(Error::InvalidTree);
            }
            cursor = parent;
        }
        if matches!(
            self.nodes[&root.raw()].kind,
            NodeKind::Document | NodeKind::ShadowRoot
        ) {
            return Err(Error::UnsupportedNode);
        }
        let mut members = Vec::new();
        let mut seen = HashSet::new();
        let mut pending = vec![(root, root_parent, Origin::Child)];
        while let Some((id, parent, origin)) = pending.pop() {
            let key = id.raw();
            if !seen.insert(key) {
                return Err(Error::InvalidTree);
            }
            let node = self.nodes.get(&key).ok_or(Error::MissingNode)?;
            if node.parent != parent {
                return Err(Error::InvalidTree);
            }
            match origin {
                Origin::Child => {
                    if matches!(node.kind, NodeKind::Document | NodeKind::ShadowRoot) {
                        return Err(Error::UnsupportedNode);
                    }
                },
                Origin::ShadowRoot => {
                    if node.kind != NodeKind::ShadowRoot {
                        return Err(Error::AssociatedState);
                    }
                },
                Origin::TemplateContents => {
                    if node.kind != NodeKind::DocumentFragment {
                        return Err(Error::AssociatedState);
                    }
                },
                Origin::Attribute(owner) => {
                    if node.kind != NodeKind::Attribute || node.attribute_owner != Some(owner) {
                        return Err(Error::AssociatedState);
                    }
                },
            }
            if self.template_document == Some(id) {
                return Err(Error::UnsupportedNode);
            }
            if self.parser_holds(id) {
                return Err(Error::PendingSourceWork);
            }
            if destination.nodes.contains_key(&key) {
                return Err(Error::DestinationCollision);
            }
            members.push(id);
            pending.extend(
                node.children
                    .iter()
                    .rev()
                    .map(|&child| (child, Some(id), Origin::Child)),
            );
            pending.extend(
                self.materialized_attributes(id)
                    .map(|attr| (attr, None, Origin::Attribute(id))),
            );
            if let Some(&shadow) = self.shadow_hosts.get(&key) {
                pending.push((shadow, None, Origin::ShadowRoot));
            }
            if let Some(&contents) = self.template_contents.get(&key) {
                pending.push((contents, None, Origin::TemplateContents));
            }
        }
        let inside = |id: &NodeId| seen.contains(&id.raw());
        for (key, data) in &self.shadow_roots {
            if seen.contains(key) != inside(&data.host) {
                return Err(Error::AssociatedState);
            }
            if seen.contains(key) {
                continue;
            }
            if data
                .manual
                .iter()
                .chain(data.slots.iter())
                .any(|(slot, nodes)| inside(slot) || nodes.iter().any(inside))
            {
                return Err(Error::AssociatedState);
            }
        }
        for (key, host) in &self.shadow_hosts {
            if seen.contains(key) != inside(host) {
                return Err(Error::AssociatedState);
            }
        }
        for (key, slot) in &self.assigned_slots {
            if seen.contains(key) != inside(slot) {
                return Err(Error::AssociatedState);
            }
        }
        for (key, nodes) in &self.slot_assignments {
            let slot_in = seen.contains(key);
            if nodes.iter().any(|id| inside(id) != slot_in) {
                return Err(Error::AssociatedState);
            }
        }
        for (key, contents) in &self.template_contents {
            if seen.contains(key) != inside(contents) {
                return Err(Error::AssociatedState);
            }
        }
        Ok(members)
    }

    pub fn transfer_detached_subtree_preserving_mutations_to(
        &mut self,
        destination: &mut Self,
        root: NodeId,
    ) -> Result<Vec<NodeId>, SubtreeTransferError> {
        let pending = std::mem::take(&mut self.mutations);
        let result = self.transfer_detached_subtree_to(destination, root);
        self.mutations = pending;
        result
    }

    pub fn transfer_detached_subtree_to(
        &mut self,
        destination: &mut Self,
        root: NodeId,
    ) -> Result<Vec<NodeId>, SubtreeTransferError> {
        use SubtreeTransferError as Error;

        let root_node = self.nodes.get(&root.raw()).ok_or(Error::MissingNode)?;
        if root_node.parent.is_some() || root_node.attribute_owner.is_some() {
            return Err(Error::AttachedRoot);
        }
        if self.observed_group.is_some() || !self.observed.is_empty() || !self.mutations.is_empty()
        {
            return Err(Error::PendingSourceWork);
        }
        let source_epoch = self
            .structure_epoch
            .checked_add(1)
            .ok_or(Error::EpochExhausted)?;
        let destination_epoch = destination
            .structure_epoch
            .checked_add(1)
            .ok_or(Error::EpochExhausted)?;
        let members = self.preflight_subtree_transfer_to(destination, root)?;

        destination.nodes.reserve(members.len());
        for id in &members {
            let node = self
                .nodes
                .remove(&id.raw())
                .expect("preflight checked every member");
            self.element_index.take_out(*id, &node);
            destination.element_index.add(*id, &node);
            destination.nodes.insert(id.raw(), node);
        }
        self.move_associated_state_to(destination, &members);
        for id in &members {
            if id.origin_arena_id() != destination.arena_id() {
                destination.record_imported_arena(id.origin_arena_id());
            }
        }
        self.structure_epoch = source_epoch;
        destination.structure_epoch = destination_epoch;
        Ok(members)
    }
}

impl ScriptedDom {
    fn move_associated_state_to(&mut self, destination: &mut Self, members: &[NodeId]) {
        let moving: HashSet<u64> = members.iter().map(|id| id.raw()).collect();
        self.retain_held_nodes(|id| !moving.contains(&id.raw()));
        destination
            .style_owners
            .follow(&mut self.style_owners, &moving);
        let mut owner = None;
        for id in members {
            let key = id.raw();
            if self.checked_radios.remove(id) {
                destination.checked_radios.insert(*id);
            }
            self.own_controls.hand_over(*id, &mut destination.own_controls);
            if let Some(data) = self.shadow_roots.remove(&key) {
                destination.shadow_roots.insert(key, data);
            }
            if let Some(root) = self.shadow_hosts.remove(&key) {
                destination.shadow_hosts.insert(key, root);
            }
            if let Some(slot) = self.assigned_slots.remove(&key) {
                destination.assigned_slots.insert(key, slot);
            }
            if let Some(nodes) = self.slot_assignments.remove(&key) {
                destination.slot_assignments.insert(key, nodes);
            }
            if let Some(contents) = self.template_contents.remove(&key) {
                destination.template_contents.insert(key, contents);
            }
            if self.template_content_owners.remove(&key).is_some() {
                let document = *owner.get_or_insert_with(|| destination.template_owner_document());
                destination.template_content_owners.insert(key, document);
            }
        }
        let (moved, kept): (Vec<NodeId>, Vec<NodeId>) = self
            .slot_changes
            .drain(..)
            .partition(|id| moving.contains(&id.raw()));
        self.slot_changes = kept;
        destination.slot_changes.extend(moved);
        let (moved, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.details_changes)
            .into_iter()
            .partition(|(details, _)| moving.contains(&details.raw()));
        self.details_changes = kept;
        destination.details_changes.extend(moved);
        self.move_reaction_candidates_to(destination, &moving);
        self.registries.hand_over(&mut destination.registries);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_dom_api::{LayoutDom, LayoutDomMut};

    #[test]
    fn preflight_checks_parent_consistency_and_reserves_removal_epoch() {
        let mut source = ScriptedDom::new();
        let target = ScriptedDom::new();
        let node = source.create_text("attached");
        let parent = source.document();
        source.append_child(parent, node);
        source
            .nodes
            .get_mut(&parent.raw())
            .unwrap()
            .children
            .push(node);
        assert_eq!(
            source.preflight_subtree_transfer_to(&target, node),
            Err(SubtreeTransferError::InvalidTree)
        );
        source.nodes.get_mut(&parent.raw()).unwrap().children.pop();
        source.structure_epoch = u64::MAX - 1;
        assert_eq!(
            source.preflight_subtree_transfer_to(&target, node),
            Err(SubtreeTransferError::EpochExhausted)
        );
        assert_eq!(source.parent(node), Some(parent));
        assert_eq!(source.structure_epoch, u64::MAX - 1);
    }
}
