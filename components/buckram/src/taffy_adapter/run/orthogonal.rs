use super::sizes::AxisBasis;
use super::*;

impl AlgorithmRun<'_> {
    pub(super) fn orthogonal_space(&self, id: AlgorithmNodeId, horizontal: bool) -> f32 {
        let window = if horizontal {
            self.initial_containing_block.width
        } else {
            self.initial_containing_block.height
        };
        let around = self.boxes_around(id);
        let scroller = around.iter().find(|id| {
            let overflow = self.tree.nodes[id.index()].style.overflow;
            overflow.x.is_scroll_container() || overflow.y.is_scroll_container()
        });
        let container = around
            .first()
            .filter(|_| !self.has_an_open_area(id))
            .map_or(window, |&container| {
                self.space_inside(container, horizontal, window)
            });
        scroller.map_or(container, |&scroller| {
            container.min(self.space_inside(scroller, horizontal, window))
        })
    }

    fn boxes_around(&self, id: AlgorithmNodeId) -> Vec<AlgorithmNodeId> {
        let parent = |id: AlgorithmNodeId| self.tree.nodes[id.index()].parent;
        std::iter::successors(parent(id), |id| parent(*id))
            .filter(|id| {
                let node = &self.tree.nodes[id.index()];
                !node.block_style.anonymous && node.kind != AlgorithmKind::Leaf
            })
            .collect()
    }

    fn space_inside(&self, container: AlgorithmNodeId, horizontal: bool, window: f32) -> f32 {
        let axis = AxisBasis {
            horizontal,
            own: None,
            cross: None,
            known_cross: None,
        };
        let edges = self.used_edges(container, 0.0);
        self.extents(container, axis, &edges).space_within(window)
    }

    pub(super) fn has_an_open_area(&self, id: AlgorithmNodeId) -> bool {
        let parent = self.tree.nodes[id.index()].parent;
        parent.is_some_and(|parent| {
            matches!(
                self.tree.nodes[parent.index()].kind,
                AlgorithmKind::Grid | AlgorithmKind::Table
            )
        })
    }
}
