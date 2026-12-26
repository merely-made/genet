use std::collections::VecDeque;

use super::*;

#[derive(Default)]
pub(super) struct Creations {
    defined: HashMap<ElementRegistry, HashMap<String, bool>>,
    waiting: VecDeque<Creation>,
    replaced: HashMap<NodeId, NodeId>,
    newest: Option<NodeId>,
}

struct Creation {
    handle: NodeId,
    names: Vec<String>,
    attributes: Vec<Attribute>,
    place: Option<Place>,
}

#[derive(Clone, Copy)]
struct Place {
    parent: NodeId,
    before: Option<NodeId>,
}

impl ParserPolicy {
    pub fn set_definitions(
        &self,
        definitions: impl IntoIterator<Item = (ElementRegistry, String, bool)>,
    ) {
        let defined = &mut self.inner.borrow_mut().creations.defined;
        defined.clear();
        for (registry, name, refuses_shadow) in definitions {
            let names = defined.entry(registry).or_default();
            names.insert(name, refuses_shadow);
        }
    }

    pub(super) fn refuses_shadow(&self, registry: ElementRegistry, local: &str) -> bool {
        let state = self.inner.borrow();
        let names = state.creations.defined.get(&registry);
        names.and_then(|names| names.get(local)) == Some(&true)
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
                dom.replace_open_style_owner(handle, made);
            }
            attributes
        };
        set_attributes(dom, made, attributes);
    }

    pub fn insert_creation(&self, dom: &mut ScriptedDom) -> Option<NodeId> {
        let creation = self.inner.borrow_mut().creations.waiting.pop_front();
        let Some(Creation {
            handle,
            place: Some(place),
            ..
        }) = creation
        else {
            return None;
        };
        let node = self.element_of(handle);
        let parent = self.element_of(place.parent);
        let before = place.before.map(|before| self.element_of(before));
        if !dom.is_live(node) || !dom.is_live(parent) {
            return None;
        }
        match before {
            Some(before) if dom.is_live(before) && dom.parent(before) == Some(parent) => {
                dom.insert_before(parent, node, Some(before));
            },
            _ => dom.append_child(parent, node),
        }
        Some(node)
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

    fn defined_names(&self, name: &QualName, is_value: Option<&str>) -> Vec<String> {
        let state = self.inner.borrow();
        let defined = &state.creations.defined;
        if name.ns != ns!(html) || defined.is_empty() {
            return Vec::new();
        }
        [Some(&*name.local), is_value]
            .into_iter()
            .flatten()
            .filter(|name| defined.values().any(|names| names.contains_key(*name)))
            .map(str::to_owned)
            .collect()
    }

    fn put_off(&self, node: NodeId, place: Place, registry: ElementRegistry) -> bool {
        let mut state = self.inner.borrow_mut();
        let creations = &mut state.creations;
        let Some(names) = creations.defined.get(&registry) else {
            return false;
        };
        let mut waiting = creations.waiting.iter_mut();
        match waiting.find(|creation| creation.handle == node) {
            Some(creation) if creation.names.iter().any(|name| names.contains_key(name)) => {
                creation.place = Some(place);
                true
            },
            _ => false,
        }
    }

    fn take_newest(&self, node: NodeId) -> bool {
        let newest = &mut self.inner.borrow_mut().creations.newest;
        if *newest != Some(node) {
            return false;
        }
        *newest = None;
        true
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
    let keeps_null = name.ns == ns!(html)
        && attributes
            .iter()
            .any(|a| a.name.ns == ns!() && &*a.name.local == "customelementregistry");
    let names = if keeps_null {
        Vec::new()
    } else {
        policy.defined_names(&name, is_value.as_deref())
    };
    let id = access.with(|dom| {
        let id = dom.create_element(name);
        if keeps_null {
            dom.set_registry(id, ElementRegistry::KeptNull);
        }
        if let Some(value) = &is_value {
            dom.set_is_value(id, value);
        }
        dom.open_style_owner(id);
        id
    });
    policy.inner.borrow_mut().creations.newest = Some(id);
    if names.is_empty() {
        access.with(|dom| set_attributes(dom, id, attributes));
    } else {
        let creation = Creation {
            handle: id,
            names,
            attributes,
            place: None,
        };
        policy
            .inner
            .borrow_mut()
            .creations
            .waiting
            .push_back(creation);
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
    if policy.take_newest(node) {
        access.with(|dom| {
            if dom.registry(node) == ElementRegistry::Global {
                let registry = dom.registry_for_children(parent);
                dom.set_registry(node, registry);
            }
        });
    }
    if policy.has_creations() {
        let (registry, is_inert) = access.with(|dom| {
            let registry = dom.registry_for_children(parent);
            (registry, dom.is_in_template_contents(parent))
        });
        if !is_inert && policy.put_off(node, Place { parent, before }, registry) {
            return;
        }
        if let Some(attributes) = policy.cancel_creation(node) {
            access.with(|dom| set_attributes(dom, node, attributes));
        }
    }
    access.with(|dom| match before {
        Some(before) => dom.insert_before(parent, node, Some(before)),
        None => dom.append_child(parent, node),
    });
}

#[cfg(test)]
mod tests;
