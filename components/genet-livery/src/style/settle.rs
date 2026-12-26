use livery::values::{ContainerType, FontLengths, RelativeLengthEnvironment};

use super::{lengths::Root, *};
use crate::{TextSystem, placement::flat_parent_element};

const PSEUDO_ELEMENTS: [buckram::PseudoElement; 4] = [
    buckram::PseudoElement::Before,
    buckram::PseudoElement::After,
    buckram::PseudoElement::Marker,
    buckram::PseudoElement::Backdrop,
];

pub(super) const TARGETS: [Option<buckram::PseudoElement>; 4] = [
    None,
    Some(buckram::PseudoElement::Before),
    Some(buckram::PseudoElement::After),
    Some(buckram::PseudoElement::Backdrop),
];

pub(crate) struct SiblingCounts<Id>(HashMap<Option<Id>, HashMap<Id, TreeCounts>>);

impl<Id> Default for SiblingCounts<Id> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<Id: Copy + Eq + Hash> SiblingCounts<Id> {
    pub(crate) fn of<D: LayoutDom<NodeId = Id>>(&mut self, dom: &D, id: Id) -> TreeCounts {
        let parent = flat_parent_element(dom, id);
        let children = self.0.entry(parent).or_insert_with(|| {
            let parent = parent.unwrap_or_else(|| dom.document());
            cascade_children(dom, parent).into_iter().collect()
        });
        children.get(&id).copied().unwrap_or(TreeCounts::Deferred)
    }
}

impl<Id: Copy + Eq + Hash> StylePlane<Id> {
    pub(crate) fn root_style(&self) -> Option<&ComputedValues> {
        self.values.get(self.root_element.as_ref()?)
    }

    pub(super) fn root_for(&self, id: Id) -> Root<'_> {
        if self.root_element == Some(id) {
            Root::Itself
        } else {
            Root::Other(self.root_style())
        }
    }

    pub(crate) fn containers(&self) -> impl Iterator<Item = (Id, &ComputedValues)> {
        self.values
            .iter()
            .filter(|(_, style)| style.container_type != ContainerType::Normal)
            .map(|(id, style)| (*id, style))
    }

    pub(crate) fn depends_on_fonts(&self) -> bool {
        self.needed_lengths.values().any(|needed| needed.fonts())
    }

    fn depends_on_containers(&self) -> bool {
        self.needed_lengths
            .values()
            .any(|needed| needed.containers())
    }

    pub(crate) fn waits_for_containers(&self) -> bool {
        self.container_sizes.is_none() && self.depends_on_containers()
    }

    pub(crate) fn container_sizes_in_use(&self) -> Option<&ContainerSizes<Id>> {
        self.container_sizes
            .as_deref()
            .filter(|_| self.depends_on_containers())
    }

    pub(super) fn waits_for_fonts_at(&self, id: Id) -> bool {
        !self.measured
            && self
                .needed_lengths
                .get(&id)
                .is_some_and(|needed| needed.fonts())
    }

    pub(super) fn waits_for_containers_at(&self, id: Id) -> bool {
        self.container_sizes.is_none()
            && self
                .needed_lengths
                .get(&id)
                .is_some_and(|needed| needed.containers())
    }

    pub(super) fn note_needed_lengths(&mut self, id: Id, needed: MissingLengths) {
        if needed.any() {
            self.needed_lengths.insert(id, needed);
        } else {
            self.needed_lengths.remove(&id);
        }
    }

    pub(super) fn note_ancestor_lengths(
        &mut self,
        target: StyleTarget<Id>,
        style: &ComputedValues,
        taken: PropertySet,
        parent: Option<Id>,
    ) {
        let taken = match parent.filter(|parent| self.needed_lengths.contains_key(parent)) {
            Some(parent) => taken
                .iter()
                .filter(|property| {
                    property.resolves_relative_lengths() && lengths::is_open(style, *property)
                })
                .map(|property| (property, self.declarer(parent, property)))
                .collect(),
            None => Vec::new(),
        };
        if taken.is_empty() {
            self.ancestor_lengths.remove(&target);
        } else {
            self.ancestor_lengths.insert(target, taken);
        }
    }

    pub(crate) fn ancestor_lengths_of(&self, target: StyleTarget<Id>) -> &[(PropertyId, Id)] {
        self.ancestor_lengths
            .get(&target)
            .map_or(&[], Vec::as_slice)
    }

    fn declarer(&self, id: Id, property: PropertyId) -> Id {
        self.ancestor_lengths_of((id, None))
            .iter()
            .find_map(|(taken, declarer)| (*taken == property).then_some(*declarer))
            .unwrap_or(id)
    }

    fn settle_ancestor_lengths(&mut self) {
        let mut settled = Vec::new();
        for (target, taken) in &self.ancestor_lengths {
            for (property, declarer) in taken {
                if let Some(style) = self.values.get(declarer) {
                    settled.push((*target, *property, style.get(*property)));
                }
            }
        }
        for (target, property, value) in settled {
            if let Some(style) = self.style_of_mut(target) {
                let _ = style.set(property, value);
            }
        }
        if self.measured && self.container_sizes.is_some() {
            self.ancestor_lengths.clear();
        }
    }

    pub(crate) fn recompute(
        &self,
        style: &mut ComputedValues,
        (id, pseudo): StyleTarget<Id>,
        parent: Option<&ComputedValues>,
        viewport: ViewportSizes,
        counts: TreeCounts,
        text: &mut TextSystem,
    ) {
        let environment = RelativeLengthEnvironment::container_fallback(viewport)
            .with_vertical_writing(style.writing_mode.is_vertical())
            .with_tree_counts(counts);
        let root = match pseudo {
            None => self.root_for(id),
            Some(_) => Root::Other(self.root_style()),
        };
        style.compute_alignment(parent);
        lengths::compute(style, parent, root, environment, Some(text));
    }

    pub(crate) fn measure_fonts(&mut self, text: &mut TextSystem, viewport: ViewportSizes) {
        if self.measured {
            return;
        }
        self.invalidate_used_colors();
        let root = self.root_style().cloned();
        let waiting = self
            .needed_lengths
            .iter()
            .filter_map(|(id, needed)| needed.fonts().then_some(*id));
        for id in waiting {
            let around = Root::Other(root.as_ref());
            if let Some(style) = self.values.get_mut(&id) {
                let root = if self.root_element == Some(id) {
                    Root::Itself
                } else {
                    around
                };
                lengths::measure(style, root, viewport, text);
            }
            for pseudo in PSEUDO_ELEMENTS {
                if let Some((style, _)) = self.generated.get_mut(&(id, pseudo)) {
                    lengths::measure(style, around, viewport, text);
                }
            }
        }
        self.measured = true;
        self.settle_ancestor_lengths();
    }

    pub(crate) fn resolve_containers<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        viewport: ViewportSizes,
        sizes: &ContainerSizes<Id>,
    ) {
        self.invalidate_used_colors();
        let environment = RelativeLengthEnvironment::viewport(viewport);
        self.resolve_containers_at(dom, dom.document(), environment, sizes, &[]);
        self.container_sizes = Some(Arc::new(sizes.clone()));
        self.settle_ancestor_lengths();
    }

    fn resolve_containers_at<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        id: Id,
        environment: RelativeLengthEnvironment<'_>,
        sizes: &ContainerSizes<Id>,
        outer: &[ContainerSnapshot],
    ) {
        let waits = self.waits_for_containers_at(id);
        let resolve = |style: &mut ComputedValues, containers: &[ContainerSnapshot]| {
            let environment = environment
                .with_containers(containers)
                .with_vertical_writing(style.writing_mode.is_vertical());
            lengths::resolve(style, environment);
        };
        let mut own: Option<Vec<ContainerSnapshot>> = None;
        if let Some(style) = self.values.get_mut(&id) {
            if waits {
                resolve(style, outer);
            }
            if style.container_type != ContainerType::Normal
                && let Some(size) = sizes.get(&id)
            {
                let unknown = FontLengths::UNKNOWN;
                let snapshot = container_snapshot(style, *size, unknown, unknown);
                own = Some(
                    std::iter::once(snapshot)
                        .chain(outer.iter().cloned())
                        .collect(),
                );
            }
        }
        let around = own.as_deref().unwrap_or(outer);
        if waits {
            for pseudo in PSEUDO_ELEMENTS {
                if let Some((style, _)) = self.generated.get_mut(&(id, pseudo)) {
                    resolve(style, around);
                }
            }
        }
        if let Some(letter) = self.first_letter.get_mut(&id) {
            letter.set_containers(environment.with_containers(around));
        }
        for child in dom.flat_children(id) {
            crate::with_recursion_stack(|| {
                self.resolve_containers_at(dom, child, environment, sizes, around);
            });
        }
    }
}
