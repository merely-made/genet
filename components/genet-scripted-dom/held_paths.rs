use crate::{NodeId, ScriptedDom};

/// The nodes that something outside the tree keeps in mind, from the inside out: the element under
/// a pointer and everything around it. A node that leaves the tree is dropped from the path
/// together with what it held.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeldPath {
    pub nodes: Vec<NodeId>,
    /// Whether the innermost node of the path has left the tree since the path was taken.
    pub is_cut: bool,
}

impl ScriptedDom {
    pub fn hold_path(&mut self, key: u64, nodes: Vec<NodeId>) {
        let path = HeldPath {
            nodes,
            is_cut: false,
        };
        match self.held_paths.iter_mut().find(|(known, _)| *known == key) {
            Some((_, held)) => *held = path,
            None => self.held_paths.push((key, path)),
        }
    }

    pub fn held_path(&self, key: u64) -> Option<&HeldPath> {
        self.held_paths
            .iter()
            .find_map(|(known, held)| (*known == key).then_some(held))
    }

    pub fn held_paths(&self) -> impl Iterator<Item = (u64, &HeldPath)> + '_ {
        self.held_paths.iter().map(|(key, held)| (*key, held))
    }

    pub fn drop_path(&mut self, key: u64) -> Option<HeldPath> {
        let index = self
            .held_paths
            .iter()
            .position(|(known, _)| *known == key)?;
        Some(self.held_paths.swap_remove(index).1)
    }

    pub(crate) fn cut_held_paths(&mut self, leaving: NodeId) {
        for index in 0..self.held_paths.len() {
            let nodes = &self.held_paths[index].1.nodes;
            let Some(place) = nodes.iter().position(|&node| node == leaving) else {
                continue;
            };
            let first = nodes[..=place]
                .iter()
                .position(|&node| self.is_within(node, leaving))
                .unwrap_or(place);
            let held = &mut self.held_paths[index].1;
            held.is_cut |= first == 0;
            held.nodes.drain(first..=place);
        }
    }

    /// Pointer paths belong to the document, not to the subtree that leaves it.
    pub(crate) fn retain_held_nodes(&mut self, keep: impl Fn(NodeId) -> bool) {
        for (_, held) in &mut self.held_paths {
            let target = held.nodes.first().copied();
            held.nodes.retain(|&node| keep(node));
            held.is_cut |= target != held.nodes.first().copied();
        }
    }

    fn is_within(&self, mut node: NodeId, outer: NodeId) -> bool {
        while node != outer {
            let Some(next) = self
                .nodes
                .get(&node.raw())
                .and_then(|entry| entry.parent)
                .or_else(|| self.shadow_host_of(node))
            else {
                return false;
            };
            node = next;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, QualName};

    use super::*;

    fn element(dom: &mut ScriptedDom, parent: NodeId) -> NodeId {
        let name = QualName::new(
            None,
            Namespace::from("http://www.w3.org/1999/xhtml"),
            LocalName::from("div"),
        );
        let node = dom.create_element(name);
        dom.append_child(parent, node);
        node
    }

    #[test]
    fn a_path_loses_what_leaves_the_tree() {
        let mut dom = ScriptedDom::new();
        let document = dom.document();
        let outer = element(&mut dom, document);
        let middle = element(&mut dom, outer);
        let inner = element(&mut dom, middle);
        let other = element(&mut dom, outer);
        dom.hold_path(1, vec![inner, middle, outer, document]);
        dom.hold_path(2, vec![outer, document]);

        dom.remove(other);
        assert!(!dom.held_path(1).expect("the path is held").is_cut);
        dom.remove(middle);
        assert_eq!(
            dom.held_path(1),
            Some(&HeldPath {
                nodes: vec![outer, document],
                is_cut: true,
            })
        );
        assert!(!dom.held_path(2).expect("the path is held").is_cut);

        dom.hold_path(1, vec![inner]);
        assert!(!dom.held_path(1).expect("the path is held").is_cut);
        assert_eq!(dom.drop_path(2).expect("the path is held").nodes.len(), 2);
        assert_eq!(dom.held_path(2), None);
    }

    #[test]
    fn replacement_cuts_the_path_even_before_collection() {
        for markup in [false, true] {
            let mut dom = ScriptedDom::new();
            let document = dom.document();
            let outer = element(&mut dom, document);
            let middle = element(&mut dom, outer);
            let inner = element(&mut dom, middle);
            dom.hold_path(1, vec![inner, middle, outer, document]);
            if markup {
                dom.set_inner_html(outer, "<i>new</i>");
            } else {
                dom.set_text_content(outer, "new");
            }
            let held = dom.held_path(1).unwrap();
            assert_eq!(held.nodes, [outer, document]);
            assert!(held.is_cut);
            dom.collect([]);
            assert!(!dom.is_live(inner));
            dom.remove(outer);
            assert_eq!(dom.held_path(1).unwrap().nodes, [document]);
        }
    }

    #[test]
    fn replacing_shadow_children_preserves_a_slotted_target_but_not_its_slot() {
        let mut dom = ScriptedDom::new();
        let document = dom.document();
        let host = element(&mut dom, document);
        let light = element(&mut dom, host);
        let root = dom.attach_shadow(host, Default::default()).unwrap();
        let group = element(&mut dom, root);
        let slot = dom.create_element(QualName::new(
            None,
            Namespace::from("http://www.w3.org/1999/xhtml"),
            LocalName::from("slot"),
        ));
        dom.append_child(group, slot);
        dom.hold_path(1, vec![light, slot, group, host, document]);
        dom.hold_path(2, vec![slot, group, host, document]);
        dom.set_shadow_declarative(root, true);
        assert_eq!(dom.attach_shadow(host, Default::default()).unwrap(), root);
        dom.collect([]);
        assert!(!dom.is_live(slot));
        let light_path = dom.held_path(1).unwrap();
        assert_eq!(light_path.nodes, [light, host, document]);
        assert!(!light_path.is_cut);
        let removed = dom.held_path(2).unwrap();
        assert_eq!(removed.nodes, [host, document]);
        assert!(removed.is_cut);
    }

    #[test]
    fn paths_neither_pin_a_node_nor_follow_it_into_another_document() {
        let mut dom = ScriptedDom::new();
        let mut other = ScriptedDom::new();
        let document = dom.document();
        let outer = element(&mut dom, document);
        for transfer in [false, true] {
            let inner = element(&mut dom, outer);
            dom.remove_child(inner);
            dom.hold_path(1, vec![inner, outer, document]);
            if transfer {
                dom.transfer_detached_subtree_preserving_mutations_to(&mut other, inner)
                    .unwrap();
                assert!(other.is_live(inner));
                assert!(other.held_path(1).is_none());
            } else {
                dom.collect([]);
            }
            assert!(!dom.is_live(inner));
            let held = dom.held_path(1).unwrap();
            assert!(held.is_cut);
            assert_eq!(held.nodes, [outer, document]);
        }
    }

    #[test]
    fn an_element_that_moves_counts_as_removed() {
        let mut dom = ScriptedDom::new();
        let document = dom.document();
        let outer = element(&mut dom, document);
        let inner = element(&mut dom, outer);
        dom.hold_path(1, vec![inner, outer, document]);
        dom.append_child(outer, inner);
        let held = dom.held_path(1).expect("the path is held");
        assert!(held.is_cut);
        assert_eq!(held.nodes, [outer, document]);
    }
}
