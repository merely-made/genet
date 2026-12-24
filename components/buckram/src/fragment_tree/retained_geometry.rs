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
