use std::sync::Arc;

use crate::text::prepared::PreparedInlineGroup;

use super::*;

pub(super) struct TextBatch {
    record_timings: bool,
    collect_ns: u64,
    pending: Vec<Arc<PreparedInlineGroup>>,
}

impl TextBatch {
    pub(super) fn new(record_timings: bool) -> Self {
        Self {
            record_timings,
            collect_ns: 0,
            pending: Vec::new(),
        }
    }

    pub(super) fn collect<D>(
        &mut self,
        dom: &D,
        styles: &StylePlane<D::NodeId>,
        boxes: &GeneratedBoxTree<D::NodeId>,
        roots: &[BoxId],
        style: &ComputedValues,
    ) -> Arc<PreparedInlineGroup>
    where
        D: LayoutDom,
        D::NodeId: Copy + Eq + Hash,
    {
        let start = self.record_timings.then(std::time::Instant::now);
        let prepared = Arc::new(PreparedInlineGroup::collect(
            dom, styles, boxes, roots, style,
        ));
        self.collect_ns = self.collect_ns.saturating_add(start.map_or(0, |start| {
            u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX)
        }));
        self.pending.push(Arc::clone(&prepared));
        prepared
    }

    pub(super) fn flush(&mut self, text: &mut TextSystem) {
        text.account_collection_ns(std::mem::take(&mut self.collect_ns));
        text.shape_groups(&std::mem::take(&mut self.pending));
    }
}

pub(super) fn check_errors(
    tree: &AlgorithmTree<InlineMeasure, Vec<BoxId>>,
) -> Result<(), LayoutError> {
    for node in tree.node_ids() {
        if let Some(error) = tree
            .context(node)
            .and_then(|context| context.shape_error.as_ref())
        {
            return Err(error.clone());
        }
    }
    Ok(())
}
