use super::{FragmentId, FragmentTree, StaticPositionSource};
use crate::id_hash::{IdMap, IdSet};
use crate::{BoxId, FragmentationContextId, PhysicalOffset};

impl FragmentTree {
    pub fn insert_subtree(
        &mut self,
        parent: Option<FragmentId>,
        after: Option<FragmentId>,
        containing_fragment: Option<FragmentId>,
        source: &Self,
        source_root: FragmentId,
    ) -> Option<FragmentId> {
        if parent.is_some_and(|parent| self.get(parent).is_none())
            || containing_fragment.is_some_and(|containing| self.get(containing).is_none())
            || after.is_some_and(|after| self.get(after).is_none_or(|f| f.parent != parent))
        {
            return None;
        }
        let (incoming, incoming_boxes) = source.self_contained(source_root)?;
        if incoming_boxes.iter().any(|box_id| {
            self.by_box.contains_key(box_id) || self.static_positions.contains_key(box_id)
        }) {
            return None;
        }

        let at = match (after, parent) {
            (Some(after), _) => {
                self.descendants_of(after)
                    .iter()
                    .map(|id| self.slots[id])
                    .max()
                    .expect("a live anchor is its own descendant")
                    + 1
            },
            (None, Some(parent)) => self.slots[&parent] + 1,
            (None, None) => 0,
        };
        let identifiers = incoming
            .iter()
            .map(|id| (*id, self.allocate_fragment_id()))
            .collect::<IdMap<_, _>>();
        let imported = incoming.iter().map(|id| {
            let mut fragment = source.get(*id).expect("a live source fragment").clone();
            fragment.id = identifiers[id];
            if *id == source_root {
                fragment.parent = parent;
                fragment.containing_fragment = containing_fragment;
            } else {
                fragment.parent = fragment.parent.map(|p| identifiers[&p]);
                fragment.containing_fragment =
                    fragment.containing_fragment.map(|c| identifiers[&c]);
            }
            fragment
        });
        let tail = self.fragments.split_off(at);
        self.fragments.extend(imported);
        self.fragments.extend(tail);
        let tail = self.ids.split_off(at);
        self.ids.extend(incoming.iter().map(|id| identifiers[id]));
        self.ids.extend(tail);

        self.reslot_from(at);
        for fragment in &self.fragments[at..at + incoming.len()] {
            self.by_box
                .entry(fragment.box_id)
                .or_default()
                .push(fragment.id);
            if fragment.id != identifiers[&source_root] {
                let parent = fragment.parent.expect("a checked descendant has a parent");
                self.children.entry(parent).or_default().push(fragment.id);
            }
        }
        self.attach_child(parent, identifiers[&source_root]);

        self.grid_geometry
            .copy_from(&source.grid_geometry, &incoming_boxes);
        for position in source.static_positions.values() {
            if incoming_boxes.contains(&position.box_id) {
                let mut position = *position;
                if let StaticPositionSource::Fragment(from) = position.source {
                    position.source = StaticPositionSource::Fragment(identifiers[&from]);
                }
                self.static_positions.insert(position.box_id, position);
            }
        }
        self.overflow_dirty = true;
        #[cfg(any(debug_assertions, test))]
        self.assert_invariants();
        Some(identifiers[&source_root])
    }

    /// Copies everything below `source_root` onto `onto`, moved by `offset`.
    pub fn graft_children(
        &mut self,
        onto: FragmentId,
        source: &Self,
        source_root: FragmentId,
        offset: PhysicalOffset,
    ) -> bool {
        if self.get(onto).is_none() {
            return false;
        }
        let incoming = source.subtree_ids(source_root);
        let incoming_boxes = incoming
            .iter()
            .filter_map(|id| source.get(*id))
            .map(|fragment| fragment.box_id)
            .collect::<IdSet<_>>();
        let owned = incoming_boxes
            .iter()
            .map(|box_id| source.by_box.get(box_id).map_or(0, Vec::len))
            .sum::<usize>();
        if incoming.is_empty() || owned != incoming.len() {
            return false;
        }
        let mut identifiers = IdMap::with_capacity_and_hasher(incoming.len(), Default::default());
        identifiers.insert(source_root, onto);
        for id in incoming.iter().filter(|id| **id != source_root) {
            let mut fragment = source.get(*id).expect("a live source fragment").clone();
            fragment.translate(offset);
            let mapped = |id: Option<FragmentId>| id.map(|id| identifiers[&id]);
            let (parent, containing) = (fragment.parent, fragment.containing_fragment);
            let inside =
                |id: Option<FragmentId>| id.is_some_and(|id| identifiers.contains_key(&id));
            if !inside(parent) || !inside(containing) || fragment.fragmentainer.is_some() {
                return false;
            }
            let (parent, containing) = (mapped(parent), mapped(containing));
            identifiers.insert(*id, self.push(fragment, parent, containing));
        }
        let root_box = source.get(source_root).expect("a live root").box_id;
        for box_id in incoming_boxes.iter().filter(|id| **id != root_box) {
            if let Some(position) = source.static_positions.get(box_id) {
                let mut position = *position;
                let StaticPositionSource::Fragment(from) = position.source else {
                    return false;
                };
                let Some(from) = identifiers.get(&from) else {
                    return false;
                };
                position.source = StaticPositionSource::Fragment(*from);
                self.static_positions.insert(*box_id, position);
            }
        }
        self.grid_geometry
            .copy_from(&source.grid_geometry, &incoming_boxes);
        self.overflow_dirty = true;
        true
    }

    pub fn remove_subtree(&mut self, root: FragmentId) -> bool {
        let Some((retired, retired_boxes)) = self.removable(root) else {
            return false;
        };
        let first = retired
            .iter()
            .map(|id| self.slots[id])
            .min()
            .expect("the root is retired");
        let parent = self.get(root).and_then(|fragment| fragment.parent);
        self.detach_child(parent, root);
        self.fragments
            .retain(|fragment| !retired.contains(&fragment.id));
        self.ids.retain(|id| !retired.contains(id));
        for id in &retired {
            self.slots.remove(id);
            self.children.remove(id);
        }
        for box_id in &retired_boxes {
            self.by_box.remove(box_id);
        }
        self.reslot_from(first);
        self.static_positions
            .retain(|box_id, _| !retired_boxes.contains(box_id));
        self.grid_geometry.forget(&retired_boxes);
        self.overflow_dirty = true;
        #[cfg(any(debug_assertions, test))]
        self.assert_invariants();
        true
    }
}

impl FragmentTree {
    pub fn can_remove_subtree(&self, root: FragmentId) -> bool {
        self.removable(root).is_some()
    }

    pub fn is_self_contained_subtree(&self, root: FragmentId) -> bool {
        self.self_contained(root).is_some()
    }

    fn removable(&self, root: FragmentId) -> Option<(IdSet<FragmentId>, IdSet<BoxId>)> {
        self.get(root)?;
        let retired = self.descendants_of(root).into_iter().collect::<IdSet<_>>();
        let retired_boxes = retired
            .iter()
            .map(|id| self.get(*id).expect("a live retired fragment").box_id)
            .collect::<IdSet<BoxId>>();
        let crosses_edge = retired_boxes
            .iter()
            .any(|box_id| self.by_box[box_id].iter().any(|id| !retired.contains(id)))
            || self.fragments.iter().any(|fragment| {
                !retired.contains(&fragment.id)
                    && fragment
                        .containing_fragment
                        .is_some_and(|c| retired.contains(&c))
            })
            || self.static_positions.values().any(|position| {
                !retired_boxes.contains(&position.box_id)
                    && matches!(position.source, StaticPositionSource::Fragment(from) if retired.contains(&from))
            });
        (!crosses_edge).then_some((retired, retired_boxes))
    }

    fn self_contained(&self, root: FragmentId) -> Option<(Vec<FragmentId>, IdSet<BoxId>)> {
        self.get(root)?;
        let incoming = self.subtree_ids(root);
        let incoming_set = incoming.iter().copied().collect::<IdSet<_>>();
        let incoming_boxes = incoming
            .iter()
            .map(|id| self.get(*id).expect("a live fragment").box_id)
            .collect::<IdSet<_>>();
        let contained = incoming_boxes.iter().all(|box_id| {
            self.by_box[box_id]
                .iter()
                .all(|id| incoming_set.contains(id))
        }) && incoming.iter().all(|id| {
            let fragment = self.get(*id).expect("a live fragment");
            fragment.fragmentation_context == FragmentationContextId::INITIAL
                && fragment.fragmentainer.is_none()
                && (*id == root
                    || (fragment.parent.is_some_and(|p| incoming_set.contains(&p))
                        && fragment
                            .containing_fragment
                            .is_none_or(|c| incoming_set.contains(&c))))
        }) && static_sources_stay_inside(self, &incoming_boxes, &incoming_set);
        contained.then_some((incoming, incoming_boxes))
    }

    pub(super) fn reslot_from(&mut self, start: usize) {
        for (slot, id) in self.ids.iter().enumerate().skip(start) {
            self.slots.insert(*id, slot);
        }
    }
}

fn static_sources_stay_inside(
    source: &FragmentTree,
    incoming_boxes: &IdSet<BoxId>,
    incoming: &IdSet<FragmentId>,
) -> bool {
    source.static_positions.values().all(|position| {
        let StaticPositionSource::Fragment(from) = position.source else {
            return true;
        };
        incoming_boxes.contains(&position.box_id) == incoming.contains(&from)
    })
}

#[cfg(test)]
mod tests;
