use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    fmt,
};

use layout_dom_api::{LayoutDom, NodeKind, PageFocus, PagePointer};
use livery::selector::{
    AttrOperation, CaseSensitivity, Element, NamespaceConstraint, PseudoClass, StatePseudoClass,
};

const KEPT_CHANGES: usize = 4096;

pub struct InteractionStates<Id> {
    states: HashMap<Id, HashSet<StatePseudoClass>>,
    generation: u64,
    changed: VecDeque<(u64, Id, StatePseudoClass)>,
    forgotten: u64,
}

impl<Id> Default for InteractionStates<Id> {
    fn default() -> Self {
        Self {
            states: HashMap::new(),
            generation: 0,
            changed: VecDeque::new(),
            forgotten: 0,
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
            self.changed.push_back((self.generation, id, state));
            if self.changed.len() > KEPT_CHANGES
                && let Some((generation, ..)) = self.changed.pop_front()
            {
                self.forgotten = generation;
            }
        }
        changed
    }

    /// Moves `:hover` and `:active` to where `pointer` has them.
    pub fn set_pointer(&mut self, pointer: &PagePointer<Id>) -> bool {
        let hovers = self.set_only(StatePseudoClass::Hover, pointer.over());
        let presses = self.set_only(StatePseudoClass::Active, pointer.pressed());
        hovers || presses
    }

    /// Moves `:target` to `target`, or takes it from everything.
    pub fn set_target(&mut self, target: Option<Id>) -> bool {
        self.set_only(StatePseudoClass::Target, target.as_slice())
    }

    /// Gives the elements of `ids` a state, and takes it from every other element.
    fn set_only(&mut self, state: StatePseudoClass, ids: &[Id]) -> bool {
        let before = self.generation;
        let having = |(id, states): (&Id, &HashSet<_>)| states.contains(&state).then_some(*id);
        let had: Vec<Id> = self.states.iter().filter_map(having).collect();
        for id in had.into_iter().filter(|id| !ids.contains(id)) {
            self.set(id, state, false);
        }
        for id in ids {
            self.set(*id, state, true);
        }
        self.generation != before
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

    pub(crate) fn focused_nodes(&self) -> impl Iterator<Item = Id> + '_ {
        self.states
            .iter()
            .filter_map(|(&id, states)| states.contains(&StatePseudoClass::Focus).then_some(id))
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// What changed after `generation`, or `None` when that is too long ago to say.
    pub(crate) fn changed_since(&self, generation: u64) -> Option<HashSet<(Id, StatePseudoClass)>> {
        let newest_first = self.changed.iter().rev();
        (generation >= self.forgotten).then(|| {
            newest_first
                .take_while(|(changed, ..)| *changed > generation)
                .map(|(_, id, state)| (*id, *state))
                .collect()
        })
    }
}

pub struct SelectorTree<'a, D: LayoutDom> {
    dom: &'a D,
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
        Self {
            dom,
            states,
            places: RefCell::default(),
        }
    }

    pub(crate) fn interaction_states(&self) -> &'a InteractionStates<D::NodeId> {
        self.states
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

    pub fn element(&self, id: D::NodeId) -> Option<ElementRef<'_, 'a, D>> {
        (self.dom.kind(id) == NodeKind::Element).then_some(ElementRef { tree: self, id })
    }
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
    type PseudoClass = PseudoClass;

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

    fn matches_pseudo_class(&self, pseudo: &PseudoClass) -> bool {
        pseudo.matches(self.dom(), self.id, |state| {
            self.tree.states.matches(self.id, state)
        })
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
