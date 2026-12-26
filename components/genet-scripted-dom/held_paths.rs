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
        let index = self.held_paths.iter().position(|(known, _)| *known == key)?;
        Some(self.held_paths.swap_remove(index).1)
    }

    pub(crate) fn cut_held_paths(&mut self, leaving: NodeId) {
        for index in 0..self.held_paths.len() {
            let nodes = &self.held_paths[index].1.nodes;
            let Some(place) = nodes.iter().position(|&node| node == leaving) else {
                continue;
            };
            let holds_all = self.is_within(nodes[0], leaving);
            let held = &mut self.held_paths[index].1;
            if holds_all {
                held.nodes.drain(..=place);
                held.is_cut = true;
            } else {
                held.nodes.remove(place);
            }
        }
    }

    fn is_within(&self, mut node: NodeId, outer: NodeId) -> bool {
        while node != outer {
            let Some(next) = self
                .node(node)
                .parent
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
