// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

impl AlgorithmCore {
    /// Keep the original row measurements for every repeated layout.
    pub fn set_table_column_rows(&mut self, id: AlgorithmNodeId, layout: &crate::TableBlockLayout) {
        self.nodes[id.index()].table_rows = crate::multicol::TableRows::new(layout).map(Box::new);
    }

    /// Publish a table algorithm's used grid width to its generated wrapper.
    ///
    /// Backend root setup may offer the containing width as a provisional
    /// known dimension. The table grid is the standards-owned authority for
    /// its wrapper's border-edge width, so this explicit carrier outranks that
    /// provisional value when Buckram admits the wrapper as a block child.
    pub fn set_table_wrapper_inline_size(&mut self, id: AlgorithmNodeId, size: f32) {
        assert!(
            size.is_finite() && size >= 0.0,
            "a table wrapper inline size must be finite and non-negative"
        );
        let node = &mut self.nodes[id.index()];
        node.table_wrapper_inline_size = Some(size);
        let size = BlockSizeValue::Length(FlowLength::px(size));
        if node.block_style.flow.is_horizontal() {
            node.block_style.size.width = size;
        } else {
            node.block_style.size.height = size;
        }
        node.cache.clear();
    }
}
