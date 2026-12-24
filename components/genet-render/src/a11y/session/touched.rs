//! What a batch of changes touches among the retained nodes, and what it can't be patched in for.
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use document_session_api::DocumentA11yNodeId;
use layout_dom_api::{DomMutation, LayoutDom, NodeKind, flat_parent};

use super::A11ySession;
use super::reread::Placed;
use crate::a11y::attributes::{attr, html_tag, is_withheld, tag};
use crate::a11y::batch::{Batch, Refusal};
use crate::a11y::element::Around;
use crate::a11y::neutral_node_id;
use crate::a11y::pass::Pass;

pub(super) struct Touched<Id> {
    /// The retained nodes that are read again.
    pub(super) again: HashSet<DocumentA11yNodeId>,
    /// Those of them of which everything below is read again too.
    pub(super) anew: HashSet<DocumentA11yNodeId>,
    /// The parts that were put in, each with what it was put into.
    pub(super) roots: Vec<(Id, Id)>,
    /// What isn't where it was any more, or wasn't there.
    pub(super) uprooted: Vec<Id>,
    /// Whether nodes were put out of the page without a word about each.
    pub(super) refilled: bool,
}

fn in_native_table<D: LayoutDom>(dom: &D, node: D::NodeId) -> bool {
    let mut at = Some(node).filter(|n| dom.is_live(*n));
    while let Some(node) = at {
        if html_tag(dom, node) == Some("table") {
            return true;
        }
        at = dom.parent(node);
    }
    false
}

/// Whether what a node holds is shown somewhere else, or something else in its place.
fn in_shadow_tree<D: LayoutDom>(dom: &D, node: D::NodeId) -> bool {
    dom.has_shadow_trees()
        && dom.is_live(node)
        && (dom.shadow_root(node).is_some()
            || dom.kind(node) == NodeKind::ShadowRoot
            || tag(dom, node) == Some("slot"))
}

/// The outermost element around a node that hides it from assistive technology.
fn hidden_by<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<D::NodeId> {
    let mut hidden = None;
    let mut at = Some(node);
    while let Some(node) = at {
        if is_withheld(dom, node) {
            hidden = Some(node);
        }
        at = flat_parent(dom, node);
    }
    hidden
}

impl<Id: Copy + Eq + Hash> A11ySession<Id> {
    pub(super) fn touched<D: LayoutDom<NodeId = Id>>(
        &self,
        pass: &Pass<'_, D>,
        references: &HashMap<Id, Vec<Option<Id>>>,
        restyled: &HashSet<Id>,
        mutations: &[DomMutation<Id>],
        placed: &Placed,
    ) -> Result<Touched<Id>, Refusal> {
        let dom = pass.dom;
        let mut batch = Batch::classify(dom, mutations);
        let mut roots = self.entering_roots(dom, &mut batch)?;
        if batch.touched.iter().any(|node| in_native_table(dom, *node)) {
            return Err(Refusal::NativeTable);
        }
        if batch.refilled.iter().any(|node| in_shadow_tree(dom, *node)) {
            return Err(Refusal::ShadowTree);
        }
        let restyled = restyled.iter().copied();
        let restyled: Vec<_> = restyled
            .filter(|node| batch.was_there(dom, *node))
            .collect();
        batch.touched.extend(restyled);
        let came = self.boxes_that_came(pass, &batch);
        batch.touched.extend(came);
        let lost = placed.lost.iter().map(|id| self.nodes[id].found.dom);
        batch.touched.extend(lost);
        let labels = self.own_labels.symmetric_difference(&pass.names.own_labels);
        batch.touched.extend(labels);
        for (root, _) in &roots {
            // It can have come from elsewhere and be called something else here.
            batch.touched.push(*root);
            batch.touched.extend(pass.names.inside(*root, |_| true));
        }
        self.add_dependents(pass, references, &mut batch);
        let mut otherwise = self.read_otherwise(pass, &batch);
        otherwise.extend(&batch.refilled);
        let (again, anew) = self.chains(pass, &batch, &otherwise);
        batch.uprooted.extend(roots.iter().map(|(root, _)| *root));
        roots.retain(|(_, parent)| hidden_by(dom, *parent).is_none());
        Ok(Touched {
            again,
            anew,
            roots,
            uprooted: batch.uprooted,
            refilled: !batch.refilled.is_empty(),
        })
    }

    /// Adds what can say something else because a touched node does, or is called something else.
    fn add_dependents<D: LayoutDom<NodeId = Id>>(
        &self,
        pass: &Pass<'_, D>,
        references: &HashMap<Id, Vec<Option<Id>>>,
        batch: &mut Batch<Id>,
    ) {
        let dom = pass.dom;
        for (one, other) in [
            (&self.references, references),
            (references, &self.references),
        ] {
            for (referrer, targets) in one {
                if other.get(referrer) != Some(targets) {
                    batch.touched.push(*referrer);
                    batch.touched.extend(targets.iter().flatten());
                }
            }
        }
        // Which of a group is chosen decides whether the others have to be.
        let required = |radio: &Id| attr(dom, *radio, "required").is_some();
        let moved = !(batch.inserted.is_empty() && batch.uprooted.is_empty());
        if moved && pass.names.radios.iter().any(required) {
            batch.touched.extend(&pass.names.radios);
        }
        let mut referrers: HashMap<Id, Vec<Id>> = HashMap::new();
        for (referrer, targets) in references {
            for target in targets.iter().flatten() {
                referrers.entry(*target).or_default().push(*referrer);
            }
        }
        let (mut next, mut seen) = (0, HashSet::new());
        while let Some(touched) = batch.touched.get(next).copied() {
            next += 1;
            let mut at = Some(touched).filter(|node| dom.is_live(*node));
            while let Some(node) = at.filter(|node| seen.insert(*node)) {
                batch
                    .touched
                    .extend(referrers.remove(&node).unwrap_or_default());
                batch.touched.extend(pass.names.dependents(node));
                at = flat_parent(dom, node);
            }
        }
    }

    fn entering_roots<D: LayoutDom<NodeId = Id>>(
        &self,
        dom: &D,
        batch: &mut Batch<Id>,
    ) -> Result<Vec<(Id, Id)>, Refusal> {
        let mut roots = Vec::new();
        let live: Vec<_> = batch
            .inserted
            .iter()
            .copied()
            .filter(|n| dom.is_live(*n))
            .collect();
        for node in live {
            let Some(parent) = flat_parent(dom, node) else {
                continue;
            };
            if batch.inserted.contains(&parent) {
                continue;
            }
            batch.touched.push(parent);
            if dom.kind(node) != NodeKind::Element && !dom.kind(node).is_text() {
                continue;
            }
            if in_shadow_tree(dom, parent) || dom.assigned_slot(node).is_some() {
                return Err(Refusal::ShadowTree);
            }
            roots.push((node, parent));
        }
        Ok(roots)
    }

    /// The touched elements without a node of their own that have something else to read below them
    /// now.
    fn read_otherwise<D: LayoutDom<NodeId = Id>>(
        &self,
        pass: &Pass<'_, D>,
        batch: &Batch<Id>,
    ) -> HashSet<Id> {
        let dom = pass.dom;
        let (mut otherwise, mut seen) = (HashSet::new(), HashSet::new());
        for node in batch.touched.iter().copied() {
            if !batch.was_there(dom, node)
                || pass.projected(node)
                || self.nodes.contains_key(&neutral_node_id(dom, node))
            {
                continue;
            }
            let differs = match hidden_by(dom, node) {
                None => {
                    let within = pass.through(node, self.around(pass, node));
                    self.is_read_otherwise(pass, batch, node, within, &mut seen)
                },
                Some(hidden) => hidden == node && self.holds_any(dom, node),
            };
            if differs {
                otherwise.insert(node);
            }
        }
        otherwise
    }

    /// Whether anything below an element is still published.
    fn holds_any<D: LayoutDom<NodeId = Id>>(&self, dom: &D, node: Id) -> bool {
        dom.flat_children(node).any(|child| {
            self.nodes.contains_key(&neutral_node_id(dom, child)) || self.holds_any(dom, child)
        })
    }

    /// The elements that have a box now. Not all of them were restyled: an empty one has a box only
    /// while there is something else on its line.
    fn boxes_that_came<D: LayoutDom<NodeId = Id>>(
        &self,
        pass: &Pass<'_, D>,
        batch: &Batch<Id>,
    ) -> Vec<Id> {
        let dom = pass.dom;
        let elements = pass.names.elements.iter().copied();
        elements
            .filter(|node| {
                !self.nodes.contains_key(&neutral_node_id(dom, *node))
                    && pass.projected(*node)
                    && hidden_by(dom, *node).is_none()
                    && batch.root_of(dom, *node).is_none()
            })
            .collect()
    }

    /// Whether what lies below an element that isn't published is read otherwise than it was.
    fn is_read_otherwise<D: LayoutDom<NodeId = Id>>(
        &self,
        pass: &Pass<'_, D>,
        batch: &Batch<Id>,
        node: Id,
        within: Around,
        seen: &mut HashSet<Id>,
    ) -> bool {
        pass.dom.flat_children(node).any(|child| {
            if !pass.is_read(child) || batch.inserted.contains(&child) || !seen.insert(child) {
                return false;
            }
            let retained = self.nodes.get(&neutral_node_id(pass.dom, child));
            if pass.dom.kind(child).is_text() {
                return retained.is_some() != pass.is_word(child, within);
            }
            match retained {
                Some(retained) => retained.found.around != within,
                None => {
                    let within = pass.through(child, within);
                    self.is_read_otherwise(pass, batch, child, within, seen)
                },
            }
        })
    }

    /// What the published elements around a node mean for it.
    pub(super) fn around<D: LayoutDom<NodeId = Id>>(&self, pass: &Pass<'_, D>, node: Id) -> Around {
        let mut at = flat_parent(pass.dom, node);
        let mut between = Vec::new();
        while let Some(node) = at {
            if let Some(retained) = self.nodes.get(&neutral_node_id(pass.dom, node)) {
                let through = |within, node| pass.through(node, within);
                return between.into_iter().fold(retained.found.within, through);
            }
            between.push(node);
            at = flat_parent(pass.dom, node);
        }
        Around::default()
    }

    /// The retained nodes around each touched one, and those below which something came, went or
    /// means something else.
    fn chains<D: LayoutDom<NodeId = Id>>(
        &self,
        pass: &Pass<'_, D>,
        batch: &Batch<Id>,
        otherwise: &HashSet<Id>,
    ) -> (HashSet<DocumentA11yNodeId>, HashSet<DocumentA11yNodeId>) {
        let dom = pass.dom;
        let (mut again, mut anew) = (HashSet::new(), HashSet::new());
        let mut seen = HashSet::new();
        for start in batch.touched.iter().copied().filter(|n| dom.is_live(*n)) {
            let mut hidden = hidden_by(dom, start);
            let mut otherwise = otherwise.contains(&start);
            let mut at = Some(start);
            while let Some(node) = at {
                at = flat_parent(dom, node);
                if !seen.insert(node) && !otherwise {
                    break;
                }
                if batch.root_of(dom, node).is_some() {
                    continue;
                }
                let id = neutral_node_id(dom, node);
                let was = self.nodes.contains_key(&id);
                let is = hidden.is_none() && self.is_published(pass, node);
                hidden = hidden.filter(|hidden| *hidden != node);
                otherwise |= was != is;
                if was && is {
                    again.insert(id);
                    if std::mem::take(&mut otherwise) {
                        anew.insert(id);
                    }
                }
            }
        }
        (again, anew)
    }

    fn is_published<D: LayoutDom<NodeId = Id>>(&self, pass: &Pass<'_, D>, node: Id) -> bool {
        match pass.dom.kind(node) {
            NodeKind::Document | NodeKind::Element => pass.projected(node),
            kind => kind.is_text() && pass.is_word(node, self.around(pass, node)),
        }
    }
}
