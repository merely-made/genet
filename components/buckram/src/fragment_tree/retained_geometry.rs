use super::*;

impl Fragment {
    pub fn with_baselines(mut self, baselines: Baselines) -> Self {
        debug_assert!(Baselines::new(baselines.first, baselines.last).is_some());
        self.baselines = baselines;
        self
    }

    pub fn with_used_margins(mut self, margins: PhysicalSides<f32>) -> Self {
        self.used_margins = Some(margins);
        self
    }

    pub fn used_margins(&self) -> Option<PhysicalSides<f32>> {
        self.used_margins
    }

    pub fn with_used_padding(mut self, padding: Option<PhysicalSides<f32>>) -> Self {
        self.used_padding = padding;
        self
    }

    pub fn used_padding(&self) -> Option<PhysicalSides<f32>> {
        self.used_padding
    }
}

impl FragmentTree {
    pub fn record_used_edges(
        &mut self,
        id: FragmentId,
        margins: PhysicalSides<f32>,
        padding: Option<PhysicalSides<f32>>,
    ) {
        let slot = self.slots.get(&id).copied();
        if let Some(fragment) = slot.and_then(|slot| self.fragments.get_mut(slot)) {
            fragment.used_margins = Some(margins);
            fragment.used_padding = padding;
        }
    }
}
