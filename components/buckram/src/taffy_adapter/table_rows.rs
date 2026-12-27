use super::*;

impl AlgorithmCore {
    pub fn set_table_column_rows(&mut self, id: AlgorithmNodeId, layout: &crate::TableBlockLayout) {
        self.nodes[id.index()].table_rows = crate::multicol::TableRows::new(layout).map(Box::new);
    }

    pub fn set_table_wrapper_inline_size(&mut self, id: AlgorithmNodeId, size: f32) {
        assert!(
            size.is_finite() && size >= 0.0,
            "a table wrapper inline size must be finite and non-negative"
        );
        let node = &mut self.nodes[id.index()];
        node.table_wrapper_inline_size = Some(size);
        let horizontal = node.block_style.flow.is_horizontal();
        self.set_size(id, horizontal, size);
    }

    pub fn set_table_wrapper_intrinsic_sizes(
        &mut self,
        id: AlgorithmNodeId,
        sizes: IntrinsicSizes,
    ) {
        self.nodes[id.index()].table_wrapper_intrinsic_sizes = Some(sizes);
    }
}
