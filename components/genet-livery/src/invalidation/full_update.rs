use super::*;

impl<Id: Copy + Eq + Hash> IncrementalStyle<Id> {
    #[expect(
        clippy::too_many_arguments,
        reason = "the inputs of a cascade and what made it necessary"
    )]
    pub(super) fn full_update<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        style_set: &StyleSet,
        device: &Device,
        states: &InteractionStates<Id>,
        text: Option<&mut TextSystem>,
        stylesheet_invalidated: bool,
        device_invalidated: bool,
    ) -> RestyleStats {
        self.restyled = None;
        self.restyles += 1;
        self.plane = resolve_styles_in(dom, style_set, device, states, None, text);
        self.initialized = true;
        self.force_full = false;
        self.stylesheet_generation = style_set.generation();
        self.interaction_generation = states.generation();
        self.device = Some(*device);
        let total = self.plane.len();
        self.last_stats = RestyleStats {
            snapshots: self.snapshots.len(),
            hints: usize::from(total > 0),
            restyled_elements: total,
            selector_elements: total,
            total_elements: total,
            full_document: total > 0,
            stylesheet_invalidated,
            device_invalidated,
        };
        self.last_stats
    }
}
