use std::collections::HashSet;

use layout_dom_api::LayoutDom;
use markup5ever::ns;

use crate::{CustomElementState, Node, NodeId, NodeKind, ReactionCandidate, ScriptedDom};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ElementRegistry {
    #[default]
    Global,
    Null,
    KeptNull,
    Scoped(u32),
}

impl ElementRegistry {
    pub(crate) fn inherited(self) -> Self {
        if self == Self::KeptNull {
            Self::Null
        } else {
            self
        }
    }

    pub(crate) fn seen(self, is_inert: bool) -> Self {
        if self == Self::Global && is_inert {
            Self::Null
        } else {
            self.inherited()
        }
    }

    pub fn copied(self, from_inert: bool, to_inert: bool, fallback: Option<Self>) -> Self {
        if self == Self::KeptNull || self.seen(from_inert) != Self::Null {
            return self;
        }
        fallback.unwrap_or(if to_inert { Self::Global } else { Self::Null })
    }
}

#[derive(Default)]
pub(crate) struct Registries {
    are_used: bool,
    documents: HashSet<(NodeId, u32)>,
}

impl Registries {
    pub(crate) fn hand_over(&self, destination: &mut Self) {
        destination.are_used |= self.are_used;
    }

    pub(crate) fn forget_dead(&mut self, is_live: impl Fn(NodeId) -> bool) {
        self.documents.retain(|(document, _)| is_live(*document));
    }
}

impl Node {
    pub(crate) fn keeps_null_registry(&self) -> bool {
        self.name.as_ref().is_some_and(|name| name.ns == ns!(html))
            && self.attrs.iter().any(|entry| {
                entry.name.ns == ns!() && &*entry.name.local == "customelementregistry"
            })
    }
}

impl ScriptedDom {
    pub fn registry(&self, id: NodeId) -> ElementRegistry {
        let holds = |node: &&Node| {
            matches!(
                node.kind,
                NodeKind::Element | NodeKind::ShadowRoot | NodeKind::Document
            )
        };
        self.nodes
            .get(&id.raw())
            .filter(holds)
            .map_or(ElementRegistry::Null, |node| node.registry)
    }

    pub fn set_registry(&mut self, id: NodeId, registry: ElementRegistry) {
        if let Some(node) = self.nodes.get_mut(&id.raw()) {
            node.registry = registry;
            self.registries.are_used |= registry != ElementRegistry::Global;
        }
    }

    pub(crate) fn set_declarative_registry(&mut self, root: NodeId, keeps_null: bool) {
        let document = self.document_around(root);
        self.set_registry(
            root,
            match document.map(|document| self.registry(document)) {
                _ if keeps_null => ElementRegistry::KeptNull,
                Some(registry @ ElementRegistry::Scoped(_)) => registry,
                _ => ElementRegistry::Global,
            },
        );
    }

    pub(crate) fn uses_registries(&self) -> bool {
        self.registries.are_used
    }

    pub fn registry_for_children(&self, parent: NodeId) -> ElementRegistry {
        if self.kind(parent) == NodeKind::DocumentFragment {
            ElementRegistry::Global
        } else {
            self.registry(parent).inherited()
        }
    }

    pub fn inherit_registries(&mut self, root: NodeId, given: ElementRegistry) {
        let given = given.inherited();
        if given == ElementRegistry::Global && !self.uses_registries() {
            return;
        }
        let mut waiting = vec![(root, given)];
        while let Some((id, given)) = waiting.pop() {
            let mut own = given;
            if self.kind(id) == NodeKind::Element {
                if self.registry(id) == ElementRegistry::KeptNull {
                    own = ElementRegistry::Null;
                } else {
                    self.set_registry(id, given);
                }
            }
            waiting.extend(self.node(id).children.iter().map(|&child| (child, own)));
        }
    }

    pub fn settle_adopted_registries(&mut self, root: NodeId, was_inert: bool) {
        if !self.uses_registries() {
            return;
        }
        for id in self.shadow_including(root, |_| true) {
            let node = self.node(id);
            let is_shadow = node.kind == NodeKind::ShadowRoot;
            if !is_shadow && node.kind != NodeKind::Element
                || node.registry == ElementRegistry::KeptNull
                || node.registry.seen(was_inert) != ElementRegistry::Null
            {
                continue;
            }
            let parent = node.parent.filter(|_| !is_shadow);
            let given = parent.map_or(ElementRegistry::Global, |parent| {
                self.registry_for_children(parent)
            });
            self.set_registry(
                id,
                if given == ElementRegistry::Global {
                    given
                } else {
                    ElementRegistry::Null
                },
            );
        }
    }

    pub fn initialize_registry(
        &mut self,
        root: NodeId,
        registry: ElementRegistry,
        is_inert: bool,
    ) -> (Vec<NodeId>, bool) {
        let holds_root = matches!(self.kind(root), NodeKind::Document | NodeKind::ShadowRoot);
        if holds_root && self.registry(root).seen(is_inert) == ElementRegistry::Null {
            self.set_registry(root, registry);
        }
        let mut waiting = vec![root];
        let (mut found, mut has_changed) = (Vec::new(), false);
        while let Some(id) = waiting.pop() {
            if self.kind(id) == NodeKind::Element {
                if self.registry(id).seen(is_inert) == ElementRegistry::Null {
                    self.set_registry(id, registry);
                    has_changed = true;
                }
                if self.registry(id) == registry && self.may_be_upgraded(id) {
                    found.push(id);
                }
            }
            waiting.extend(self.node(id).children.iter().rev().copied());
        }
        (found, has_changed)
    }

    pub fn use_registry(&mut self, document: NodeId, registry: ElementRegistry) {
        if let ElementRegistry::Scoped(registry) = registry
            && self.registries.documents.insert((document, registry))
        {
            self.reaction_candidates
                .push(ReactionCandidate::RegistryUsed { document, registry });
        }
    }

    pub(crate) fn may_be_upgraded(&self, id: NodeId) -> bool {
        self.custom_element_state(id) == CustomElementState::Undefined
            && matches!(
                self.registry(id),
                ElementRegistry::Global | ElementRegistry::Scoped(_)
            )
    }
}

#[cfg(test)]
mod tests;
