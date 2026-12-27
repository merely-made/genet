use super::sizes::Extents;
use super::*;

pub(super) struct ColumnFrame {
    pub(super) tracks: crate::ColumnTracks,
    pub(super) fill: crate::MulticolFill,
    pub(super) flow: FlowAxes,
    pub(super) edges: PhysicalSides<f32>,
    pub(super) available_inline: f32,
    pub(super) content_block: Option<f32>,
    pub(super) flow_block: f32,
    pub(super) extents: Extents,
    pub(super) outer: Option<(f32, f32)>,
}

impl ColumnFrame {
    fn layout(
        &self,
        runs: Vec<crate::multicol::ColumnRun>,
        limit: Option<f32>,
        source_block: f32,
    ) -> crate::BlockColumnLayout {
        crate::BlockColumnLayout::new(
            self.tracks,
            runs,
            limit,
            self.fill,
            self.flow.physical_size(LogicalSize {
                inline: self.tracks.inline_size,
                block: source_block,
            }),
            crate::PhysicalOffset {
                x: self.edges.left,
                y: self.edges.top,
            },
            self.available_inline,
            self.flow.logical_sides(self.edges),
        )
    }

    fn limit(&self, natural: f32) -> Option<f32> {
        self.content_block.or_else(|| {
            let decoration = self.extents.padding_border;
            let maximum = self.extents.maximum(natural)?;
            (maximum < natural + decoration).then_some((maximum - decoration).max(0.0))
        })
    }
}

impl AlgorithmRun<'_> {
    pub(super) fn format_columns(
        &self,
        id: AlgorithmNodeId,
        frame: ColumnFrame,
        placed: &mut [PlacedChild],
        mut boundaries: Vec<(usize, f32)>,
    ) -> crate::BlockColumnLayout {
        if !boundaries.is_empty() {
            let mut layout = frame.layout(Vec::new(), frame.content_block, frame.flow_block);
            boundaries.push((placed.len(), frame.flow_block));
            self.format_column_sections(
                &mut layout,
                placed,
                frame.flow,
                frame.content_block,
                frame.outer,
                boundaries,
            );
            return layout;
        }
        let parent = |id: AlgorithmNodeId| self.tree.nodes[id.index()].parent;
        let nested = std::iter::successors(parent(id), |id| parent(*id))
            .any(|id| self.tree.nodes[id.index()].columns.is_some());
        let mut runs = Vec::new();
        self.collect_column_siblings(
            placed.iter().map(|child| (child.child, child.logical_rect)),
            frame.tracks.inline_size,
            frame.flow,
            frame.fill != crate::MulticolFill::Auto && frame.content_block.is_none(),
            nested,
            &mut runs,
        );
        let mut runs = spanners::merge_runs(runs);
        if let Some(first) = runs.first_mut() {
            first.start = first.start.min(0.0);
        }
        let natural = runs.last_mut().map_or(frame.flow_block, |last| {
            last.end = last.end.max(frame.flow_block);
            last.end
        });
        let limit = frame.limit(natural);
        frame.layout(runs, limit, natural)
    }

    pub(super) fn format_line_columns(
        &self,
        id: AlgorithmNodeId,
        content_block: Option<f32>,
        available_inline: f32,
        insets: LogicalSides<f32>,
        outer_limit: Option<f32>,
    ) -> Option<crate::BlockColumnLayout> {
        let node = &self.tree.nodes[id.index()];
        let input = node.columns?;
        let [child] = node.children.as_slice() else {
            return None;
        };
        crate::BlockColumnLayout::from_direct_lines(
            &self.tree.nodes[child.index()].column_lines,
            input,
            content_block,
            node.block_style.flow,
            available_inline,
            insets,
            outer_limit,
        )
    }
}
