// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! In-place application of source changes against a separate script-free tree.

use std::collections::{HashMap, HashSet};

use layout_dom_api::{
    DomMutation, LayoutDom, LayoutDomMut, LocalName, Namespace, NodeKind, QualName,
};

use crate::{NodeId, ScriptedDom};

/// Identity of an authored occurrence after transporting unchanged pieces
/// through the patch. These identifiers are meaningful only in one mount.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct PieceIdentity(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ElementOrigin {
    Written,
    Implied { anchor: usize },
    Unmapped,
}

#[derive(Default)]
pub struct ParsedSourceFacts {
    pub pieces: HashMap<NodeId, PieceIdentity>,
    pub elements: HashMap<NodeId, ElementOrigin>,
}

pub struct ParsedRevision {
    pub dom: ScriptedDom,
    pub facts: ParsedSourceFacts,
}

#[derive(Default)]
pub struct ScriptChanges {
    moved_or_removed: HashSet<NodeId>,
    replaced_children: HashSet<NodeId>,
    fields: HashSet<(NodeId, Field)>,
}

pub(crate) struct ReconcileObservation {
    nodes: HashSet<NodeId>,
    changes: ScriptChanges,
}

impl ScriptedDom {
    #[inline]
    pub(crate) fn record_source_sensitive_mutation(&mut self, mutation: DomMutation<NodeId>) {
        if let Some(observation) = &mut self.reconcile_observation {
            let source = match &mutation {
                DomMutation::Moved { node, .. }
                | DomMutation::Removed { node, .. }
                | DomMutation::SubtreeReplaced { node }
                | DomMutation::AttributeChanged { node, .. }
                | DomMutation::CharacterDataChanged { node } => Some(*node),
                _ => None,
            };
            if source.is_some_and(|node| observation.nodes.contains(&node)) {
                observation.changes.observe(&mutation);
            }
        }
        self.mutations.push(mutation);
    }
}

impl ScriptChanges {
    fn merge(&mut self, other: Self) {
        self.moved_or_removed.extend(other.moved_or_removed);
        self.replaced_children.extend(other.replaced_children);
        self.fields.extend(other.fields);
    }

    /// Supply only author-external mutation facts. Parser construction and
    /// reconcile's own writes must not feed this stream.
    pub fn observe(&mut self, mutation: &DomMutation<NodeId>) {
        match mutation {
            DomMutation::Moved { node, .. } | DomMutation::Removed { node, .. } => {
                self.moved_or_removed.insert(*node);
            },
            DomMutation::SubtreeReplaced { node } => {
                self.replaced_children.insert(*node);
            },
            DomMutation::AttributeChanged { node, name, .. } => {
                self.fields.insert((*node, Field::Attribute(name.clone())));
            },
            DomMutation::CharacterDataChanged { node } => {
                self.fields.insert((*node, Field::Text));
            },
            _ => {},
        }
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum Field {
    Attribute(QualName),
    Text,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Difference {
    Remove {
        previous: NodeId,
    },
    Move {
        previous: NodeId,
        parent: NodeId,
        before: Option<NodeId>,
    },
    Insert {
        parent: NodeId,
        before: Option<NodeId>,
        kind: NodeKind,
        name: Option<QualName>,
        source: String,
    },
    Attribute {
        previous: NodeId,
        name: QualName,
        value: Option<String>,
    },
    Text {
        previous: NodeId,
        value: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SkipReason {
    ImpliedElement,
    Unmapped,
    ScriptMovedOrRemoved,
    ScriptChangedField,
    ScriptReplacedChildren,
    LiveTargetGone,
}

#[derive(Default, Debug)]
pub struct ReconcileReport {
    pub applied: Vec<Difference>,
    pub skipped: Vec<(Difference, SkipReason)>,
    /// Script elements that must stay inert. The runtime enters these in its
    /// already-started set before running the mutation checkpoint.
    pub inert_scripts: HashSet<NodeId>,
    /// Changed declaration attributes; the session refreshes their bindings
    /// only after the corresponding live write was admitted.
    pub binding_changes: Vec<(NodeId, String)>,
    /// Inserted/moved scope roots and changed `data-handlers` owners whose
    /// descendants may resolve an authored declaration differently.
    pub binding_scopes: Vec<NodeId>,
}

pub struct SourceReconciler {
    previous: ParsedRevision,
    live: HashMap<NodeId, NodeId>,
    changes: ScriptChanges,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PredictionMismatch;

impl SourceReconciler {
    pub fn new(previous: ParsedRevision, live: HashMap<NodeId, NodeId>) -> Self {
        Self {
            previous,
            live,
            changes: ScriptChanges::default(),
        }
    }

    pub fn script_changes(&mut self) -> &mut ScriptChanges {
        &mut self.changes
    }

    pub fn live_counterparts(&self) -> &HashMap<NodeId, NodeId> {
        &self.live
    }

    /// Parsing scripts can write before the steady-state observer is mounted.
    /// Seed known fields and moves from the original parse-to-live relation.
    pub fn mark_initialized_drift(&mut self, live: &ScriptedDom) {
        let original = &self.previous.dom;
        for (&parsed, &node) in &self.live {
            if original
                .parent(parsed)
                .and_then(|parent| self.live.get(&parent))
                .copied()
                != live.parent(node)
                && original.parent(parsed).is_some()
            {
                self.changes.moved_or_removed.insert(node);
            }
            if original.text(parsed) != live.text(node) {
                self.changes.fields.insert((node, Field::Text));
            }
            for attr in original.attributes(parsed) {
                if live.attribute(node, &attr.name.ns, &attr.name.local) != Some(attr.value) {
                    self.changes
                        .fields
                        .insert((node, Field::Attribute(attr.name.clone())));
                }
            }
            for attr in live.attributes(node) {
                if original
                    .attribute(parsed, &attr.name.ns, &attr.name.local)
                    .is_none()
                {
                    self.changes
                        .fields
                        .insert((node, Field::Attribute(attr.name.clone())));
                }
            }
        }
    }

    /// Capture writes at the arena's mutation source, before any reader drains
    /// the journal. Reconcile temporarily suspends this observation itself.
    pub fn observe_live(&self, dom: &mut ScriptedDom) {
        dom.reconcile_observation = Some(ReconcileObservation {
            nodes: self.live.values().copied().collect(),
            changes: ScriptChanges::default(),
        });
    }

    /// Form the same diff used for a visual edit, a typed edit or undo. The
    /// `previous`, `parent` and `before` ids all belong to the previous parse.
    pub fn differences(&self, candidate: &ParsedRevision) -> Vec<Difference> {
        self.plan(candidate)
            .into_iter()
            .map(|operation| operation.difference)
            .collect()
    }

    pub fn apply(
        &mut self,
        candidate: ParsedRevision,
        live_dom: &mut ScriptedDom,
        prediction: Option<&[Difference]>,
        mut before_remove: impl FnMut(&mut ScriptedDom, NodeId),
    ) -> Result<ReconcileReport, PredictionMismatch> {
        let matched = match_revisions(&self.previous, &candidate);
        let operations = diff(&self.previous.dom, &candidate.dom, &matched);
        if prediction
            .is_some_and(|expected| !operations.iter().map(|op| &op.difference).eq(expected))
        {
            return Err(PredictionMismatch);
        }
        let observation = live_dom.reconcile_observation.take();
        let restore_observation = observation.is_some();
        if let Some(observation) = observation {
            self.changes.merge(observation.changes);
        }
        let mut next_live = matched
            .iter()
            .filter_map(|(&next, old)| Some((next, *self.live.get(old)?)))
            .collect();
        let mut report = ReconcileReport::default();
        for operation in operations {
            if let Err(reason) = self.apply_operation(
                &candidate,
                live_dom,
                &operation,
                &matched,
                &mut next_live,
                &mut report,
                &mut before_remove,
            ) {
                report.skipped.push((operation.difference, reason));
            } else {
                report.applied.push(operation.difference);
            }
        }
        self.previous = candidate;
        self.live = next_live;
        if restore_observation {
            self.observe_live(live_dom);
        }
        Ok(report)
    }

    fn plan(&self, candidate: &ParsedRevision) -> Vec<Operation> {
        diff(
            &self.previous.dom,
            &candidate.dom,
            &match_revisions(&self.previous, candidate),
        )
    }

    fn target(
        &self,
        live: &ScriptedDom,
        previous: NodeId,
        field: Option<Field>,
    ) -> Result<NodeId, SkipReason> {
        match self.previous.facts.elements.get(&previous) {
            Some(ElementOrigin::Implied { .. }) => return Err(SkipReason::ImpliedElement),
            Some(ElementOrigin::Unmapped) => return Err(SkipReason::Unmapped),
            _ => {},
        }
        let id = *self.live.get(&previous).ok_or(SkipReason::LiveTargetGone)?;
        if self.changes.moved_or_removed.contains(&id) {
            return Err(SkipReason::ScriptMovedOrRemoved);
        }
        if !live.is_live(id) {
            return Err(SkipReason::LiveTargetGone);
        }
        if !live.is_connected(id) && self.previous.dom.is_connected(previous) {
            return Err(SkipReason::ScriptMovedOrRemoved);
        }
        if field.is_some_and(|field| self.changes.fields.contains(&(id, field))) {
            return Err(SkipReason::ScriptChangedField);
        }
        let live_parent = self
            .previous
            .dom
            .parent(previous)
            .and_then(|parent| self.live.get(&parent))
            .copied();
        if live_parent.is_some() && live.parent(id) != live_parent {
            return Err(SkipReason::ScriptMovedOrRemoved);
        }
        Ok(id)
    }

    fn insertion(
        &self,
        live: &ScriptedDom,
        parent: NodeId,
        before: Option<NodeId>,
    ) -> Result<(NodeId, Option<NodeId>), SkipReason> {
        let parent = self.target(live, parent, None)?;
        if self.changes.replaced_children.contains(&parent) {
            return Err(SkipReason::ScriptReplacedChildren);
        }
        let before = before
            .map(|reference| {
                let id = *self
                    .live
                    .get(&reference)
                    .ok_or(SkipReason::LiveTargetGone)?;
                if self.changes.moved_or_removed.contains(&id) {
                    return Err(SkipReason::ScriptMovedOrRemoved);
                }
                if !live.is_live(id) {
                    return Err(SkipReason::LiveTargetGone);
                }
                Ok(id)
            })
            .transpose()?;
        if before.is_some_and(|reference| live.parent(reference) != Some(parent)) {
            return Err(SkipReason::ScriptMovedOrRemoved);
        }
        Ok((parent, before))
    }

    fn apply_operation(
        &self,
        candidate: &ParsedRevision,
        live: &mut ScriptedDom,
        operation: &Operation,
        matched: &HashMap<NodeId, NodeId>,
        next_live: &mut HashMap<NodeId, NodeId>,
        report: &mut ReconcileReport,
        before_remove: &mut impl FnMut(&mut ScriptedDom, NodeId),
    ) -> Result<(), SkipReason> {
        match &operation.difference {
            Difference::Remove { previous } => {
                let node = self.target(live, *previous, None)?;
                before_remove(live, node);
                if live.is_live(node) {
                    LayoutDomMut::remove(live, node);
                }
            },
            Difference::Move {
                previous,
                parent,
                before,
            } => {
                let node = self.target(live, *previous, None)?;
                let (parent, before) =
                    self.ordered_insertion(live, *parent, *before, operation, next_live)?;
                live.move_before(parent, node, before);
                report.binding_scopes.push(node);
            },
            Difference::Insert { parent, before, .. } => {
                let (parent, before) =
                    self.ordered_insertion(live, *parent, *before, operation, next_live)?;
                let new = operation.candidate.expect("insert names a candidate node");
                let mut reusable = HashMap::new();
                let parsed = &candidate.dom;
                let mut children = vec![new];
                while let Some(node) = children.pop() {
                    if let Some(&previous) = matched.get(&node) {
                        let target = self.target(live, previous, None)?;
                        let mut ancestor = Some(parent);
                        while let Some(id) = ancestor {
                            if id == target {
                                return Err(SkipReason::ScriptMovedOrRemoved);
                            }
                            ancestor = live.parent(id).or_else(|| live.shadow_host(id));
                        }
                        reusable.insert(node, target);
                    } else {
                        children.extend(parsed.dom_children(node));
                        for branch in [parsed.shadow_root(node), parsed.template_contents(node)]
                            .into_iter()
                            .flatten()
                        {
                            children.extend(parsed.dom_children(branch));
                        }
                    }
                }
                let node = clone_subtree(
                    &candidate.dom,
                    new,
                    live,
                    &reusable,
                    next_live,
                    &mut report.inert_scripts,
                )?;
                live.insert_before(parent, node, before);
                report.binding_scopes.push(node);
            },
            Difference::Attribute {
                previous,
                name,
                value,
            } => {
                let node = self.target(live, *previous, Some(Field::Attribute(name.clone())))?;
                if let Some(value) = value {
                    live.set_attribute(node, name.clone(), value);
                } else {
                    live.remove_attribute(node, name.clone());
                }
                mark_script(live, node, &mut report.inert_scripts);
                if name.ns.as_str().is_empty()
                    && (name.local.as_str() == "data-handlers"
                        || name.local.as_str().starts_with("data-on-")
                        || name.local.as_str().starts_with("data-oncapture-"))
                {
                    if name.local.as_str() == "data-handlers" {
                        report.binding_scopes.push(node);
                    }
                    report
                        .binding_changes
                        .push((node, name.local.as_str().into()));
                }
            },
            Difference::Text { previous, value } => {
                let node = self.target(live, *previous, Some(Field::Text))?;
                live.set_text(node, value);
                if let Some(parent) = live.parent(node) {
                    mark_script(live, parent, &mut report.inert_scripts);
                }
            },
        }
        Ok(())
    }

    fn ordered_insertion(
        &self,
        live: &ScriptedDom,
        parent: NodeId,
        before: Option<NodeId>,
        operation: &Operation,
        next_live: &HashMap<NodeId, NodeId>,
    ) -> Result<(NodeId, Option<NodeId>), SkipReason> {
        let (parent, before) = self.insertion(live, parent, before)?;
        let inserted = operation
            .before_inserted
            .and_then(|new| next_live.get(&new))
            .copied();
        Ok((
            parent,
            inserted
                .filter(|child| live.parent(*child) == Some(parent))
                .or(before),
        ))
    }
}

struct Operation {
    difference: Difference,
    candidate: Option<NodeId>,
    before_inserted: Option<NodeId>,
}

impl From<Difference> for Operation {
    fn from(difference: Difference) -> Self {
        Self {
            difference,
            candidate: None,
            before_inserted: None,
        }
    }
}

mod matching;
#[cfg(test)]
mod tests;
use matching::{clone_subtree, diff, mark_script, match_revisions};
