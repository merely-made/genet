use super::{NodeId, ScriptedDom};
use layout_dom_api::NodeKind;
use markup5ever::ns;

#[derive(Default)]
pub(super) struct Candidates {
    pending: Vec<NodeId>,
    processed: bool,
}

impl ScriptedDom {
    pub fn autofocus_candidates(&self) -> &[NodeId] {
        &self.autofocus.pending
    }

    pub fn finish_autofocus(&mut self, processed: bool) {
        self.autofocus.pending.clear();
        self.autofocus.processed |= processed;
    }

    pub(super) fn prune_autofocus(&mut self) {
        if !self.autofocus.pending.is_empty() {
            let mut pending = std::mem::take(&mut self.autofocus.pending);
            pending.retain(|&id| self.tree_root(id) == Some(self.root));
            self.autofocus.pending = pending;
        }
    }

    fn is_autofocus_candidate(&self, id: NodeId) -> bool {
        let node = self.node(id);
        node.name
            .as_ref()
            .is_some_and(|name| name.ns == ns!(html) || name.ns == ns!(svg))
            && node
                .attrs
                .iter()
                .any(|attr| attr.name.ns == ns!() && attr.name.local.as_str() == "autofocus")
    }

    pub(super) fn connect_autofocus(&mut self, root: NodeId) {
        if self.autofocus.processed || self.node(root).kind != NodeKind::Element {
            return;
        }
        if self.node(root).children.is_empty() && self.shadow_root_of(root).is_none() {
            if self.is_autofocus_candidate(root) && self.tree_root(root) == Some(self.root) {
                self.autofocus.pending.push(root);
            }
            return;
        }
        if self.tree_root(root) != Some(self.root) {
            return;
        }
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if self.is_autofocus_candidate(id) {
                self.autofocus.pending.push(id);
            }
            stack.extend(self.node(id).children.iter().rev().copied());
            stack.extend(self.shadow_root_of(id));
        }
    }
}
