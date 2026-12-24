//! What a batch of changes touches among the retained nodes, and what it can't be patched in for.
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use document_session_api::DocumentA11yNodeId;
use layout_dom_api::{DomMutation, LayoutDom, NodeKind, flat_parent};

use super::A11ySession;
use super::reread::Placed;
use crate::a11y::attributes::{aria_true, html_tag};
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
    pub(super) uprooted: Vec<Id>,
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

fn tag<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<&str> {
    dom.element_name(node).map(|name| &*name.local)
}

/// The outermost element around a node that hides it from assistive technology.
fn hidden_by<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<D::NodeId> {
    let mut hidden = None;
    let mut at = Some(node);
    while let Some(node) = at {
        if aria_true(dom, node, "aria-hidden") {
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
        let mut batch = Batch::classify(dom, mutations)?;
        self.check_references(dom, references, &batch)?;
        let mut roots = self.entering_roots(dom, &mut batch)?;
        if batch.touched.iter().any(|node| in_native_table(dom, *node)) {
            return Err(Refusal::NativeTable);
        }
        let otherwise = self.restyled(pass, &mut batch, restyled);
        let came = self.boxes_that_came(pass, &batch);
        batch.touched.extend(came);
        let lost = placed.lost.iter().map(|id| self.nodes[id].found.dom);
        batch.touched.extend(lost);
        let labels = self.own_labels.symmetric_difference(&pass.names.own_labels);
        batch.touched.extend(labels);
        let targets: HashSet<Id> = references.values().flatten().flatten().copied().collect();
        let (again, anew) = self.chains(pass, &batch, &otherwise, &targets)?;
        roots.retain(|(_, parent)| hidden_by(dom, *parent).is_none());
        Ok(Touched {
            again,
            anew,
            roots,
            uprooted: batch.uprooted,
        })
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
            if dom.has_shadow_trees()
                && (dom.shadow_root(parent).is_some()
                    || tag(dom, parent) == Some("slot")
                    || dom.assigned_slot(node).is_some())
            {
                return Err(Refusal::ShadowTree);
            }
            roots.push((node, parent));
        }
        Ok(roots)
    }

    /// Adds what was restyled, and says which of the touched elements without a node of their own
    /// have something else to read below them now.
    fn restyled<D: LayoutDom<NodeId = Id>>(
        &self,
        pass: &Pass<'_, D>,
        batch: &mut Batch<Id>,
        restyled: &HashSet<Id>,
    ) -> HashSet<Id> {
        let dom = pass.dom;
        let was_there = |node: &Id| {
            dom.is_live(*node)
                && dom.kind(*node) == NodeKind::Element
                && batch.root_of(dom, *node).is_none()
        };
        let restyled: Vec<_> = restyled.iter().copied().filter(was_there).collect();
        let mut touched: Vec<_> = batch.touched.iter().copied().filter(was_there).collect();
        touched.extend(&restyled);
        batch.touched.extend(restyled);
        let (mut otherwise, mut seen) = (HashSet::new(), HashSet::new());
        for node in touched {
            if pass.projected(node) || self.nodes.contains_key(&neutral_node_id(dom, node)) {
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
        targets: &HashSet<Id>,
    ) -> Result<(HashSet<DocumentA11yNodeId>, HashSet<DocumentA11yNodeId>), Refusal> {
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
                if tag(dom, node) == Some("label") {
                    return Err(Refusal::ChangeInsideLabel);
                }
                if targets.contains(&node) {
                    return Err(Refusal::ChangeInsideReferencedNode);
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
        Ok((again, anew))
    }

    fn is_published<D: LayoutDom<NodeId = Id>>(&self, pass: &Pass<'_, D>, node: Id) -> bool {
        match pass.dom.kind(node) {
            NodeKind::Document | NodeKind::Element => pass.projected(node),
            kind => kind.is_text() && pass.is_word(node, self.around(pass, node)),
        }
    }

    fn check_references<D: LayoutDom<NodeId = Id>>(
        &self,
        dom: &D,
        references: &HashMap<Id, Vec<Option<Id>>>,
        batch: &Batch<Id>,
    ) -> Result<(), Refusal> {
        for (referrer, targets) in references {
            let root = batch.root_of(dom, *referrer);
            match self.references.get(referrer) {
                Some(previous) if previous != targets => return Err(Refusal::ReferenceChanged),
                None if root.is_none() => return Err(Refusal::ReferenceChanged),
                _ => {},
            }
            let mut named = targets.iter().flatten();
            if named.any(|target| batch.root_of(dom, *target) != root) {
                return Err(Refusal::ReferenceLeavesSubtree);
            }
        }
        for (referrer, targets) in &self.references {
            if !references.contains_key(referrer)
                && targets.iter().flatten().any(|t| dom.is_live(*t))
            {
                return Err(Refusal::RemovedReferenceToKeptNode);
            }
        }
        Ok(())
    }
}
