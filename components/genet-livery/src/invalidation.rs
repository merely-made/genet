use std::{
    collections::{HashMap, HashSet},
    hash::Hash,
};

use layout_dom_api::{
    DomMutation, LayoutDom, LocalName, Namespace, NodeKind, QualName, TextDirection,
};
use livery::{
    ComputedValues,
    custom::CustomProperties,
    media::Device,
    selector::{StatePseudoClass, StateReach},
    values::{LineHeight, SelfPosition, TreeCounts},
};

mod places;
mod relational;
use places::Places;
use relational::RelationalHints;

use crate::style::{
    Inherited, SubtreeStyleContext, Walk, children_inherit_explicitly, resolve_styles_in,
};
use crate::text::{FontKey, FontState};
use crate::{
    InteractionStates, PresentationalHints, SelectorTree, StylePlane, StyleSet, TextSystem,
    placement::flat_parent_element,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttributeSnapshot {
    pub name: QualName,
    pub old_value: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ElementSnapshot<Id> {
    pub node: Id,
    pub changed_attributes: Vec<AttributeSnapshot>,
    pub state_changed: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RestyleStats {
    pub snapshots: usize,
    pub hints: usize,
    pub restyled_elements: usize,
    pub selector_elements: usize,
    pub total_elements: usize,
    pub full_document: bool,
    pub stylesheet_invalidated: bool,
    pub device_invalidated: bool,
}

pub struct IncrementalStyle<Id> {
    plane: StylePlane<Id>,
    initialized: bool,
    force_full: bool,
    stylesheet_generation: u64,
    interaction_generation: u64,
    device: Option<Device>,
    fonts: Option<FontState>,
    snapshots: Vec<ElementSnapshot<Id>>,
    last_stats: RestyleStats,
    restyled: Option<HashSet<Id>>,
    restyles: u64,
}

impl<Id> Default for IncrementalStyle<Id> {
    fn default() -> Self {
        Self {
            plane: StylePlane::default(),
            initialized: false,
            force_full: false,
            stylesheet_generation: 0,
            interaction_generation: 0,
            device: None,
            fonts: None,
            snapshots: Vec::new(),
            last_stats: RestyleStats::default(),
            restyled: None,
            restyles: 0,
        }
    }
}

impl<Id> IncrementalStyle<Id>
where
    Id: Copy + Eq + Hash,
{
    pub fn new() -> Self {
        Self::default()
    }

    pub fn styles(&self) -> &StylePlane<Id> {
        &self.plane
    }

    pub fn snapshots(&self) -> &[ElementSnapshot<Id>] {
        &self.snapshots
    }

    /// Grows with every update that may have changed the style of an element.
    pub fn restyles(&self) -> u64 {
        self.restyles
    }

    pub fn last_stats(&self) -> RestyleStats {
        self.last_stats
    }

    pub fn restyled_elements(&self) -> Option<&HashSet<Id>> {
        self.restyled.as_ref()
    }

    pub fn invalidate(&mut self) {
        self.force_full = true;
    }

    pub fn update<D>(
        &mut self,
        dom: &D,
        style_set: &StyleSet,
        device: &Device,
        states: &InteractionStates<Id>,
        mutations: &[DomMutation<Id>],
    ) -> RestyleStats
    where
        D: LayoutDom<NodeId = Id>,
    {
        self.update_measuring(dom, style_set, device, states, mutations, None)
    }

    pub fn update_with_text_system<D>(
        &mut self,
        dom: &D,
        style_set: &StyleSet,
        device: &Device,
        states: &InteractionStates<Id>,
        mutations: &[DomMutation<Id>],
        text: &mut TextSystem,
    ) -> RestyleStats
    where
        D: LayoutDom<NodeId = Id>,
    {
        self.update_measuring(dom, style_set, device, states, mutations, Some(text))
    }

    fn update_measuring<D>(
        &mut self,
        dom: &D,
        style_set: &StyleSet,
        device: &Device,
        states: &InteractionStates<Id>,
        mutations: &[DomMutation<Id>],
        mut text: Option<&mut TextSystem>,
    ) -> RestyleStats
    where
        D: LayoutDom<NodeId = Id>,
    {
        let fonts = text.as_deref().map(TextSystem::font_state);
        let fonts_changed = fonts.is_some() && fonts != self.fonts && self.plane.depends_on_fonts();
        self.fonts = fonts;
        let changed_states = states.changed_since(self.interaction_generation);
        let states_forgotten = changed_states.is_none();
        let state_nodes: Vec<_> = changed_states
            .into_iter()
            .flatten()
            .filter(|(id, _)| dom.is_live(*id))
            .collect();
        self.snapshots = build_snapshots(mutations, &state_nodes);

        let generation = style_set.generation();
        let stylesheet_invalidated = self.initialized && generation != self.stylesheet_generation;
        let device_invalidated = self.initialized && self.device != Some(*device);
        if !self.initialized
            || self.force_full
            || states_forgotten
            || stylesheet_invalidated
            || device_invalidated
            || fonts_changed
            || (!mutations.is_empty() && self.plane.page_nodes_changed(dom))
        {
            return self.full_update(
                dom,
                style_set,
                device,
                states,
                text,
                stylesheet_invalidated,
                device_invalidated,
            );
        }

        let gave_overflow = self.plane.take_overflow_back();
        let was_unstyled = self.plane.page_is_unstyled();
        let shared_root =
            has_elements_beside_the_root(dom).then(|| self.plane.root_style().cloned());
        let structural_dependencies = style_set.has_structural_dependencies();
        let text_dependencies = style_set.depends_on_text_content();
        let mut roots = Vec::new();
        for node in self.plane.follow_top_layer(dom) {
            if dom.is_live(node) {
                push_root(dom, &mut roots, node);
            }
        }
        let mut places = Places::new(dom, style_set);
        let mut inline_roots = Vec::new();
        let mut style_tested = None;
        let mut form_trees = FormTrees::default();
        let mut restyled = HashSet::new();
        let relational = RelationalHints::new(dom, style_set, states);

        for mutation in mutations {
            if let DomMutation::AttributeChanged { node, name, .. } = mutation
                && name.ns == Namespace::from("")
                && name.local == LocalName::from("title")
                && dom.is_live(*node)
                && dom.element_name(*node).is_some_and(|name| {
                    matches!(name.ns.as_str(), "" | "http://www.w3.org/1999/xhtml")
                })
                && !style_set.tests_attribute("title")
                && !self.plane.title_used_in_generated_content(*node)
            {
                continue;
            }
            let inline_style = match mutation {
                DomMutation::AttributeChanged { node, name, .. }
                    if name.ns.is_empty()
                        && &*name.local == "style"
                        && dom.is_live(*node)
                        && dom.kind(*node) == NodeKind::Element
                        && !*style_tested
                            .get_or_insert_with(|| style_set.tests_attribute("style")) =>
                {
                    Some(*node)
                },
                _ => None,
            };
            for_each_mutation_dependency(dom, mutation, &mut form_trees, |dependency| {
                relational.collect(mutation, &dependency, |anchor| {
                    places.element(dom, &mut roots, anchor);
                });
                match dependency {
                    MutationDependency::Element(node) if inline_style == Some(node) => {
                        inline_roots.push(node);
                    },
                    MutationDependency::Element(node) => {
                        places.element(dom, &mut roots, node);
                    },
                    MutationDependency::SemanticOwner(node) | MutationDependency::Tree(node) => {
                        push_root(dom, &mut roots, node);
                    },
                    MutationDependency::Structure {
                        kind,
                        node,
                        boundary,
                    } => {
                        if kind == StructureKind::Text {
                            if text_dependencies && dom.parent(node).is_some() {
                                places.children(dom, &mut roots, boundary);
                            }
                            return;
                        }
                        if structural_dependencies {
                            places.children(dom, &mut roots, boundary);
                        }
                        if (places.checked || !structural_dependencies)
                            && matches!(
                                kind,
                                StructureKind::Inserted
                                    | StructureKind::Replaced
                                    | StructureKind::Moved
                            )
                        {
                            push_root(dom, &mut roots, node);
                        }
                    },
                    MutationDependency::Removed(node) => {
                        remove_subtree(dom, &mut self.plane, node, &mut restyled);
                    },
                }
            });
        }
        let selector_tree = SelectorTree::new(dom, states);
        let mut asked_nodes = HashSet::new();
        for (node, state) in state_nodes {
            match style_set.state_reach(&selector_tree, node, state) {
                None => {},
                Some(StateReach::Element) => inline_roots.push(node),
                Some(StateReach::Descendants) => push_root(dom, &mut roots, node),
                Some(StateReach::Siblings) => places.element(dom, &mut roots, node),
            }
            if asked_nodes.insert(node) {
                relational.collect_state(node, |anchor| {
                    places.element(dom, &mut roots, anchor);
                });
            }
        }

        self.plane.retain(|id| {
            let live = dom.is_live(id);
            if !live {
                restyled.insert(id);
            }
            live
        });
        roots.retain(|id| dom.is_live(*id));
        inline_roots.retain(|id| dom.is_live(*id));
        let (moved, asked) = places.changed(&selector_tree, style_set, &self.plane, &roots);
        inline_roots.extend(moved);
        let may_stop = inline_style_roots(&mut roots, inline_roots);
        coalesce_roots(dom, &mut roots, &may_stop);
        let context =
            (!roots.is_empty()).then(|| SubtreeStyleContext::new(dom, style_set, device, &roots));
        let mut restyled_elements = 0;
        let mut descended = HashSet::new();
        if let Some(context) = &context {
            let sources = context.sources(&selector_tree, style_set, device);
            let mut walk = Walk::new(sources, &mut self.plane, text.as_deref_mut());
            for root in roots.iter().copied() {
                if !descended.is_empty() && under_any(dom, root, &descended) {
                    continue;
                }
                let (parent, parent_custom) = inherited_parent(dom, walk.plane, root);
                let inherited = Inherited {
                    item: std::iter::successors(flat_parent_element(dom, root), |&id| {
                        flat_parent_element(dom, id)
                    })
                    .map_while(|id| walk.plane.get(id))
                    .find(|style| style.display != livery::values::Display::Contents)
                    .is_some_and(|style| style.display.holds_items()),
                    style: parent.as_ref(),
                    custom: parent_custom.as_ref(),
                    containers: &[],
                };
                let counts = context.counts_of(root);
                if may_stop.contains(&root) {
                    let (cascaded, descends) = restyle_inline_style_root(
                        &mut walk,
                        root,
                        inherited,
                        counts,
                        &mut restyled,
                    );
                    restyled_elements += cascaded;
                    if descends {
                        descended.insert(root);
                    }
                    continue;
                }
                remove_subtree(dom, walk.plane, root, &mut restyled);
                restyled_elements += walk.subtree(root, inherited, counts);
            }
        }

        let root_changed = shared_root.is_some_and(|old| {
            let new = self.plane.root_style();
            old.as_ref().map(RootLengths::of) != new.map(RootLengths::of)
        });
        if root_changed || was_unstyled != self.plane.page_is_unstyled() {
            return self.full_update(dom, style_set, device, states, text, false, false);
        }
        let counted_elsewhere = !(mutations.is_empty() && roots.is_empty())
            && crate::style::resolve_counters(
                dom,
                &style_set.counter_styles(device),
                &mut self.plane,
            )
            .iter()
            .any(|owner| !restyled.contains(owner));
        self.plane.give_overflow_to_viewport(dom);
        self.plane.follow_editing_focus(dom, states);
        let gives_overflow = self.plane.overflow_giver();
        if gives_overflow != gave_overflow {
            restyled.extend(gave_overflow.into_iter().chain(gives_overflow));
        }
        self.stylesheet_generation = generation;
        self.interaction_generation = states.generation();
        self.device = Some(*device);
        let total = self.plane.len();
        self.last_stats = RestyleStats {
            snapshots: self.snapshots.len(),
            hints: roots.len(),
            restyled_elements,
            selector_elements: asked + restyled_elements,
            total_elements: total,
            full_document: total > 0 && restyled_elements >= total,
            stylesheet_invalidated: false,
            device_invalidated: false,
        };
        if counted_elsewhere || !(mutations.is_empty() && roots.is_empty() && restyled.is_empty()) {
            self.restyles += 1;
        }
        self.restyled = (!counted_elsewhere).then_some(restyled);
        self.last_stats
    }
}

pub(crate) struct FormTrees<Id>(HashMap<Id, bool>);

impl<Id> Default for FormTrees<Id> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

#[cfg(test)]
impl<Id> FormTrees<Id> {
    pub(crate) fn trees_walked(&self) -> usize {
        self.0.len()
    }
}

pub(crate) enum MutationDependency<Id> {
    Element(Id),
    SemanticOwner(Id),
    Tree(Id),
    Structure {
        kind: StructureKind,
        node: Id,
        boundary: Id,
    },
    Removed(Id),
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum StructureKind {
    Inserted,
    Removed,
    Text,
    Replaced,
    Moved,
}

pub(crate) fn for_each_mutation_dependency<D: LayoutDom>(
    dom: &D,
    mutation: &DomMutation<D::NodeId>,
    form_trees: &mut FormTrees<D::NodeId>,
    mut affected: impl FnMut(MutationDependency<D::NodeId>),
) {
    match mutation {
        DomMutation::AttributeChanged {
            node,
            name,
            old_value,
        } => {
            if !dom.is_live(*node) {
                return;
            }
            affected(MutationDependency::Element(*node));
            emit_validity_owners(dom, *node, &mut affected);
            if form_association_attribute_changed(dom, *node, name) {
                emit_form_tree(dom, *node, form_trees, &mut affected);
            }
            if radio_group_attribute_changed(dom, *node, name, old_value.as_deref())
                && let Some(root) = radio_tree_root(dom, *node)
            {
                affected(MutationDependency::Tree(root));
            }
            if name.ns.is_empty()
                && &*name.local == "dir"
                && let Some(parent) = dom.parent(*node)
            {
                emit_direction_owner(dom, parent, &mut affected);
            }
        },
        DomMutation::FormControlStateChanged { node } => {
            if !dom.is_live(*node) {
                return;
            }
            affected(MutationDependency::Element(*node));
            emit_validity_owners(dom, *node, &mut affected);
            if is_radio_control(dom, *node)
                && let Some(root) = radio_tree_root(dom, *node)
            {
                affected(MutationDependency::Tree(root));
            }
        },
        DomMutation::FormControlInteractionStateChanged { node }
        | DomMutation::FormControlCustomValidityChanged { node }
        | DomMutation::OptionStateChanged { node } => {
            if !dom.is_live(*node) {
                return;
            }
            affected(MutationDependency::Element(*node));
            emit_validity_owners(dom, *node, &mut affected);
        },
        DomMutation::Inserted { node, parent } => {
            emit_form_tree(dom, *parent, form_trees, &mut affected);
            emit_select_owners(dom, *parent, &mut affected);
            emit_direction_owner(dom, *parent, &mut affected);
            affected(MutationDependency::Structure {
                kind: StructureKind::Inserted,
                node: *node,
                boundary: *parent,
            });
        },
        DomMutation::Removed {
            node,
            former_parent,
        } => {
            affected(MutationDependency::Removed(*node));
            emit_form_tree(dom, *former_parent, form_trees, &mut affected);
            emit_select_owners(dom, *former_parent, &mut affected);
            emit_direction_owner(dom, *former_parent, &mut affected);
            affected(MutationDependency::Structure {
                kind: StructureKind::Removed,
                node: *node,
                boundary: *former_parent,
            });
        },
        DomMutation::CharacterDataChanged { node } => {
            if !dom.is_live(*node) {
                return;
            }
            if let Some(control) = std::iter::successors(dom.parent(*node), |id| dom.parent(*id))
                .find(|id| {
                    dom.element_name(*id).is_some_and(|name| {
                        name.ns.as_str() == "http://www.w3.org/1999/xhtml"
                            && matches!(name.local.as_str(), "select" | "option" | "textarea")
                    })
                })
            {
                affected(MutationDependency::Element(control));
                emit_form_tree(dom, control, form_trees, &mut affected);
                emit_select_owners(dom, control, &mut affected);
                emit_validity_owners(dom, control, &mut affected);
            }
            emit_direction_owner(dom, *node, &mut affected);
            affected(MutationDependency::Structure {
                kind: StructureKind::Text,
                node: *node,
                boundary: dom.parent(*node).unwrap_or(*node),
            });
        },
        DomMutation::SubtreeReplaced { node } => {
            emit_form_tree(dom, *node, form_trees, &mut affected);
            emit_select_owners(dom, *node, &mut affected);
            emit_direction_owner(dom, *node, &mut affected);
            affected(MutationDependency::Structure {
                kind: StructureKind::Replaced,
                node: *node,
                boundary: *node,
            });
        },
        DomMutation::Moved {
            node,
            from_parent,
            to_parent,
        } => {
            for parent in [*from_parent, *to_parent] {
                emit_form_tree(dom, parent, form_trees, &mut affected);
                emit_select_owners(dom, parent, &mut affected);
                emit_direction_owner(dom, parent, &mut affected);
                affected(MutationDependency::Structure {
                    kind: StructureKind::Moved,
                    node: *node,
                    boundary: parent,
                });
            }
        },
    }
}

fn emit_validity_owners<D: LayoutDom>(
    dom: &D,
    node: D::NodeId,
    affected: &mut impl FnMut(MutationDependency<D::NodeId>),
) {
    for_each_validity_dependent(dom, node, |id| {
        affected(MutationDependency::SemanticOwner(id));
    });
}

fn emit_select_owners<D: LayoutDom>(
    dom: &D,
    node: D::NodeId,
    affected: &mut impl FnMut(MutationDependency<D::NodeId>),
) {
    for_each_select_validity_dependent(dom, node, |id| {
        affected(MutationDependency::SemanticOwner(id));
    });
}

fn emit_direction_owner<D: LayoutDom>(
    dom: &D,
    node: D::NodeId,
    affected: &mut impl FnMut(MutationDependency<D::NodeId>),
) {
    if dom.is_live(node)
        && let Some(owner) = TextDirection::decided_by_text(dom, node)
    {
        affected(MutationDependency::Tree(owner));
    }
}

fn emit_form_tree<D: LayoutDom>(
    dom: &D,
    node: D::NodeId,
    form_trees: &mut FormTrees<D::NodeId>,
    affected: &mut impl FnMut(MutationDependency<D::NodeId>),
) {
    if let Some(root) = form_validity_tree_root(dom, node, form_trees) {
        affected(MutationDependency::Tree(root));
    }
}

fn build_snapshots<Id>(
    mutations: &[DomMutation<Id>],
    state_nodes: &[(Id, StatePseudoClass)],
) -> Vec<ElementSnapshot<Id>>
where
    Id: Copy + Eq + Hash,
{
    let mut snapshots = HashMap::<Id, ElementSnapshot<Id>>::new();
    for mutation in mutations {
        if let DomMutation::AttributeChanged {
            node,
            name,
            old_value,
        } = mutation
        {
            let snapshot = snapshots.entry(*node).or_insert_with(|| ElementSnapshot {
                node: *node,
                changed_attributes: Vec::new(),
                state_changed: false,
            });
            if !snapshot
                .changed_attributes
                .iter()
                .any(|attribute| attribute.name == *name)
            {
                snapshot.changed_attributes.push(AttributeSnapshot {
                    name: name.clone(),
                    old_value: old_value.clone(),
                });
            }
        }
    }
    for (node, _) in state_nodes {
        snapshots
            .entry(*node)
            .and_modify(|snapshot| snapshot.state_changed = true)
            .or_insert_with(|| ElementSnapshot {
                node: *node,
                changed_attributes: Vec::new(),
                state_changed: true,
            });
    }
    snapshots.into_values().collect()
}

fn for_each_validity_dependent<D: LayoutDom>(
    dom: &D,
    node: D::NodeId,
    mut affected: impl FnMut(D::NodeId),
) {
    if !dom.is_live(node) {
        return;
    }
    let mut parent = dom.parent(node);
    while let Some(id) = parent {
        if dom.element_name(id).is_some_and(|name| {
            name.ns.as_str() == "http://www.w3.org/1999/xhtml"
                && (name.local.as_str().eq_ignore_ascii_case("fieldset")
                    || name.local.as_str().eq_ignore_ascii_case("select"))
        }) {
            affected(id);
            if let Some(form) = dom.form_control_form_owner(id) {
                affected(form);
            }
        }
        parent = dom.parent(id);
    }
    if let Some(form) = dom.form_control_form_owner(node) {
        affected(form);
    }
}

fn for_each_select_validity_dependent<D: LayoutDom>(
    dom: &D,
    node: D::NodeId,
    mut affected: impl FnMut(D::NodeId),
) {
    if !dom.is_live(node) {
        return;
    }
    let mut current = Some(node);
    while let Some(id) = current {
        if dom.element_name(id).is_some_and(|name| {
            name.ns.as_str() == "http://www.w3.org/1999/xhtml"
                && name.local.as_str().eq_ignore_ascii_case("select")
        }) {
            affected(id);
            if let Some(form) = dom.form_control_form_owner(id) {
                affected(form);
            }
        }
        current = dom.parent(id);
    }
}

fn is_radio_control<D: LayoutDom>(dom: &D, node: D::NodeId) -> bool {
    if !dom.is_live(node) {
        return false;
    }
    dom.element_name(node).is_some_and(|name| {
        name.ns.as_str() == "http://www.w3.org/1999/xhtml"
            && name.local.as_str().eq_ignore_ascii_case("input")
    }) && dom
        .attribute(
            node,
            &layout_dom_api::Namespace::from(""),
            &layout_dom_api::LocalName::from("type"),
        )
        .is_some_and(|kind| kind.eq_ignore_ascii_case("radio"))
}

fn radio_group_attribute_changed<D: LayoutDom>(
    dom: &D,
    node: D::NodeId,
    name: &layout_dom_api::QualName,
    old_value: Option<&str>,
) -> bool {
    if !dom.is_live(node)
        || name.ns != layout_dom_api::Namespace::from("")
        || !dom.element_name(node).is_some_and(|element| {
            element.ns.as_str() == "http://www.w3.org/1999/xhtml"
                && element.local.as_str().eq_ignore_ascii_case("input")
        })
    {
        return false;
    }
    let current_radio = is_radio_control(dom, node);
    match name.local.as_ref() {
        "name" | "required" => current_radio,
        "type" => {
            current_radio || old_value.is_some_and(|value| value.eq_ignore_ascii_case("radio"))
        },
        _ => false,
    }
}

fn form_association_attribute_changed<D: LayoutDom>(
    dom: &D,
    node: D::NodeId,
    name: &layout_dom_api::QualName,
) -> bool {
    if !dom.is_live(node) || name.ns != layout_dom_api::Namespace::from("") {
        return false;
    }
    let Some(element) = dom.element_name(node) else {
        return false;
    };
    match name.local.as_ref() {
        "id" => true,
        "form" => {
            element.ns.as_str() == "http://www.w3.org/1999/xhtml"
                && matches!(
                    element.local.as_str().to_ascii_lowercase().as_str(),
                    "button" | "fieldset" | "input" | "object" | "output" | "select" | "textarea"
                )
        },
        _ => false,
    }
}

fn radio_tree_root<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<D::NodeId> {
    if !dom.is_live(node) {
        return None;
    }
    let mut root = node;
    while let Some(parent) = dom.parent(root) {
        root = parent;
    }
    Some(root)
}

fn form_validity_tree_root<D: LayoutDom>(
    dom: &D,
    node: D::NodeId,
    form_trees: &mut FormTrees<D::NodeId>,
) -> Option<D::NodeId> {
    if !dom.is_live(node) {
        return None;
    }
    let mut root = node;
    while let Some(parent) = dom.parent(root) {
        root = parent;
    }
    if let Some(known) = form_trees.0.get(&root) {
        return known.then_some(root);
    }
    let mut pending = vec![root];
    let mut contains_aggregate = false;
    while let Some(current) = pending.pop() {
        if dom.element_name(current).is_some_and(|name| {
            name.ns.as_str() == "http://www.w3.org/1999/xhtml"
                && (name.local.as_str().eq_ignore_ascii_case("form")
                    || name.local.as_str().eq_ignore_ascii_case("fieldset"))
        }) || is_radio_control(dom, current)
        {
            contains_aggregate = true;
            break;
        }
        pending.extend(dom.dom_children(current));
    }
    form_trees.0.insert(root, contains_aggregate);
    contains_aggregate.then_some(root)
}

fn push_root<D>(dom: &D, roots: &mut Vec<D::NodeId>, root: D::NodeId)
where
    D: LayoutDom,
{
    if dom.is_live(root) {
        roots.push(root);
    }
}

fn coalesce_roots<D>(dom: &D, roots: &mut Vec<D::NodeId>, may_stop: &HashSet<D::NodeId>)
where
    D: LayoutDom,
    D::NodeId: Eq + Hash,
{
    let absorbing: HashSet<_> = roots
        .iter()
        .copied()
        .filter(|id| !may_stop.contains(id))
        .collect();
    let mut seen = HashSet::new();
    let mut nested = false;
    roots.retain(|node| {
        if !seen.insert(*node) {
            return false;
        }
        let mut ancestor = dom.parent(*node);
        while let Some(parent) = ancestor {
            if absorbing.contains(&parent) {
                return false;
            }
            nested |= may_stop.contains(&parent);
            ancestor = dom.parent(parent);
        }
        true
    });
    if nested {
        roots.sort_by_cached_key(|node| {
            std::iter::successors(dom.parent(*node), |id| dom.parent(*id)).count()
        });
    }
}

fn under_any<D>(dom: &D, node: D::NodeId, ancestors: &HashSet<D::NodeId>) -> bool
where
    D: LayoutDom,
    D::NodeId: Eq + Hash,
{
    std::iter::successors(dom.parent(node), |id| dom.parent(*id)).any(|id| ancestors.contains(&id))
}

fn inline_style_roots<Id>(roots: &mut Vec<Id>, inline_roots: Vec<Id>) -> HashSet<Id>
where
    Id: Copy + Eq + Hash,
{
    let others: HashSet<_> = roots.iter().copied().collect();
    let may_stop = inline_roots
        .iter()
        .copied()
        .filter(|id| !others.contains(id))
        .collect();
    roots.extend(inline_roots);
    may_stop
}

fn legacy_alignment<Id>(plane: &StylePlane<Id>, id: Id) -> Option<SelfPosition>
where
    Id: Copy + Eq + Hash,
{
    plane.get(id).and_then(ComputedValues::legacy_alignment)
}

fn restyle_inline_style_root<D>(
    walk: &mut Walk<'_, D, PresentationalHints<D::NodeId>>,
    root: D::NodeId,
    inherited: Inherited<'_>,
    counts: TreeCounts,
    restyled: &mut HashSet<D::NodeId>,
) -> (usize, bool)
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let dom = walk.dom();
    let old_display = walk.plane.get(root).map(|style| style.display);
    let old_inherited = walk.plane.get(root).map(ComputedValues::for_child);
    let old_custom = walk.plane.custom_properties(root).cloned();
    let old_legacy_alignment = legacy_alignment(walk.plane, root);
    let old_lengths = walk.plane.ancestor_lengths_of((root, None)).to_vec();
    walk.plane.remove(root);
    restyled.insert(root);
    let resolved = walk.element(root, inherited, counts);
    let mut cascaded = 1;
    let unchanged = old_inherited
        .is_some_and(|old| old == ComputedValues::for_child(&resolved.computed))
        && old_display == Some(resolved.computed.display)
        && old_custom.as_ref() == Some(&resolved.custom)
        && old_legacy_alignment == resolved.computed.legacy_alignment()
        && old_lengths == walk.plane.ancestor_lengths_of((root, None))
        && !children_inherit_explicitly(dom, walk.plane, root);
    if !unchanged {
        for child in dom.flat_children(root) {
            remove_subtree(dom, walk.plane, child, restyled);
        }
        cascaded += walk.children(root, resolved.inherited(inherited.containers));
    }
    walk.plane
        .insert_element(root, resolved.computed, resolved.custom);
    (cascaded, !unchanged)
}

#[derive(PartialEq)]
struct RootLengths<'a>(FontKey, &'a LineHeight);

impl<'a> RootLengths<'a> {
    fn of(style: &'a ComputedValues) -> Self {
        Self(FontKey::of(style), &style.line_height)
    }
}

fn has_elements_beside_the_root<D: LayoutDom>(dom: &D) -> bool {
    dom.dom_children(dom.document())
        .filter(|id| dom.kind(*id) == NodeKind::Element)
        .nth(1)
        .is_some()
}

fn inherited_parent<D>(
    dom: &D,
    plane: &StylePlane<D::NodeId>,
    root: D::NodeId,
) -> (Option<ComputedValues>, Option<CustomProperties>)
where
    D: LayoutDom,
{
    match flat_parent_element(dom, root) {
        Some(id) => (plane.get(id).cloned(), plane.custom_properties(id).cloned()),
        None => (None, None),
    }
}

fn remove_subtree<D>(
    dom: &D,
    plane: &mut StylePlane<D::NodeId>,
    root: D::NodeId,
    removed: &mut HashSet<D::NodeId>,
) where
    D: LayoutDom,
    D::NodeId: Eq + Hash,
{
    if dom.is_live(root) {
        for child in dom.flat_children(root) {
            remove_subtree(dom, plane, child, removed);
        }
    }
    plane.remove(root);
    removed.insert(root);
}

mod full_update;
