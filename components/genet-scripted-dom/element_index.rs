use std::collections::HashMap;

use markup5ever::{LocalName, ns};

use crate::{Node, NodeId, NodeKind, ScriptedDom};

type Holders = HashMap<String, Vec<NodeId>>;

#[derive(Default)]
pub(crate) struct ElementIndex {
    ids: Holders,
    names: Holders,
    open_details: Holders,
    frames: usize,
    slots: usize,
}

fn html_name(node: &Node) -> Option<&str> {
    let name = node.name.as_ref()?;
    (node.kind == NodeKind::Element && name.ns == ns!(html)).then_some(name.local.as_str())
}

fn names_a_window_property(node: &Node) -> bool {
    matches!(html_name(node), Some("embed" | "form" | "img" | "object"))
}

fn own_key<'a>(node: &'a Node, local: &str) -> Option<&'a str> {
    node.attrs
        .iter()
        .find(|entry| entry.name.ns == ns!() && entry.name.local.as_str() == local)
        .map(|entry| entry.value.as_str())
}

pub(crate) fn is_open_details(node: &Node) -> bool {
    html_name(node) == Some("details") && own_key(node, "open").is_some()
}

fn group_key(node: &Node) -> Option<&str> {
    is_open_details(node)
        .then(|| own_key(node, "name"))
        .flatten()
}

fn hold(holders: &mut Holders, key: Option<&str>, id: NodeId) {
    let Some(key) = key.filter(|key| !key.is_empty()) else {
        return;
    };
    match holders.get_mut(key) {
        Some(ids) => ids.push(id),
        None => {
            holders.insert(key.to_owned(), vec![id]);
        },
    }
}

fn release(holders: &mut Holders, key: Option<&str>, id: NodeId) {
    let Some(ids) = key.and_then(|key| holders.get_mut(key)) else {
        return;
    };
    if let Some(at) = ids.iter().rposition(|held| *held == id) {
        ids.swap_remove(at);
    }
    if ids.is_empty() {
        holders.remove(key.unwrap_or_default());
    }
}

impl ElementIndex {
    pub(crate) fn add(&mut self, id: NodeId, node: &Node) {
        if node.kind != NodeKind::Element {
            return;
        }
        hold(&mut self.ids, own_key(node, "id"), id);
        if names_a_window_property(node) {
            hold(&mut self.names, own_key(node, "name"), id);
        }
        hold(&mut self.open_details, group_key(node), id);
        match html_name(node) {
            Some("iframe") => self.frames += 1,
            Some("slot") => self.slots += 1,
            _ => {},
        }
    }

    pub(crate) fn take_out(&mut self, id: NodeId, node: &Node) {
        if node.kind != NodeKind::Element {
            return;
        }
        release(&mut self.ids, own_key(node, "id"), id);
        if names_a_window_property(node) {
            release(&mut self.names, own_key(node, "name"), id);
        }
        release(&mut self.open_details, group_key(node), id);
        match html_name(node) {
            Some("iframe") => self.frames -= 1,
            Some("slot") => self.slots -= 1,
            _ => {},
        }
    }
}

impl ScriptedDom {
    pub(crate) fn index_attribute(
        &mut self,
        element: NodeId,
        local: &LocalName,
        old: Option<&str>,
        new: Option<&str>,
    ) {
        let node = &self.nodes[&element.raw()];
        let (holders, old, new) = match local.as_str() {
            "id" => (&mut self.element_index.ids, old, new),
            "name" if names_a_window_property(node) => (&mut self.element_index.names, old, new),
            "name" if is_open_details(node) => (&mut self.element_index.open_details, old, new),
            "open" if html_name(node) == Some("details") && old.is_none() != new.is_none() => {
                let name = own_key(node, "name");
                let holders = &mut self.element_index.open_details;
                (
                    holders,
                    name.filter(|_| old.is_some()),
                    name.filter(|_| new.is_some()),
                )
            },
            _ => return,
        };
        release(holders, old, element);
        hold(holders, new, element);
    }

    pub(crate) fn open_details(&self, name: &str) -> impl Iterator<Item = NodeId> + '_ {
        let holders = self.element_index.open_details.get(name);
        holders.into_iter().flatten().copied()
    }

    pub(crate) fn shared_details_names(&self) -> Vec<Vec<NodeId>> {
        let groups = self.element_index.open_details.values();
        groups.filter(|group| group.len() > 1).cloned().collect()
    }

    pub fn has_frame_elements(&self) -> bool {
        self.element_index.frames > 0
    }

    pub(crate) fn has_slot_elements(&self) -> bool {
        self.element_index.slots > 0
    }

    pub fn element_by_id(&self, root: NodeId, key: &str) -> Option<NodeId> {
        let mut inside = self
            .element_index
            .ids
            .get(key)?
            .iter()
            .copied()
            .filter(|id| self.is_under(root, *id));
        let only = inside.next()?;
        if inside.next().is_none() {
            return Some(only);
        }
        self.first_below(root, |node| own_key(node, "id") == Some(key))
    }

    pub fn named_elements(&self, root: NodeId, key: &str) -> Vec<NodeId> {
        let index = &self.element_index;
        let mut found: Vec<NodeId> = Vec::new();
        for id in [index.ids.get(key), index.names.get(key)]
            .into_iter()
            .flatten()
            .flatten()
        {
            if html_name(self.node(*id)).is_some()
                && self.is_under(root, *id)
                && !found.contains(id)
            {
                found.push(*id);
            }
        }
        if found.len() > 1 {
            found = self.below(root).filter(|id| found.contains(id)).collect();
        }
        found
    }

    pub(crate) fn is_under(&self, root: NodeId, id: NodeId) -> bool {
        let mut at = id;
        loop {
            if at == root {
                return true;
            }
            match self.node(at).parent {
                Some(parent) => at = parent,
                None => return false,
            }
        }
    }

    pub(crate) fn below(&self, root: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let mut open = vec![root];
        std::iter::from_fn(move || {
            let id = open.pop()?;
            open.extend(self.node(id).children.iter().rev().copied());
            Some(id)
        })
    }

    fn first_below(&self, root: NodeId, wanted: impl Fn(&Node) -> bool) -> Option<NodeId> {
        self.below(root).find(|id| wanted(self.node(*id)))
    }
}

#[cfg(test)]
mod tests {
    use layout_dom_api::{LayoutDom, LayoutDomMut};
    use markup5ever::QualName;

    use super::*;

    fn element(dom: &mut ScriptedDom, name: &str) -> NodeId {
        dom.create_element(QualName::new(None, ns!(html), LocalName::from(name)))
    }

    fn attr(name: &str) -> QualName {
        QualName::new(None, ns!(), LocalName::from(name))
    }

    #[test]
    fn an_id_is_found_in_its_own_tree_only() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let (first, second, alone) = (
            element(&mut dom, "p"),
            element(&mut dom, "p"),
            element(&mut dom, "p"),
        );
        for node in [first, second, alone] {
            dom.set_attribute(node, attr("id"), "x");
        }
        assert_eq!(dom.element_by_id(root, "x"), None);
        dom.append_child(root, second);
        assert_eq!(dom.element_by_id(root, "x"), Some(second));
        dom.insert_before(root, first, Some(second));
        assert_eq!(dom.element_by_id(root, "x"), Some(first));
        assert_eq!(dom.element_by_id(alone, "x"), Some(alone));
        dom.set_attribute(first, attr("id"), "y");
        assert_eq!(dom.element_by_id(root, "x"), Some(second));
        assert_eq!(dom.element_by_id(root, "y"), Some(first));
        dom.set_attribute(first, attr("id"), "");
        assert_eq!(dom.element_by_id(root, ""), None);
        dom.remove_attribute(second, attr("id"));
        assert_eq!(dom.element_by_id(root, "x"), None);
    }

    #[test]
    fn collected_and_transferred_elements_leave_the_index() {
        let mut dom = ScriptedDom::new();
        let (kept, lost) = (element(&mut dom, "form"), element(&mut dom, "iframe"));
        dom.set_attribute(kept, attr("name"), "k");
        dom.set_attribute(lost, attr("id"), "l");
        assert!(dom.has_frame_elements());
        assert_eq!(dom.collect([kept]), 1);
        assert!(!dom.has_frame_elements());
        assert!(dom.element_index.ids.is_empty());
        assert_eq!(dom.named_elements(kept, "k"), [kept]);
        let mut other = ScriptedDom::new();
        dom.drain_mutations(&mut Vec::new());
        dom.take_observed();
        dom.transfer_detached_subtree_to(&mut other, kept).unwrap();
        assert!(dom.element_index.names.is_empty());
        assert_eq!(other.named_elements(kept, "k"), [kept]);
    }

    #[test]
    fn names_belong_to_a_few_elements_and_come_in_tree_order() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let kinds = ["img", "input", "form", "p", "embed", "object"];
        let nodes: Vec<_> = kinds.iter().map(|kind| element(&mut dom, kind)).collect();
        for node in nodes.iter().rev() {
            dom.set_attribute(*node, attr("name"), "n");
        }
        for node in &nodes {
            dom.append_child(root, *node);
        }
        dom.set_attribute(nodes[3], attr("id"), "n");
        dom.set_attribute(nodes[2], attr("id"), "n");
        assert_eq!(
            dom.named_elements(root, "n"),
            [nodes[0], nodes[2], nodes[3], nodes[4], nodes[5]]
        );
        assert_eq!(dom.element_by_id(root, "n"), Some(nodes[2]));
    }
}
