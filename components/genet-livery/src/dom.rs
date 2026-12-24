use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fmt,
};

use layout_dom_api::{LayoutDom, NodeKind, PageFocus};
use livery::selector::{
    AttrOperation, CaseSensitivity, Element, NamespaceConstraint, StatePseudoClass,
};

pub struct InteractionStates<Id> {
    states: HashMap<Id, HashSet<StatePseudoClass>>,
    generation: u64,
    changed: HashMap<Id, u64>,
}

impl<Id> Default for InteractionStates<Id> {
    fn default() -> Self {
        Self {
            states: HashMap::new(),
            generation: 0,
            changed: HashMap::new(),
        }
    }
}

impl<Id> InteractionStates<Id>
where
    Id: Copy + Eq + std::hash::Hash,
{
    pub fn set(&mut self, id: Id, state: StatePseudoClass, enabled: bool) -> bool {
        let changed = if enabled {
            self.states.entry(id).or_default().insert(state)
        } else if let Some(states) = self.states.get_mut(&id) {
            let changed = states.remove(&state);
            if states.is_empty() {
                self.states.remove(&id);
            }
            changed
        } else {
            false
        };
        if changed {
            self.generation = self.generation.saturating_add(1);
            self.changed.insert(id, self.generation);
        }
        changed
    }

    /// Moves `:focus` and what goes with it to where `focus` has it.
    pub fn set_focus(&mut self, focus: &PageFocus<Id>) -> bool {
        use StatePseudoClass::{Focus, FocusVisible, FocusWithin};

        let before = self.generation;
        let within =
            |(id, states): (&Id, &HashSet<_>)| states.contains(&FocusWithin).then_some(*id);
        let mut touched: Vec<Id> = self.states.iter().filter_map(within).collect();
        touched.extend(focus.around());
        for id in touched {
            self.set(id, Focus, focus.has(id));
            self.set(id, FocusVisible, focus.shows(id));
            self.set(id, FocusWithin, focus.is_within(id));
        }
        self.generation != before
    }

    pub fn matches(&self, id: Id, state: StatePseudoClass) -> bool {
        self.states
            .get(&id)
            .is_some_and(|states| states.contains(&state))
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn changed_since(&self, generation: u64) -> impl Iterator<Item = Id> + '_ {
        self.changed
            .iter()
            .filter_map(move |(id, changed)| (*changed > generation).then_some(*id))
    }
}

pub struct SelectorTree<'a, D: LayoutDom> {
    dom: &'a D,
    identities: HashMap<D::NodeId, Box<u64>>,
    states: &'a InteractionStates<D::NodeId>,
    places: RefCell<HashMap<D::NodeId, SiblingPlace<D::NodeId>>>,
}

/// Where an element stands among its sibling elements. Indices count from one.
#[derive(Clone, Copy)]
struct SiblingPlace<Id> {
    previous: Option<Id>,
    next: Option<Id>,
    index: i32,
    from_end: i32,
    of_type: i32,
    of_type_from_end: i32,
}

impl<Id> Default for SiblingPlace<Id> {
    fn default() -> Self {
        Self {
            previous: None,
            next: None,
            index: 1,
            from_end: 1,
            of_type: 1,
            of_type_from_end: 1,
        }
    }
}

impl<'a, D: LayoutDom> SelectorTree<'a, D> {
    pub fn new(dom: &'a D, states: &'a InteractionStates<D::NodeId>) -> Self {
        Self::for_roots(dom, states, &[dom.document()], true)
    }

    pub(crate) fn for_roots(
        dom: &'a D,
        states: &'a InteractionStates<D::NodeId>,
        roots: &[D::NodeId],
        include_siblings: bool,
    ) -> Self {
        let mut included = HashSet::new();
        let mut pending = roots.to_vec();
        while let Some(id) = pending.pop() {
            if !dom.is_live(id) || !included.insert(id) {
                continue;
            }
            pending.extend(dom.dom_children(id));
            if let Some(shadow) = dom.shadow_root(id) {
                pending.push(shadow);
            }
        }
        for root in roots {
            if !dom.is_live(*root) {
                continue;
            }
            let mut ancestor = ascend(dom, *root);
            while let Some(id) = ancestor {
                included.insert(id);
                ancestor = ascend(dom, id);
            }
        }
        if include_siblings {
            let neighborhood: Vec<_> = included.iter().copied().collect();
            let mut parents = HashSet::new();
            for id in neighborhood {
                if let Some(parent) = dom.parent(id)
                    && parents.insert(parent)
                {
                    included.extend(dom.dom_children(parent));
                }
            }
        }
        let identities = included
            .into_iter()
            .filter(|id| dom.kind(*id) == NodeKind::Element)
            .map(|id| (id, Box::new(dom.opaque_id(id))))
            .collect();
        Self {
            dom,
            identities,
            states,
            places: RefCell::default(),
        }
    }

    /// The first question about a sibling list places all of its elements.
    fn place(&self, id: D::NodeId) -> SiblingPlace<D::NodeId> {
        if let Some(place) = self.places.borrow().get(&id) {
            return *place;
        }
        let Some(parent) = self.dom.parent(id) else {
            return SiblingPlace::default();
        };
        let siblings = self
            .dom
            .dom_children(parent)
            .filter(|child| self.dom.kind(*child) == NodeKind::Element)
            .collect::<Vec<_>>();
        let mut placed = vec![SiblingPlace::default(); siblings.len()];
        let mut types = HashMap::new();
        for (slot, sibling) in siblings.iter().enumerate() {
            let place = &mut placed[slot];
            place.previous = slot.checked_sub(1).map(|slot| siblings[slot]);
            place.next = siblings.get(slot + 1).copied();
            place.index = slot as i32 + 1;
            place.from_end = (siblings.len() - slot) as i32;
            let count = types.entry(self.dom.element_name(*sibling)).or_insert(0);
            *count += 1;
            place.of_type = *count;
        }
        for (sibling, place) in siblings.iter().zip(&mut placed) {
            place.of_type_from_end = types[&self.dom.element_name(*sibling)] - place.of_type + 1;
        }
        self.places
            .borrow_mut()
            .extend(siblings.into_iter().zip(placed));
        self.places.borrow().get(&id).copied().unwrap_or_default()
    }

    pub fn dom(&self) -> &'a D {
        self.dom
    }

    pub(crate) fn len(&self) -> usize {
        self.identities.len()
    }

    pub fn element(&self, id: D::NodeId) -> Option<ElementRef<'_, 'a, D>> {
        (self.dom.kind(id) == NodeKind::Element).then_some(ElementRef { tree: self, id })
    }
}

fn ascend<D: LayoutDom>(dom: &D, id: D::NodeId) -> Option<D::NodeId> {
    dom.parent(id).or_else(|| dom.shadow_host(id))
}

pub struct ElementRef<'tree, 'dom, D: LayoutDom> {
    tree: &'tree SelectorTree<'dom, D>,
    id: D::NodeId,
}

impl<D: LayoutDom> Copy for ElementRef<'_, '_, D> {}

impl<D: LayoutDom> Clone for ElementRef<'_, '_, D> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<D: LayoutDom> fmt::Debug for ElementRef<'_, '_, D> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("ElementRef").field(&self.id).finish()
    }
}

impl<'tree, 'dom, D: LayoutDom> ElementRef<'tree, 'dom, D> {
    pub fn id(self) -> D::NodeId {
        self.id
    }

    fn dom(self) -> &'dom D {
        self.tree.dom
    }

    fn attribute(self, namespace: &str, local: &str) -> Option<&'dom str> {
        self.dom().attributes(self.id).find_map(|attribute| {
            (attribute.name.ns.as_str() == namespace && attribute.name.local.as_str() == local)
                .then_some(attribute.value)
        })
    }

    fn first_element_in(self, parent: D::NodeId) -> Option<Self> {
        self.dom()
            .dom_children(parent)
            .find_map(|child| self.tree.element(child))
    }

    fn sibling_element(self, previous: bool) -> Option<Self> {
        let place = self.tree.place(self.id);
        self.tree
            .element(if previous { place.previous } else { place.next }?)
    }
}

impl<D: LayoutDom> Element for ElementRef<'_, '_, D> {
    type PseudoClass = StatePseudoClass;

    fn is_same(&self, other: &Self) -> bool {
        self.id == other.id
    }

    fn parent_element(&self) -> Option<Self> {
        let mut parent = self.dom().parent(self.id);
        while let Some(id) = parent {
            if let Some(element) = self.tree.element(id) {
                return Some(element);
            }
            parent = self.dom().parent(id);
        }
        None
    }

    fn parent_node_is_shadow_root(&self) -> bool {
        self.dom()
            .parent(self.id)
            .is_some_and(|parent| self.dom().kind(parent) == NodeKind::ShadowRoot)
    }

    fn containing_shadow_host(&self) -> Option<Self> {
        let root = self.dom().containing_shadow_root(self.id)?;
        let host = self.dom().shadow_host(root)?;
        self.tree.element(host)
    }

    fn assigned_slot(&self) -> Option<Self> {
        let slot = self.dom().assigned_slot(self.id)?;
        self.tree.element(slot)
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        self.sibling_element(true)
    }

    fn next_sibling_element(&self) -> Option<Self> {
        self.sibling_element(false)
    }

    fn sibling_index(&self, of_type: bool, from_end: bool) -> Option<i32> {
        let place = self.tree.place(self.id);
        Some(match (of_type, from_end) {
            (false, false) => place.index,
            (false, true) => place.from_end,
            (true, false) => place.of_type,
            (true, true) => place.of_type_from_end,
        })
    }

    fn first_child_element(&self) -> Option<Self> {
        self.first_element_in(self.id)
    }

    fn first_shadow_child_element(&self) -> Option<Self> {
        self.first_element_in(self.dom().shadow_root(self.id)?)
    }

    fn is_html_element_in_html_document(&self) -> bool {
        self.dom().is_html_document()
            && self
                .dom()
                .element_name(self.id)
                .is_some_and(|name| name.ns.as_str() == "http://www.w3.org/1999/xhtml")
    }

    fn has_local_name(&self, local_name: &str) -> bool {
        self.dom()
            .element_name(self.id)
            .is_some_and(|name| name.local.as_str() == local_name)
    }

    fn has_namespace(&self, namespace: &str) -> bool {
        self.dom()
            .element_name(self.id)
            .is_some_and(|name| name.ns.as_str() == namespace)
    }

    fn is_same_type(&self, other: &Self) -> bool {
        self.dom().element_name(self.id) == other.dom().element_name(other.id)
    }

    fn attr_matches(
        &self,
        namespace: &NamespaceConstraint<'_>,
        local_name: &str,
        operation: &AttrOperation<'_>,
    ) -> bool {
        self.dom().attributes(self.id).any(|attribute| {
            let namespace_matches = match namespace {
                NamespaceConstraint::Any => true,
                NamespaceConstraint::Specific(namespace) => {
                    attribute.name.ns.as_str() == *namespace
                },
            };
            namespace_matches
                && attribute.name.local.as_str() == local_name
                && operation.eval_str(attribute.value)
        })
    }

    fn matches_pseudo_class(&self, pseudo: &StatePseudoClass) -> bool {
        if *pseudo == StatePseudoClass::Checked
            && self.dom().element_name(self.id).is_some_and(|name| {
                name.ns.as_str() == "http://www.w3.org/1999/xhtml"
                    && name.local.as_str().eq_ignore_ascii_case("input")
            })
            && self.attribute("", "type").is_some_and(|kind| {
                matches!(kind.to_ascii_lowercase().as_str(), "checkbox" | "radio")
            })
        {
            return self.dom().form_control_state(self.id).map_or_else(
                || self.attribute("", "checked").is_some(),
                |state| state.checked,
            );
        }
        if matches!(
            pseudo,
            StatePseudoClass::Valid
                | StatePseudoClass::Invalid
                | StatePseudoClass::UserValid
                | StatePseudoClass::UserInvalid
        ) {
            let Some(qname) = self.dom().element_name(self.id) else {
                return false;
            };
            if qname.ns.as_str() != "http://www.w3.org/1999/xhtml" {
                return false;
            }
            let name = qname.local.as_str().to_ascii_lowercase();
            let user = matches!(
                pseudo,
                StatePseudoClass::UserValid | StatePseudoClass::UserInvalid
            );
            let (candidate, valid, user_validity) = if name == "form" || name == "fieldset" {
                if user {
                    return false;
                }
                let mut nodes = Vec::new();
                collect_descendants(
                    self.dom(),
                    if name == "form" {
                        tree_root(self.dom(), self.id)
                    } else {
                        self.id
                    },
                    &mut nodes,
                );
                let mut invalid = false;
                let mut complete = true;
                for node in nodes {
                    let Some(control_name) = self
                        .dom()
                        .element_name(node)
                        .map(|name| name.local.as_str().to_ascii_lowercase())
                    else {
                        continue;
                    };
                    let status = self.dom().form_control_validity(node);
                    let belongs = if name == "form" {
                        associated_with_form(self.dom(), node, self.id, status.is_some())
                    } else {
                        true
                    };
                    let Some(status) = status else {
                        if belongs
                            && matches!(
                                control_name.as_str(),
                                "input" | "textarea" | "select" | "button" | "fieldset" | "object"
                            )
                        {
                            complete = false;
                        }
                        continue;
                    };
                    let relevant = if name == "form" {
                        belongs
                    } else {
                        status.will_validate
                    };
                    if relevant && status.will_validate && !status.flags.valid() {
                        invalid = true;
                        break;
                    }
                }
                (complete || invalid, !invalid, false)
            } else {
                let Some(status) = self.dom().form_control_validity(self.id) else {
                    return false;
                };
                if user && !matches!(name.as_str(), "input" | "textarea" | "select") {
                    return false;
                }
                (
                    status.will_validate,
                    status.flags.valid(),
                    status.user_validity,
                )
            };
            return match pseudo {
                StatePseudoClass::Valid => candidate && valid,
                StatePseudoClass::Invalid => candidate && !valid,
                StatePseudoClass::UserValid => candidate && user_validity && valid,
                StatePseudoClass::UserInvalid => candidate && user_validity && !valid,
                _ => false,
            };
        }
        self.tree.states.matches(self.id, *pseudo)
    }

    fn is_slot(&self) -> bool {
        self.has_local_name("slot")
    }

    fn has_id(&self, id: &str, case_sensitivity: CaseSensitivity) -> bool {
        self.attribute("", "id")
            .is_some_and(|value| case_sensitivity.eq(value, id))
    }

    fn has_class(&self, class: &str, case_sensitivity: CaseSensitivity) -> bool {
        self.attribute("", "class").is_some_and(|classes| {
            classes
                .split_ascii_whitespace()
                .any(|value| case_sensitivity.eq(value, class))
        })
    }

    fn imported_part(&self, outer_name: &str) -> Option<String> {
        self.attribute("", "exportparts")?
            .split(',')
            .find_map(|entry| {
                let entry = entry.trim();
                let (inner, outer) = match entry.split_once(':') {
                    Some((inner, outer)) => (inner.trim(), outer.trim()),
                    None => (entry, entry),
                };
                (outer == outer_name).then(|| inner.to_string())
            })
    }

    fn is_part(&self, name: &str) -> bool {
        self.attribute("", "part")
            .is_some_and(|parts| parts.split_ascii_whitespace().any(|part| part == name))
    }

    fn is_empty(&self) -> bool {
        self.dom()
            .dom_children(self.id)
            .all(|id| match self.dom().kind(id) {
                NodeKind::Element => false,
                NodeKind::Text | NodeKind::CdataSection => {
                    self.dom().text(id).is_none_or(str::is_empty)
                },
                _ => true,
            })
    }

    fn is_root(&self) -> bool {
        self.parent_element().is_none()
    }
}

fn collect_descendants<D: LayoutDom>(dom: &D, node: D::NodeId, out: &mut Vec<D::NodeId>) {
    for child in dom.dom_children(node) {
        out.push(child);
        collect_descendants(dom, child, out);
    }
}

fn tree_root<D: LayoutDom>(dom: &D, mut node: D::NodeId) -> D::NodeId {
    while let Some(parent) = dom.parent(node) {
        node = parent;
    }
    node
}

fn associated_with_form<D: LayoutDom>(
    dom: &D,
    control: D::NodeId,
    form: D::NodeId,
    native_validity: bool,
) -> bool {
    let owner = dom.form_control_form_owner(control);
    if owner.is_some() || native_validity {
        return owner == Some(form);
    }
    let namespace = layout_dom_api::Namespace::from("");
    let local = layout_dom_api::LocalName::from("form");
    if let Some(owner_id) = dom.attribute(control, &namespace, &local) {
        return dom.attribute(form, &namespace, &layout_dom_api::LocalName::from("id"))
            == Some(owner_id);
    }
    let mut ancestor = dom.parent(control);
    while let Some(node) = ancestor {
        if dom.element_name(node).is_some_and(|name| {
            name.ns.as_str() == "http://www.w3.org/1999/xhtml"
                && name.local.as_str().eq_ignore_ascii_case("form")
        }) {
            return node == form;
        }
        ancestor = dom.parent(node);
    }
    false
}
