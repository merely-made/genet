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
        let margin = self.nodes[id.index()].final_layout.margin;
        PhysicalSides {
            top: margin.top,
            right: margin.right,
            bottom: margin.bottom,
            left: margin.left,
        }
    }
}
