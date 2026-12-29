use taffy::RequestedAxis;

use super::*;

impl AlgorithmRun<'_> {
    pub(super) fn compute_replaced_leaf(
        &mut self,
        leaf: AlgorithmNodeId,
        inputs: LayoutInput,
    ) -> LayoutOutput {
        let natural = self.content.measure(
            leaf,
            AlgorithmSize::new(None, None),
            AlgorithmSize::new(
                AlgorithmAvailableSpace::MaxContent,
                AlgorithmAvailableSpace::MaxContent,
            ),
            None,
        );
        let containing = logical_optional_size(
            self.tree.nodes[leaf.index()].block_style.containing_flow,
            PhysicalOptionalSize::from_taffy(inputs.parent_size),
        );
        let edges = self.used_edges(leaf, containing.inline.unwrap_or(0.0));
        let padding_border = PhysicalSize {
            width: edges.inside(true),
            height: edges.inside(false),
        };
        let asked = match (inputs.sizing_mode, inputs.axis) {
            (SizingMode::InherentSize, _) | (_, RequestedAxis::Both) => None,
            (_, axis) => Some(axis == RequestedAxis::Horizontal),
        };
        let style = self.tree.nodes[leaf.index()].block_style;
        let asked = asked.filter(|horizontal| {
            self.is_asked_along_flex_line(leaf, inputs.axis) != Some(false)
                || !style.is_limited_by_content(*horizontal)
        });
        let stretches_across = asked.is_some_and(|horizontal| {
            style.size.along(horizontal) == BlockSizeValue::Stretch
                && self.is_asked_along_flex_line(leaf, inputs.axis) == Some(false)
        });
        let inside = |size: Option<f32>, horizontal| {
            size.map(|size| (size - edges.inside(horizontal)).max(0.0))
        };
        let content = |sizes: crate::BlockDimensions<Option<f32>>| {
            crate::BlockDimensions::new(inside(sizes.width, true), inside(sizes.height, false))
        };
        let unasked = |sizes: crate::BlockDimensions<Option<f32>>| {
            crate::BlockDimensions::new(
                sizes.width.filter(|_| asked != Some(true)),
                sizes.height.filter(|_| asked != Some(false)),
            )
        };
        let mut parent = PhysicalOptionalSize::from_taffy(inputs.parent_size);
        parent.height = parent
            .height
            .or_else(|| self.quirks_height_basis(style, false));
        let [size, minimum, maximum] = self.outer_sizes(leaf, parent, &edges).map(content);
        let preferred = if stretches_across {
            size
        } else {
            unasked(size)
        };
        let known = inputs.known_dimensions;
        let mut replaced = crate::ReplacedBox {
            natural: PhysicalSize {
                width: natural.width,
                height: natural.height,
            },
            ratio: style.aspect_ratio,
            padding_border,
            preferred: crate::BlockDimensions::new(
                inside(known.width, true).or(preferred.width),
                inside(known.height, false).or(preferred.height),
            ),
            minimum: unasked(minimum),
            maximum: unasked(maximum),
        };
        let limits = replaced.limits_by_content(style);
        [replaced.minimum, replaced.maximum] = limits.map(unasked);
        let used = replaced.content_size();
        LayoutOutput::from_outer_size(taffy::Size {
            width: used.width + padding_border.width,
            height: used.height + padding_border.height,
        })
    }
}
