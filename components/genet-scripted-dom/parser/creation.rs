use std::collections::VecDeque;

use super::*;

#[derive(Default)]
pub(super) struct Creations {
    defined: HashSet<String>,
    waiting: VecDeque<Creation>,
    replaced: HashMap<NodeId, NodeId>,
}

struct Creation {
    handle: NodeId,
    attributes: Vec<Attribute>,
    place: Option<Place>,
}

#[derive(Clone, Copy)]
struct Place {
    parent: NodeId,
    before: Option<NodeId>,
}

impl ParserPolicy {
    pub fn set_defined_elements(&self, names: impl IntoIterator<Item = String>) {
        self.inner.borrow_mut().creations.defined = names.into_iter().collect();
    }

    pub fn has_defined_elements(&self) -> bool {
        !self.inner.borrow().creations.defined.is_empty()
    }

    pub fn has_creations(&self) -> bool {
        !self.inner.borrow().creations.waiting.is_empty()
    }

    pub fn next_creation(&self) -> Option<NodeId> {
        let state = self.inner.borrow();
        state
            .creations
            .waiting
            .front()
            .map(|creation| creation.handle)
    }

    pub fn settle_creation(&self, dom: &mut ScriptedDom, made: NodeId) {
        let attributes = {
            let mut state = self.inner.borrow_mut();
            let Some(creation) = state.creations.waiting.front_mut() else {
                return;
            };
            let handle = creation.handle;
            let attributes = std::mem::take(&mut creation.attributes);
            if handle != made {
                state.creations.replaced.insert(handle, made);
            }
            attributes
        };
        set_attributes(dom, made, attributes);
    }

    pub fn insert_creation(&self, dom: &mut ScriptedDom) {
        let creation = self.inner.borrow_mut().creations.waiting.pop_front();
        let Some(Creation {
            handle,
            place: Some(place),
            ..
        }) = creation
        else {
            return;
        };
        let node = self.element_of(handle);
        let parent = self.element_of(place.parent);
        let before = place.before.map(|before| self.element_of(before));
        if !dom.is_live(node) || !dom.is_live(parent) {
            return;
        }
        match before {
            Some(before) if dom.is_live(before) && dom.parent(before) == Some(parent) => {
                dom.insert_before(parent, node, Some(before));
            },
            _ => dom.append_child(parent, node),
        }
    }

    pub(super) fn element_of(&self, handle: NodeId) -> NodeId {
        let state = self.inner.borrow();
        state
            .creations
            .replaced
            .get(&handle)
            .copied()
            .unwrap_or(handle)
    }

    pub(super) fn nodes_in_creation(&self) -> Vec<NodeId> {
        let state = self.inner.borrow();
        let waiting = state.creations.waiting.iter();
        waiting
            .flat_map(|creation| {
                let place = creation.place;
                let around = place.map(|place| place.parent).into_iter();
                around
                    .chain(place.and_then(|place| place.before))
                    .chain([creation.handle])
            })
            .collect()
    }

    fn defines(&self, name: &QualName, is_value: Option<&str>) -> bool {
        let state = self.inner.borrow();
        let defined = &state.creations.defined;
        name.ns == ns!(html)
            && !defined.is_empty()
            && (defined.contains(&*name.local) || is_value.is_some_and(|is| defined.contains(is)))
    }

    fn put_off(&self, node: NodeId, place: Place) -> bool {
        let mut state = self.inner.borrow_mut();
        let waiting = &mut state.creations.waiting;
        match waiting.iter_mut().find(|creation| creation.handle == node) {
            Some(creation) => {
                creation.place = Some(place);
                true
            },
            None => false,
        }
    }

    fn cancel_creation(&self, node: NodeId) -> Option<Vec<Attribute>> {
        let mut state = self.inner.borrow_mut();
        let waiting = &mut state.creations.waiting;
        let index = waiting
            .iter()
            .position(|creation| creation.handle == node)?;
        waiting.remove(index).map(|creation| creation.attributes)
    }
}

fn set_attributes(dom: &mut ScriptedDom, id: NodeId, attributes: Vec<Attribute>) {
    for attribute in attributes {
        dom.set_attribute(id, attribute.name, &attribute.value);
    }
}

pub(super) fn create_parsed_element<A: DomAccess>(
    access: &A,
    policy: &ParserPolicy,
    name: QualName,
    attributes: Vec<Attribute>,
) -> NodeId {
    let is_script = &*name.local == "script";
    let is_value = attributes
        .iter()
        .find(|a| name.ns == ns!(html) && a.name.ns == ns!() && &*a.name.local == "is")
        .map(|a| a.value.to_string());
    let waits = policy.defines(&name, is_value.as_deref());
    let id = access.with(|dom| {
        let id = dom.create_element(name);
        if let Some(value) = &is_value {
            dom.set_is_value(id, value);
        }
        id
    });
    if waits {
        let creation = Creation {
            handle: id,
            attributes,
            place: None,
        };
        policy
            .inner
            .borrow_mut()
            .creations
            .waiting
            .push_back(creation);
    } else {
        access.with(|dom| set_attributes(dom, id, attributes));
    }
    if is_script {
        policy.note_parser_created_script(id);
    }
    id
}

pub(super) fn insert_parsed_node<A: DomAccess>(
    access: &A,
    policy: &ParserPolicy,
    parent: NodeId,
    node: NodeId,
    before: Option<NodeId>,
) {
    if policy.has_creations() {
        if access.with(|dom| dom.is_in_template_contents(parent)) {
            if let Some(attributes) = policy.cancel_creation(node) {
                access.with(|dom| set_attributes(dom, node, attributes));
            }
        } else if policy.put_off(node, Place { parent, before }) {
            return;
        }
    }
    access.with(|dom| match before {
        Some(before) => dom.insert_before(parent, node, Some(before)),
        None => dom.append_child(parent, node),
    });
}

#[cfg(test)]
mod tests;
