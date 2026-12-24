use livery::values::{ContainerType, FontLengths, RelativeLengthEnvironment};

use super::{lengths::Root, *};
use crate::{TextSystem, placement::flat_parent_element};

const PSEUDO_ELEMENTS: [buckram::PseudoElement; 3] = [
    buckram::PseudoElement::Before,
    buckram::PseudoElement::After,
    buckram::PseudoElement::Marker,
];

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

    pub(crate) fn waits_for_containers(&self) -> bool {
        !self.contained && self.needed_lengths.values().any(|needed| needed.containers())
    }

    pub(super) fn waits_for_fonts_at(&self, id: Id) -> bool {
        !self.measured
            && self
                .needed_lengths
                .get(&id)
                .is_some_and(|needed| needed.fonts())
    }

    pub(super) fn waits_for_containers_at(&self, id: Id) -> bool {
        !self.contained
            && self
                .needed_lengths
                .get(&id)
                .is_some_and(|needed| needed.containers())
    }

    pub(crate) fn recomputed_with<D: LayoutDom<NodeId = Id>>(
        &self,
        dom: &D,
        id: Id,
        viewport: ViewportSizes,
        values: impl IntoIterator<Item = (PropertyId, PropertyValue)>,
    ) -> Option<ComputedValues> {
        let mut style = self.values.get(&id)?.clone();
        for (property, value) in values {
            let _ = style.set(property, value);
        }
        let parent = flat_parent_element(dom, id);
        let counts = cascade_children(dom, parent.unwrap_or_else(|| dom.document()))
            .into_iter()
            .find_map(|(child, counts)| (child == id).then_some(counts))
            .unwrap_or(TreeCounts::Deferred);
        let environment = RelativeLengthEnvironment::container_fallback(viewport)
            .with_vertical_writing(style.writing_mode.is_vertical())
            .with_tree_counts(counts);
        let parent = parent.and_then(|parent| self.values.get(&parent));
        lengths::compute(&mut style, parent, self.root_for(id), environment, None);
        Some(style)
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
        self.contained = true;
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
            style.resolve_relative_lengths_in_place(
                environment
                    .with_containers(containers)
                    .with_vertical_writing(style.writing_mode.is_vertical()),
            );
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
                own = Some(std::iter::once(snapshot).chain(outer.iter().cloned()).collect());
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
