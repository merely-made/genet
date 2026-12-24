//! Reads the touched nodes again and keeps account of what that changes.
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use document_session_api::{DocumentA11yNode, DocumentA11yNodeId, DocumentA11ySet};
use layout_dom_api::{LayoutDom, flat_parent};

use super::touched::Touched;
use super::{A11ySession, A11yUpdate, Retained};
use crate::a11y::batch::Refusal;
use crate::a11y::element::Around;
use crate::a11y::neutral_node_id;
use crate::a11y::pass::{AncestorScroll, Found, Pass};
use crate::a11y::sets::Places;

#[derive(Default)]
struct Changes {
    /// The nodes that weren't published before.
    fresh: HashSet<DocumentA11yNodeId>,
    /// What the nodes said that were read anew with all that is around them.
    before: HashMap<DocumentA11yNodeId, DocumentA11yNode>,
    /// What the nodes said that were taken out and not read again yet.
    taken: HashMap<DocumentA11yNodeId, DocumentA11yNode>,
    changed: HashSet<DocumentA11yNodeId>,
    moved: Vec<DocumentA11yNodeId>,
    removed: Vec<DocumentA11yNodeId>,
}

impl Changes {
    /// Whether a node was read together with all that is around it.
    fn has_read(&self, id: &DocumentA11yNodeId) -> bool {
        self.fresh.contains(id) || self.before.contains_key(id)
    }
}

/// Whether a node is in the page. `there` knows some that are.
fn is_there<D: LayoutDom>(dom: &D, node: D::NodeId, there: &mut HashSet<D::NodeId>) -> bool
where
    D::NodeId: Copy + Eq + Hash,
{
    let mut around = Vec::new();
    let mut at = Some(node);
    while let Some(node) = at.filter(|node| !there.contains(node)) {
        around.push(node);
        at = flat_parent(dom, node);
    }
    if at.is_some() {
        there.extend(around);
    }
    at.is_some()
}

type Readings = HashMap<DocumentA11yNodeId, (DocumentA11yNode, Around)>;

/// What laying the page out again did to the retained nodes.
#[derive(Default)]
pub(super) struct Placed {
    moved: Vec<DocumentA11yNodeId>,
    /// Those without a box now. Not all of them were restyled.
    pub(super) lost: Vec<DocumentA11yNodeId>,
}

impl<Id: Copy + Eq + Hash> A11ySession<Id> {
    /// Notes where the retained nodes are now.
    pub(super) fn place_again<D: LayoutDom<NodeId = Id>>(&mut self, pass: &Pass<'_, D>) -> Placed {
        let mut placed = Placed::default();
        for (id, retained) in &mut self.nodes {
            let Found { dom, scroll, .. } = retained.found;
            if !pass.dom.is_live(dom) {
                continue;
            }
            let bounds = pass.bounds(dom, scroll);
            if bounds.is_none() && *id != self.root {
                placed.lost.push(*id);
            }
            if bounds != retained.node.bounds {
                placed.moved.push(*id);
                retained.node.bounds = bounds;
            }
        }
        placed
    }

    pub(super) fn read_again<D: LayoutDom<NodeId = Id>>(
        &mut self,
        pass: &Pass<'_, D>,
        touched: Touched<Id>,
        placed: Placed,
    ) -> Result<A11yUpdate, Refusal> {
        let mut changes = Changes {
            moved: placed.moved,
            ..Changes::default()
        };
        let mut there = HashSet::from([pass.dom.document()]);
        self.nodes.retain(|id, retained| {
            let node = retained.found.dom;
            let kept = pass.dom.is_live(node)
                && (!touched.refilled || is_there(pass.dom, node, &mut there));
            if !kept {
                changes.removed.push(*id);
            }
            kept
        });
        for node in touched.uprooted {
            if pass.dom.is_live(node) {
                self.take(pass.dom, node, &mut changes);
            }
        }
        let readings = self.readings(pass, &touched.again);
        let anew = self.outermost(touched.anew, &readings);
        // What moved from one of them to another is still a child of the one it left.
        for root in &anew {
            self.take_below(*root, &mut changes);
        }
        for root in &anew {
            self.read_below(pass, *root, &readings, &mut changes);
        }
        self.insert(pass, touched.roots, &anew, &mut changes);
        let taken = std::mem::take(&mut changes.taken);
        changes.removed.extend(taken.into_keys());
        let kept = |id: &DocumentA11yNodeId| self.nodes.contains_key(id) && !changes.has_read(id);
        if placed.lost.iter().any(kept) {
            return Err(Refusal::ProjectionChanged);
        }
        self.refresh(pass, readings, &mut changes);
        self.recount(pass, &touched.again, &mut changes);
        Ok(self.update_of(changes))
    }

    /// Takes out a node and all that is in it.
    fn take<D: LayoutDom<NodeId = Id>>(&mut self, dom: &D, node: Id, changes: &mut Changes) {
        let id = neutral_node_id(dom, node);
        if let Some(retained) = self.nodes.remove(&id) {
            changes.taken.insert(id, retained.node);
        }
        for child in dom.flat_children(node) {
            self.take(dom, child, changes);
        }
    }

    fn take_below(&mut self, root: DocumentA11yNodeId, changes: &mut Changes) {
        let root = self.nodes.get(&root);
        let mut pending = root.map_or_else(Vec::new, |root| root.node.children.clone());
        while let Some(id) = pending.pop() {
            if let Some(retained) = self.nodes.remove(&id) {
                pending.extend(&retained.node.children);
                changes.taken.insert(id, retained.node);
            }
        }
    }

    /// Takes over what was just read.
    fn put(&mut self, nodes: Vec<DocumentA11yNode>, found: Vec<Found<Id>>, changes: &mut Changes) {
        for (node, found) in nodes.into_iter().zip(found) {
            if let Some(before) = changes.taken.remove(&node.id) {
                changes.before.insert(node.id, before);
            } else {
                changes.fresh.insert(node.id);
            }
            self.nodes.insert(node.id, Retained::new(node, found));
        }
    }

    /// The nodes in `again` and those that had or have the focus, as they are now.
    fn readings<D: LayoutDom<NodeId = Id>>(
        &self,
        pass: &Pass<'_, D>,
        again: &HashSet<DocumentA11yNodeId>,
    ) -> Readings {
        let focus = [self.focus, pass.focus].into_iter().flatten();
        let focus = focus
            .filter(|node| pass.dom.is_live(*node))
            .map(|node| neutral_node_id(pass.dom, node))
            .filter(|id| !again.contains(id));
        let ids: HashSet<_> = focus.chain(again.iter().copied()).collect();
        ids.into_iter()
            .filter_map(|id| {
                let Found {
                    dom,
                    scroll,
                    around,
                    ..
                } = self.nodes.get(&id)?.found;
                Some((id, pass.read(dom, scroll, around)?))
            })
            .collect()
    }

    /// The outermost of the nodes below which everything is read anew: those in `anew` and those
    /// that mean something else now for what is in them.
    fn outermost(
        &self,
        mut anew: HashSet<DocumentA11yNodeId>,
        readings: &Readings,
    ) -> HashSet<DocumentA11yNodeId> {
        let differs = |id: &DocumentA11yNodeId, within: Around| {
            let retained = self.nodes.get(id);
            retained.is_some_and(|retained| retained.found.within != within)
        };
        let others = readings
            .iter()
            .filter(|(id, (_, within))| differs(id, *within));
        anew.extend(others.map(|(id, _)| *id));
        let above = |id: DocumentA11yNodeId| self.nodes.get(&id).and_then(|node| node.node.parent);
        let inside = |id: DocumentA11yNodeId| {
            std::iter::successors(above(id), |id| above(*id)).any(|id| anew.contains(&id))
        };
        anew.iter().copied().filter(|id| !inside(*id)).collect()
    }

    fn read_below<D: LayoutDom<NodeId = Id>>(
        &mut self,
        pass: &Pass<'_, D>,
        root: DocumentA11yNodeId,
        readings: &Readings,
        changes: &mut Changes,
    ) {
        let (Some(retained), Some((_, within))) = (self.nodes.get_mut(&root), readings.get(&root))
        else {
            return;
        };
        retained.found.within = *within;
        let Found { dom, scroll, .. } = retained.found;
        let scroll = scroll.including(pass.own_scroll(dom));
        let (mut nodes, mut found) = (Vec::new(), Vec::new());
        for child in pass.dom.flat_children(dom) {
            pass.walk(child, (scroll, *within), Some(root), &mut nodes, &mut found);
        }
        self.put(nodes, found, changes);
    }

    /// Reads what was put in, where nothing around it was read anew as a whole.
    fn insert<D: LayoutDom<NodeId = Id>>(
        &mut self,
        pass: &Pass<'_, D>,
        roots: Vec<(Id, Id)>,
        anew: &HashSet<DocumentA11yNodeId>,
        changes: &mut Changes,
    ) {
        let above = |node: Id| flat_parent(pass.dom, node);
        for (root, parent) in roots {
            let mut around = std::iter::successors(Some(parent), |node| above(*node));
            if around.any(|node| anew.contains(&neutral_node_id(pass.dom, node))) {
                continue;
            }
            let (owner, scroll) = self.place(pass, parent);
            let around = self.around(pass, root);
            let (mut nodes, mut found) = (Vec::new(), Vec::new());
            pass.walk(root, (scroll, around), Some(owner), &mut nodes, &mut found);
            self.put(nodes, found, changes);
        }
    }

    /// Takes over the readings, and brings the others up to date in what changes without them.
    fn refresh<D: LayoutDom<NodeId = Id>>(
        &mut self,
        pass: &Pass<'_, D>,
        readings: Readings,
        changes: &mut Changes,
    ) {
        for (id, (read, _)) in readings {
            let Some(retained) = self.nodes.get_mut(&id) else {
                continue;
            };
            if changes.has_read(&id) {
                continue;
            }
            let Found { dom, within, .. } = retained.found;
            let old = &retained.node;
            retained.authored = read.set;
            let read = DocumentA11yNode {
                parent: old.parent,
                children: pass.children(dom, within),
                set: old.set,
                relations: old.relations.clone(),
                bounds: old.bounds,
                ..read
            };
            if read != *old {
                changes.changed.insert(id);
                retained.node = read;
            }
        }
        let mut relations = pass.names.relations(|id| self.nodes.contains_key(&id));
        let related = relations.keys().copied().collect();
        for id in std::mem::replace(&mut self.related, related).union(&self.related) {
            let Some(retained) = self.nodes.get_mut(id) else {
                continue;
            };
            let relations = relations.remove(id).unwrap_or_default();
            if relations != retained.node.relations {
                changes.changed.insert(*id);
                retained.node.relations = relations;
            }
        }
    }

    /// Counts the items again of the nodes in `again` and of all that were just read.
    fn recount<D: LayoutDom<NodeId = Id>>(
        &mut self,
        pass: &Pass<'_, D>,
        again: &HashSet<DocumentA11yNodeId>,
        changes: &mut Changes,
    ) {
        let mut places = Places::default();
        let get = |id| {
            let retained = self.nodes.get(&id)?;
            Some((&retained.node, retained.authored))
        };
        let mut sets: HashMap<_, _> = HashMap::new();
        let read = changes.fresh.iter().chain(changes.before.keys());
        for id in again.iter().chain(read) {
            if let Some((node, authored)) = get(*id) {
                sets.insert(*id, authored);
                places.count(node, &get);
            }
        }
        let authored = |id| self.nodes.get(&id).map(|retained| retained.authored);
        let radios = pass.names.radio_places(authored);
        for (id, set) in places.items.into_iter().chain(radios) {
            let held = sets.get(&id).copied();
            let DocumentA11ySet { holds, .. } = held.unwrap_or(self.nodes[&id].node.set);
            sets.insert(id, DocumentA11ySet { holds, ..set });
        }
        for (id, holds) in places.holders {
            sets.entry(id).or_insert(self.nodes[&id].node.set).holds = holds;
        }
        for (id, set) in sets {
            let Some(retained) = self.nodes.get_mut(&id) else {
                continue;
            };
            if retained.node.set != set {
                retained.node.set = set;
                if !changes.has_read(&id) {
                    changes.changed.insert(id);
                }
            }
        }
    }

    fn update_of(&self, changes: Changes) -> A11yUpdate {
        let Changes {
            fresh,
            before,
            mut changed,
            mut moved,
            removed,
            ..
        } = changes;
        for (id, before) in before {
            let now = &self.nodes[&id].node;
            let elsewhere = before.bounds != now.bounds;
            let there = DocumentA11yNode {
                bounds: now.bounds,
                ..before
            };
            if there != *now {
                changed.insert(id);
                continue;
            }
            changed.remove(&id);
            if elsewhere && !moved.contains(&id) {
                moved.push(id);
            }
        }
        changed.retain(|id| !fresh.contains(id));
        moved.retain(|id| !changed.contains(id) && self.nodes.contains_key(id));
        A11yUpdate::Patched {
            added: fresh.into_iter().collect(),
            moved,
            changed: changed.into_iter().collect(),
            removed,
        }
    }

    fn place<D: LayoutDom<NodeId = Id>>(
        &self,
        pass: &Pass<'_, D>,
        parent: Id,
    ) -> (DocumentA11yNodeId, AncestorScroll) {
        let mut owner = None;
        let mut scroll = AncestorScroll::default();
        let mut at = Some(parent);
        while let Some(node) = at {
            let id = neutral_node_id(pass.dom, node);
            if owner.is_none() && self.nodes.contains_key(&id) {
                owner = Some(id);
            }
            scroll = scroll.including(pass.own_scroll(node));
            at = flat_parent(pass.dom, node);
        }
        (owner.unwrap_or(self.root), scroll)
    }
}
