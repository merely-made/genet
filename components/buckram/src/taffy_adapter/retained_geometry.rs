use super::*;

impl<Context, Source> AlgorithmTree<Context, Source> {
    pub fn layout(&self, id: AlgorithmNodeId) -> AlgorithmLayout {
        let layout = self.nodes[id.index()].final_layout;
        AlgorithmLayout {
            x: layout.location.x,
            y: layout.location.y,
            width: layout.size.width,
            height: layout.size.height,
        }
    }

    pub fn used_margins(&self, id: AlgorithmNodeId) -> PhysicalSides<f32> {
        physical_sides(self.nodes[id.index()].final_layout.margin)
    }

    pub fn used_padding(&self, id: AlgorithmNodeId) -> Option<PhysicalSides<f32>> {
        let node = &self.nodes[id.index()];
        node.has_used_edges
            .then(|| physical_sides(node.unrounded_layout.padding))
    }
}

fn physical_sides(rect: taffy::Rect<f32>) -> PhysicalSides<f32> {
    PhysicalSides {
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
        left: rect.left,
    }
}
