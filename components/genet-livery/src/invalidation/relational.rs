use layout_dom_api::{DomMutation, LayoutDom};
use livery::selector::RelationalDependency;

use super::{MutationDependency, StructureKind};
use crate::{InteractionStates, SelectorTree, StyleSet};

pub(super) struct RelationalHints<'a, D: LayoutDom> {
    tree: SelectorTree<'a, D>,
    dependencies: &'a [RelationalDependency],
}

impl<'a, D: LayoutDom> RelationalHints<'a, D> {
    pub(super) fn new(
        dom: &'a D,
        style_set: &'a StyleSet,
        states: &'a InteractionStates<D::NodeId>,
    ) -> Self {
        Self {
            tree: SelectorTree::for_roots(dom, states, &[], false),
            dependencies: style_set.relational_dependencies(),
        }
    }

    pub(super) fn collect(
        &self,
        mutation: &DomMutation<D::NodeId>,
        dependency: &MutationDependency<D::NodeId>,
        affected: impl FnMut(D::NodeId),
    ) {
        if self.dependencies.is_empty() {
            return;
        }
        let dom = self.tree.dom();
        match (dependency, mutation) {
            (
                MutationDependency::Element(node),
                DomMutation::AttributeChanged {
                    node: changed,
                    name,
                    old_value,
                },
            ) if node == changed => {
                let value = dom.attribute(*node, &name.ns, &name.local);
                self.anchors(*node, affected, |dependency| {
                    dependency.reads_attribute_change(&name.local, old_value.as_deref(), value)
                });
            },
            (
                MutationDependency::Element(node)
                | MutationDependency::SemanticOwner(node)
                | MutationDependency::Tree(node),
                _,
            ) => self.collect_state(*node, affected),
            (
                MutationDependency::Structure {
                    kind: StructureKind::Text,
                    boundary,
                    ..
                },
                _,
            ) => self.anchors(*boundary, affected, RelationalDependency::reads_text),
            (MutationDependency::Structure { boundary, .. }, _) => {
                self.structure(*boundary, affected);
            },
            (MutationDependency::Removed(_), _) => {},
        }
    }

    pub(super) fn collect_state(&self, node: D::NodeId, affected: impl FnMut(D::NodeId)) {
        self.anchors(node, affected, RelationalDependency::reads_state);
    }

    fn structure(&self, boundary: D::NodeId, mut affected: impl FnMut(D::NodeId)) {
        if self
            .dependencies
            .iter()
            .any(RelationalDependency::leads_to_siblings)
        {
            affected(boundary);
        }
        self.anchors(boundary, affected, |_| true);
    }

    fn anchors(
        &self,
        node: D::NodeId,
        mut affected: impl FnMut(D::NodeId),
        reads: impl Fn(&RelationalDependency) -> bool,
    ) {
        let dependencies = self
            .dependencies
            .iter()
            .filter(|dependency| reads(dependency))
            .collect::<Vec<_>>();
        let dom = self.tree.dom();
        if dependencies.is_empty() || !dom.is_live(node) {
            return;
        }
        let may_anchor = |id, as_sibling: bool| {
            self.tree.element(id).is_some_and(|element| {
                dependencies.iter().any(|dependency| {
                    dependency.leads_to_siblings() == as_sibling && dependency.may_anchor(&element)
                })
            })
        };
        let through_siblings = dependencies
            .iter()
            .any(|dependency| dependency.leads_to_siblings());
        let mut current = Some(node);
        while let Some(id) = current {
            if may_anchor(id, false) {
                affected(id);
            }
            if through_siblings {
                let mut sibling = dom.prev_sibling(id);
                while let Some(id) = sibling {
                    if may_anchor(id, true) {
                        affected(id);
                    }
                    sibling = dom.prev_sibling(id);
                }
            }
            current = dom.parent(id).or_else(|| dom.shadow_host(id));
        }
    }
}
