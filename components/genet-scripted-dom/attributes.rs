/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Attribute nodes retain their arena identity when detached. While attached,
//! the element's ordered attribute list holds the value read by layout and script.

use layout_dom_api::{DomMutation, LayoutDom};
use markup5ever::{LocalName, Namespace, QualName};

use crate::{Node, NodeId, NodeKind, ScriptedDom, StoredAttribute};

impl ScriptedDom {
    pub fn create_attribute(&mut self, name: QualName, value: &str) -> NodeId {
        let mut node = Node::new(NodeKind::Attribute);
        node.name = Some(name);
        node.text = Some(value.to_owned());
        self.push(node)
    }

    pub fn attribute_owner(&self, attribute: NodeId) -> Option<NodeId> {
        self.node(attribute).attribute_owner
    }

    pub fn attribute_node_value(&self, attribute: NodeId) -> Option<&str> {
        let node = self.node(attribute);
        if node.kind != NodeKind::Attribute {
            return None;
        }
        if let Some(owner) = node.attribute_owner {
            let name = node.name.as_ref()?;
            return self.attribute(owner, &name.ns, &name.local);
        }
        node.text.as_deref()
    }

    pub fn materialized_attributes(&self, element: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.node(element)
            .attrs
            .iter()
            .filter_map(|entry| entry.node)
    }

    pub fn attribute_node(
        &mut self,
        element: NodeId,
        namespace: &Namespace,
        local: &LocalName,
    ) -> Option<NodeId> {
        if self.kind(element) != NodeKind::Element {
            return None;
        }
        let index = self.attribute_index(element, namespace, local)?;
        let entry = &self.node(element).attrs[index];
        if entry.node.is_some() {
            return entry.node;
        }
        let mut node = Node::new(NodeKind::Attribute);
        node.name = Some(entry.name.clone());
        node.attribute_owner = Some(element);
        let id = self.push(node);
        self.node_mut(element).attrs[index].node = Some(id);
        Some(id)
    }

    pub fn set_attribute_node_value(&mut self, attribute: NodeId, value: &str) {
        if let Some(owner) = self.attribute_owner(attribute) {
            let name = self.node(attribute).name.clone().expect("Attr has a name");
            self.set_attribute_value(owner, name, value);
        } else {
            self.node_mut(attribute).text = Some(value.to_owned());
        }
    }

    /// Install a detached Attr, returning the old Attr if this replaces one.
    /// The caller handles cross-arena and in-use checks before entering here.
    pub fn set_attribute_node(&mut self, element: NodeId, attribute: NodeId) -> Option<NodeId> {
        let node = self.node(attribute);
        if self.kind(element) != NodeKind::Element || node.kind != NodeKind::Attribute {
            return None;
        }
        if let Some(owner) = node.attribute_owner {
            return (owner == element).then_some(attribute);
        }
        let name = node.name.clone().expect("Attr has a name");
        let index = self.attribute_index(element, &name.ns, &name.local);
        let old_attr = self.attribute_node(element, &name.ns, &name.local);
        let value = self.node_mut(attribute).text.take().unwrap_or_default();
        let entry = StoredAttribute {
            name: name.clone(),
            value: value.clone(),
            node: Some(attribute),
        };
        self.change_attribute(element, name, Some(value), |dom| {
            dom.node_mut(attribute).attribute_owner = Some(element);
            dom.structure_epoch += 1;
            let attrs = &mut dom.node_mut(element).attrs;
            if let Some(index) = index {
                let old = std::mem::replace(&mut attrs[index], entry);
                Some(dom.detach_attribute_node(old))
            } else {
                attrs.push(entry);
                None
            }
        });
        old_attr
    }

    pub(super) fn set_attribute_value(&mut self, element: NodeId, name: QualName, value: &str) {
        let index = self.attribute_index(element, &name.ns, &name.local);
        let name = index.map_or(name, |i| self.node(element).attrs[i].name.clone());
        self.change_attribute(element, name.clone(), Some(value.to_owned()), |dom| {
            let attrs = &mut dom.node_mut(element).attrs;
            if let Some(index) = index {
                Some(std::mem::replace(&mut attrs[index].value, value.to_owned()))
            } else {
                attrs.push(StoredAttribute::new(name, value.to_owned()));
                None
            }
        });
    }

    pub(super) fn remove_attribute_value(&mut self, element: NodeId, name: &QualName) {
        let Some(index) = self.attribute_index(element, &name.ns, &name.local) else {
            return;
        };
        let name = self.node(element).attrs[index].name.clone();
        self.change_attribute(element, name, None, |dom| {
            let old = dom.node_mut(element).attrs.remove(index);
            Some(dom.detach_attribute_node(old))
        });
    }

    fn attribute_index(&self, element: NodeId, ns: &Namespace, local: &LocalName) -> Option<usize> {
        self.node(element)
            .attrs
            .iter()
            .position(|entry| &entry.name.ns == ns && &entry.name.local == local)
    }

    fn detach_attribute_node(&mut self, entry: StoredAttribute) -> String {
        if let Some(id) = entry.node {
            let node = self.node_mut(id);
            node.attribute_owner = None;
            node.text = Some(entry.value.clone());
            self.structure_epoch += 1;
        }
        entry.value
    }

    fn change_attribute(
        &mut self,
        element: NodeId,
        name: QualName,
        value: Option<String>,
        change: impl FnOnce(&mut Self) -> Option<String>,
    ) {
        let content_attribute = name.ns == markup5ever::ns!();
        let radio_before = (content_attribute && name.local.as_str() == "id")
            .then(|| self.snapshot_radio_associations(&[element]));
        let old_value = change(self);
        let old_type = (content_attribute && name.local.as_str() == "type")
            .then(|| old_value.clone())
            .flatten();
        self.mutations.push(DomMutation::AttributeChanged {
            node: element,
            name: name.clone(),
            old_value: old_value.clone(),
        });
        self.record_attribute_reaction(element, &name, old_value.clone(), value);
        self.record_attribute(element, name.clone(), old_value);
        self.form_control_attribute_changed(element, &name, old_type.as_deref());
        self.reassign_for_attribute(element, &name);
        if let Some(before) = radio_before {
            self.reconcile_radio_associations(&before, &[element]);
        }
    }
}

#[cfg(test)]
mod tests {
    use layout_dom_api::LayoutDomMut;

    use super::*;

    #[test]
    fn attr_owns_its_identity_across_collection_and_transfer() {
        let namespace = markup5ever::ns!();
        let local = LocalName::from("data-key");
        let name = QualName::new(None, namespace.clone(), local.clone());
        let mut source = ScriptedDom::new();
        let host = source.create_element(QualName::new(
            None,
            markup5ever::ns!(html),
            LocalName::from("div"),
        ));
        source.set_attribute(host, name.clone(), "value");
        assert!(source.materialized_attributes(host).next().is_none());
        let attr = source.attribute_node(host, &namespace, &local).unwrap();
        assert_eq!(source.kind(attr), NodeKind::Attribute);
        assert_eq!(source.parent(attr), None);
        assert_eq!(source.element_name(attr), None);
        assert_eq!(source.text(attr), None);
        assert_eq!(source.tree_root(attr), Some(host));
        assert_eq!(source.collect([attr]), 0);
        assert_eq!(source.attribute_node(host, &namespace, &local), Some(attr));

        let mut target = ScriptedDom::new();
        source.drain_mutations(&mut Vec::new());
        source.take_observed();
        assert_eq!(
            source.transfer_detached_subtree_to(&mut target, attr),
            Err(crate::SubtreeTransferError::AttachedRoot),
        );
        assert_eq!(
            source.transfer_detached_subtree_to(&mut target, host),
            Ok(vec![host, attr]),
        );
        assert_eq!(target.attribute_owner(attr), Some(host));
        assert_eq!(target.attribute_node_value(attr), Some("value"));
        assert_eq!(target.collect([host]), 0);
        assert_eq!(
            target.transfer_detached_subtree_to(&mut source, host),
            Ok(vec![host, attr]),
        );
        assert_eq!(target.live_node_count(), 1);
        source.remove_attribute(host, name);
        assert_eq!(source.attribute_owner(attr), None);
        assert_eq!(source.collect([attr]), 1);
        assert_eq!(source.attribute_node_value(attr), Some("value"));
        assert_eq!(source.collect([]), 1);
    }
}
