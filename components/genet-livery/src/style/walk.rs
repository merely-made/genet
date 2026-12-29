use livery::{
    selector::GeneratedPseudo,
    values::{
        ContainerType, Display, Float, MissingLengths, RelativeLengthEnvironment, WritingMode,
    },
};

use super::{lengths::Root, *};
use crate::{TextSystem, placement::flat_parent_element};

pub(crate) type ContainerSizes<Id> = HashMap<Id, (f32, f32)>;

pub(crate) struct Sources<'a, D: LayoutDom, P> {
    pub(crate) tree: &'a SelectorTree<'a, D>,
    pub(crate) style_set: &'a StyleSet,
    pub(crate) device: &'a Device,
    pub(crate) hints: &'a P,
    pub(crate) scopes: &'a TreeScopes<D::NodeId>,
    pub(crate) containers: Option<&'a ContainerSizes<D::NodeId>>,
}

impl<D: LayoutDom, P> Clone for Sources<'_, D, P> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<D: LayoutDom, P> Copy for Sources<'_, D, P> {}

#[derive(Clone, Copy, Default)]
pub(crate) struct Inherited<'a> {
    pub(crate) item: bool,
    pub(crate) style: Option<&'a ComputedValues>,
    pub(crate) custom: Option<&'a CustomProperties>,
    pub(crate) containers: &'a [ContainerSnapshot],
}

pub(crate) struct Resolved {
    children_are_items: bool,
    pub(crate) computed: ComputedValues,
    pub(crate) custom: CustomProperties,
    containers: Option<Vec<ContainerSnapshot>>,
}

impl Resolved {
    pub(crate) fn inherited<'a>(&'a self, outer: &'a [ContainerSnapshot]) -> Inherited<'a> {
        Inherited {
            item: self.children_are_items,
            style: Some(&self.computed),
            custom: Some(&self.custom),
            containers: self.containers.as_deref().unwrap_or(outer),
        }
    }
}

struct PseudoRules {
    pseudo: GeneratedPseudo,
    matched: Vec<MatchedDeclaration>,
    custom: Vec<MatchedCustomDeclaration>,
}

pub(crate) struct Walk<'a, D: LayoutDom, P> {
    sources: Sources<'a, D, P>,
    pub(crate) plane: &'a mut StylePlane<D::NodeId>,
    text: Option<&'a mut TextSystem>,
    query_lengths: MissingLengths,
}

impl<'a, D, P> Walk<'a, D, P>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    P: PresentationalHintProvider<D::NodeId>,
{
    pub(crate) fn new(
        sources: Sources<'a, D, P>,
        plane: &'a mut StylePlane<D::NodeId>,
        text: Option<&'a mut TextSystem>,
    ) -> Self {
        plane.invalidate_used_colors();
        plane.measured &= text.is_some();
        plane.container_sizes = plane
            .container_sizes
            .take()
            .and(sources.containers)
            .map(|sizes| Arc::new(sizes.clone()));
        let query_lengths = match sources.containers {
            Some(_) => sources.style_set.container_query_lengths(),
            None => MissingLengths::default(),
        };
        Self {
            sources,
            plane,
            text,
            query_lengths,
        }
    }

    pub(crate) fn dom(&self) -> &'a D {
        self.sources.tree.dom()
    }

    pub(super) fn text_system(&mut self) -> Option<&mut TextSystem> {
        self.text.as_deref_mut()
    }

    pub(crate) fn subtree(
        &mut self,
        id: D::NodeId,
        inherited: Inherited<'_>,
        counts: TreeCounts,
    ) -> usize {
        crate::with_recursion_stack(|| {
            if self.dom().kind(id) != NodeKind::Element {
                return self.children(id, inherited);
            }
            let resolved = self.element(id, inherited, counts);
            let below = self.children(id, resolved.inherited(inherited.containers));
            self.plane.values.insert(id, resolved.computed);
            self.plane.custom.insert(id, resolved.custom);
            1 + below
        })
    }

    pub(crate) fn children(&mut self, id: D::NodeId, inherited: Inherited<'_>) -> usize {
        cascade_children(self.dom(), id)
            .into_iter()
            .map(|(child, counts)| self.subtree(child, inherited, counts))
            .sum()
    }

    pub(crate) fn element(
        &mut self,
        id: D::NodeId,
        inherited: Inherited<'_>,
        counts: TreeCounts,
    ) -> Resolved {
        let sources = self.sources;
        match sources.hints.descendant_alignment_for(id) {
            Some(alignment) => {
                self.plane.legacy_descendant_alignment.insert(id, alignment);
            },
            None => {
                self.plane.legacy_descendant_alignment.remove(&id);
            },
        }
        let page::Matches {
            mut matched,
            matched_custom,
            rule_candidates,
        } = page::collect(sources, id, inherited.containers, self.plane);
        if sources.style_set.is_page {
            matched.extend(table_heads::centered(self.dom(), id, inherited.style));
        }
        if let Some(page) = &mut self.plane.page {
            page.observe(id, &matched);
        }
        if let Some(element) = sources.tree.element(id) {
            let mark = sources.style_set.place_mark(&element, &rule_candidates);
            self.plane.set_place_mark(id, mark);
        }
        let (mut computed, custom, taken) = cascade_reporting_logical_properties(
            inherited.style,
            inherited.custom,
            &matched,
            &matched_custom,
            self.plane.color_context,
        );
        let probe = self.plane.explanation_probe.as_mut();
        if let Some(probe) = probe.filter(|probe| probe.node == id) {
            probe.record(matched, &computed, &custom, inherited.style.is_some());
        }
        let environment = self.environment(computed.writing_mode, counts, inherited.containers);
        let is_root = self.plane.root_element == Some(id);
        let root = if is_root {
            Root::Itself
        } else {
            Root::Other(self.plane.root_style())
        };
        let needed = lengths::compute(
            &mut computed,
            inherited.style,
            root,
            environment,
            self.text.as_deref_mut(),
        );
        let parent = needed
            .any()
            .then(|| flat_parent_element(self.dom(), id))
            .flatten();
        self.plane.note_needed_lengths(id, needed);
        self.plane
            .note_ancestor_lengths((id, None), &computed, taken, parent);
        if !crate::TABLE_LAYOUT {
            flatten_table_display(&mut computed);
        }
        if self.plane.in_top_layer(id) {
            top_layer::lift(&mut computed);
        }
        let adjustment = own_display::adjust(
            self.dom(),
            id,
            &mut computed,
            is_root,
            inherited.item,
            sources.style_set.is_page,
        );
        self.plane.keep_own_display(id, adjustment);
        if is_root {
            self.plane.values.insert(id, computed.clone());
        }
        let containers = self.own_container(id, &computed).map(|own| {
            std::iter::once(own)
                .chain(inherited.containers.iter().cloned())
                .collect()
        });
        let resolved = Resolved {
            children_are_items: computed.display.holds_items()
                || (computed.display == Display::Contents && inherited.item),
            computed,
            custom,
            containers,
        };
        let (pseudo_needed, pseudo_inheritance) = self.pseudo_elements(
            id,
            resolved.inherited(inherited.containers),
            counts,
            &rule_candidates,
        );
        self.plane
            .note_needed_lengths(id, needed.union(pseudo_needed));
        if inherits_explicitly(taken) || pseudo_inheritance {
            self.plane.explicit_inheritance.insert(id);
        } else {
            self.plane.explicit_inheritance.remove(&id);
        }
        resolved
    }

    fn environment(
        &self,
        writing_mode: WritingMode,
        counts: TreeCounts,
        containers: &[ContainerSnapshot],
    ) -> RelativeLengthEnvironment<'static> {
        let environment = RelativeLengthEnvironment::viewport(self.sources.device.viewport_sizes)
            .with_vertical_writing(writing_mode.is_vertical())
            .with_tree_counts(counts);
        match self.sources.containers {
            Some(_) => environment.with_containers(containers),
            None => environment,
        }
    }

    fn own_container(
        &mut self,
        id: D::NodeId,
        computed: &ComputedValues,
    ) -> Option<ContainerSnapshot> {
        if computed.container_type == ContainerType::Normal {
            return None;
        }
        let size = *self.sources.containers?.get(&id)?;
        let font = lengths::font_lengths(
            computed,
            self.query_lengths.font(),
            self.text.as_deref_mut(),
        );
        let root_font = lengths::font_lengths(
            self.plane.root_style().unwrap_or(computed),
            self.query_lengths.root_font(),
            self.text.as_deref_mut(),
        );
        Some(container_snapshot(computed, size, font, root_font))
    }

    fn pseudo_elements(
        &mut self,
        id: D::NodeId,
        inherited: Inherited<'_>,
        counts: TreeCounts,
        rule_candidates: &[u32],
    ) -> (MissingLengths, bool) {
        let mut needed = MissingLengths::default();
        let mut explicit_inheritance = false;
        for rules in self.pseudo_rules(id, inherited.containers, rule_candidates) {
            let pseudo = match rules.pseudo {
                GeneratedPseudo::Before => buckram::PseudoElement::Before,
                GeneratedPseudo::After => buckram::PseudoElement::After,
                GeneratedPseudo::Backdrop => buckram::PseudoElement::Backdrop,
                GeneratedPseudo::FirstLetter => {
                    let environment =
                        self.environment(WritingMode::HorizontalTb, counts, inherited.containers);
                    self.plane
                        .set_first_letter(id, rules.matched, rules.custom, environment);
                    continue;
                },
            };
            self.plane.generated.remove(&(id, pseudo));
            if rules.matched.is_empty() && rules.custom.is_empty() {
                continue;
            }
            let (mut style, _, taken) = cascade_reporting_logical_properties(
                inherited.style,
                inherited.custom,
                &rules.matched,
                &rules.custom,
                self.plane.color_context,
            );
            explicit_inheritance |= inherits_explicitly(taken);
            let environment = self.environment(style.writing_mode, counts, inherited.containers);
            let root = Root::Other(self.plane.root_style());
            let own_needed = lengths::compute(
                &mut style,
                inherited.style,
                root,
                environment,
                self.text.as_deref_mut(),
            );
            self.plane.note_ancestor_lengths(
                (id, Some(pseudo)),
                &style,
                taken,
                own_needed.any().then_some(id),
            );
            needed = needed.union(own_needed);
            let generates_boxes = inherited
                .style
                .is_some_and(|style| style.display != Display::None);
            if pseudo == buckram::PseudoElement::Backdrop {
                top_layer::lift_backdrop(&mut style);
                if generates_boxes && style.display != Display::None {
                    let entry = (style, String::new());
                    self.plane.generated.insert((id, pseudo), entry);
                }
                continue;
            }
            if generates_boxes
                && has_generated_box(&style)
                && let Some(text) = style
                    .content
                    .resolve(|name| generated_content_attribute(self.dom(), id, name))
            {
                self.plane.generated.insert((id, pseudo), (style, text));
            }
        }
        self.control_label(id, inherited);
        (needed, explicit_inheritance)
    }

    fn pseudo_rules(
        &self,
        id: D::NodeId,
        containers: &[ContainerSnapshot],
        rule_candidates: &[u32],
    ) -> [PseudoRules; 4] {
        let Sources {
            tree,
            style_set,
            device,
            scopes,
            ..
        } = self.sources;
        let mut pseudos = [
            GeneratedPseudo::Before,
            GeneratedPseudo::After,
            GeneratedPseudo::FirstLetter,
            GeneratedPseudo::Backdrop,
        ]
        .map(|pseudo| PseudoRules {
            pseudo,
            matched: Vec::new(),
            custom: Vec::new(),
        });
        let has_backdrop = self.plane.in_top_layer(id);
        let element = tree.element(id).expect("element kind has adapter");
        let element_scope = tree
            .dom()
            .containing_shadow_root(id)
            .map(|root| tree.dom().opaque_id(root));
        for &position in rule_candidates {
            let index = position as usize;
            let rule = &style_set.rules[index];
            if !rule.has_generated_pseudo() {
                continue;
            }
            let scope = scopes.scope_of(style_set, index);
            let same_scope =
                rule.origin() == Origin::UserAgent || scope.map(|(root, _)| root) == element_scope;
            let host = scope.and_then(|(_, host)| tree.element(host));
            let place = scopes.place(style_set, index, id);
            for rules in &mut pseudos {
                if rules.pseudo == GeneratedPseudo::Backdrop && !has_backdrop {
                    continue;
                }
                let mut declarations = rule.matched_declarations_scoped_for_pseudo(
                    &element,
                    device,
                    containers,
                    same_scope,
                    host,
                    Some(rules.pseudo),
                );
                place.give(&mut declarations);
                rules
                    .matched
                    .extend(with_source_url(declarations, style_set, index));
                let mut custom = rule.matched_custom_declarations_scoped_for_pseudo(
                    &element,
                    device,
                    containers,
                    same_scope,
                    host,
                    Some(rules.pseudo),
                );
                place.give_custom(&mut custom);
                rules.custom.append(&mut custom);
            }
        }
        pseudos
    }
}

fn inherits_explicitly(taken: PropertySet) -> bool {
    !taken.without(PropertySet::inherited()).is_empty()
}

fn has_generated_box(style: &ComputedValues) -> bool {
    match style.position {
        Position::Absolute | Position::Fixed => {
            matches!(style.display, Display::INLINE | Display::BLOCK)
                && style.content.single_image().is_none()
        },
        position => {
            style.display.is_inline_flow()
                && position == Position::Static
                && style.float == Float::None
        },
    }
}

pub(crate) fn container_snapshot(
    style: &ComputedValues,
    (width, height): (f32, f32),
    font: livery::values::FontLengths,
    root_font: livery::values::FontLengths,
) -> ContainerSnapshot {
    ContainerSnapshot {
        names: style.container_name.names().to_vec(),
        container_type: style.container_type,
        writing_mode: style.writing_mode,
        width,
        height,
        font,
        root_font,
    }
}

pub(crate) fn document_styles<D, P>(
    sources: Sources<'_, D, P>,
    text: Option<&mut TextSystem>,
) -> StylePlane<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    P: PresentationalHintProvider<D::NodeId>,
{
    let mut plane = page::prepare(sources);
    walk_document(sources, &mut plane, text);
    let counter_styles = sources.style_set.counter_styles(sources.device);
    resolve_counters(sources.tree.dom(), &counter_styles, &mut plane);
    plane.give_overflow_to_viewport(sources.tree.dom());
    plane.follow_editing_focus(sources.tree.dom(), sources.tree.interaction_states());
    plane
}

pub(super) fn walk_document<D, P>(
    sources: Sources<'_, D, P>,
    plane: &mut StylePlane<D::NodeId>,
    mut text: Option<&mut TextSystem>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    P: PresentationalHintProvider<D::NodeId>,
{
    let assumed = plane.page_is_unstyled();
    let mut walk = |plane: &mut StylePlane<D::NodeId>| {
        let document = sources.tree.dom().document();
        Walk::new(sources, plane, text.as_deref_mut()).subtree(
            document,
            Inherited::default(),
            TreeCounts::Deferred,
        );
    };
    walk(plane);
    if plane.page_is_unstyled() != assumed {
        plane.color_context = page::color_context(sources, plane.page_is_unstyled());
        walk(plane);
    }
}
