use super::content_basis::ContentBasis;
use super::sizes::AxisBasis;
use super::*;

impl AlgorithmRun<'_> {
    pub(in crate::taffy_adapter) fn keyword_limits(
        &mut self,
        item: AlgorithmNodeId,
        horizontal: bool,
        containing: PhysicalOptionalSize,
        known: PhysicalOptionalSize,
        room: f32,
    ) -> [Option<f32>; 2] {
        let style = self.tree.nodes[item.index()].block_style;
        let flow = style.flow;
        if horizontal != flow.is_horizontal() {
            let inline = logical_optional_size(flow, known).inline;
            let space = logical_optional_size(flow, containing).inline;
            let block = self.content_block_size(item, inline, space, containing);
            return [Some(block); 2];
        }
        let basis = logical_optional_size(style.containing_flow, containing).inline;
        let edges = self.used_edges(item, basis.unwrap_or(0.0));
        let space = logical_optional_size(flow, containing);
        let axis = AxisBasis {
            horizontal,
            own: space.inline,
            cross: space.block,
            known_cross: logical_optional_size(flow, known).block,
        };
        let extents = self.extents(item, axis, &edges);
        let content = self.own_content_sizes(item, ContentBasis::default(), &extents);
        let room = (room - extents.padding_border).max(0.0);
        let [_, minimum, maximum] = extents.border_boxes(room, content);
        [minimum, maximum]
    }

    pub(super) fn content_block_size(
        &mut self,
        item: AlgorithmNodeId,
        inline: Option<f32>,
        space: Option<f32>,
        containing: PhysicalOptionalSize,
    ) -> f32 {
        let style = self.tree.nodes[item.index()].block_style;
        let flow = style.flow;
        let basis = logical_optional_size(style.containing_flow, containing).inline;
        let edges = self.used_edges(item, basis.unwrap_or(0.0));
        let axis = AxisBasis {
            horizontal: !flow.is_horizontal(),
            own: None,
            cross: None,
            known_cross: inline,
        };
        if let Some(size) = self.extents(item, axis, &edges).by_ratio() {
            return size;
        }
        let known = LogicalOptionalSize {
            inline,
            block: None,
        };
        let available = AlgorithmSize::new(
            inline.or(space).map_or(
                AlgorithmAvailableSpace::MaxContent,
                AlgorithmAvailableSpace::Definite,
            ),
            AlgorithmAvailableSpace::MaxContent,
        );
        let output = self.compute_node(
            item,
            LayoutInput {
                run_mode: RunMode::ComputeSize,
                sizing_mode: SizingMode::ContentSizeForAutomaticMinimum,
                axis: if flow.is_horizontal() {
                    taffy::RequestedAxis::Vertical
                } else {
                    taffy::RequestedAxis::Horizontal
                },
                known_dimensions: physical_optional_size(flow, known).into_taffy(),
                known_dimensions_are_definite: DEFINITE,
                parent_size: containing.into_taffy(),
                available_space: physical_available_size(flow, available),
                vertical_margins_are_collapsible: taffy::Line::FALSE,
            },
        );
        flow.logical_size(border_box_size(&output)).block
    }
}
