use super::block_layout::{is_by_ratio, known_block_is_definite, outer_size};
use super::flex_items::set_along;
use super::sizes::AxisBasis;
use super::*;

impl AlgorithmRun<'_> {
    pub(super) fn compute_container(
        &mut self,
        id: AlgorithmNodeId,
        inputs: LayoutInput,
    ) -> LayoutOutput {
        let style = self.tree.nodes[id.index()].block_style;
        let flow = style.flow;
        let horizontal = flow.is_horizontal();
        let inputs = self.without_a_guessed_block_size(id, inputs);
        let parent = PhysicalOptionalSize::from_taffy(inputs.parent_size);
        let stretches =
            style.stretches(!horizontal) && logical_optional_size(flow, parent).block.is_some();
        let containing = logical_optional_size(style.containing_flow, parent);
        let edges = self.used_edges(id, containing.inline.unwrap_or(0.0));
        let known = PhysicalOptionalSize::from_taffy(inputs.known_dimensions);
        let known = logical_optional_size(flow, known);
        let inline = match known.inline {
            Some(inline) => inline,
            None => self.own_inline_size(id, &inputs, &edges, false),
        };
        let asked = inputs.run_mode == RunMode::ComputeSize;
        if asked && (known.block.is_some() || inputs.axis == inline_axis(flow)) {
            let block = known.block.unwrap_or(0.0);
            return outer_size(flow, LogicalSize { inline, block });
        }
        let size = |inline, block| {
            let known = LogicalOptionalSize { inline, block };
            physical_optional_size(flow, known).into_taffy()
        };
        let is_contained = if horizontal {
            style.size_containment.height
        } else {
            style.size_containment.width
        };
        let parent = logical_optional_size(flow, parent);
        let axis = AxisBasis {
            horizontal: !horizontal,
            own: parent.block,
            cross: parent.inline,
            known_cross: Some(inline),
        };
        let extents = self.asked_extents(id, axis, &edges, &inputs);
        let limits = known
            .block
            .filter(|_| is_content_sizing_mode(inputs.sizing_mode))
            .map(|_| self.extents(id, axis, &edges))
            .filter(|limits| limits.limits_follow_content());
        let quirks_floor = self
            .quirks_floor(style, &edges, None)
            .map(|floor| extents.limited_by(floor, (floor - extents.padding_border).max(0.0)));
        let is_plain = style.aspect_ratio.is_none()
            && !stretches
            && !is_contained
            && quirks_floor.is_none()
            && self.quirks_height_basis(style, !horizontal).is_none();
        if is_plain && limits.is_none() && !style.is_limited_by_content(!horizontal) {
            let known_dimensions = size(Some(inline), known.block);
            return self.lay_out_container(
                id,
                LayoutInput {
                    known_dimensions,
                    ..inputs
                },
            );
        }
        let transferred = extents.definite_transferred();
        let is_definite = match known.block {
            Some(size) => known_block_is_definite(flow, &inputs) || is_by_ratio(size, transferred),
            None => extents.percentage_basis().is_some(),
        };
        let mut content_block = || {
            if is_contained {
                return style.contained_intrinsic_size.along(!horizontal);
            }
            let mut available_space = inputs.available_space;
            if transferred.is_some() && self.lines_wrap_across(id, horizontal) {
                let along_lines = if horizontal {
                    &mut available_space.height
                } else {
                    &mut available_space.width
                };
                *along_lines = taffy::AvailableSpace::MinContent;
            }
            let content = self.lay_out_container(
                id,
                LayoutInput {
                    run_mode: RunMode::ComputeSize,
                    sizing_mode: SizingMode::ContentSize,
                    axis: if horizontal {
                        taffy::RequestedAxis::Vertical
                    } else {
                        taffy::RequestedAxis::Horizontal
                    },
                    known_dimensions: size(Some(inline), None),
                    available_space,
                    ..inputs
                },
            );
            let content = flow.logical_size(border_box_size(&content)).block;
            (content - extents.padding_border).max(0.0)
        };
        let block = match (known.block.or(extents.definite()), limits) {
            (Some(size), Some(limits)) => limits.limited_by(size, content_block()),
            (Some(size), None) => size,
            (None, _) => extents.used_by(content_block()),
        };
        let block = quirks_floor.map_or(block, |floor| block.max(floor));
        if asked {
            return outer_size(flow, LogicalSize { inline, block });
        }
        let mut known_dimensions_are_definite = inputs.known_dimensions_are_definite;
        if horizontal {
            known_dimensions_are_definite.height = is_definite;
        } else {
            known_dimensions_are_definite.width = is_definite;
        }
        self.lay_out_container(
            id,
            LayoutInput {
                known_dimensions: size(Some(inline), Some(block)),
                known_dimensions_are_definite,
                ..inputs
            },
        )
    }

    fn without_a_guessed_block_size(
        &self,
        id: AlgorithmNodeId,
        mut inputs: LayoutInput,
    ) -> LayoutInput {
        let flow = self.tree.nodes[id.index()].block_style.flow;
        let horizontal = flow.is_horizontal();
        let is_definite = known_block_is_definite(flow, &inputs);
        let (known, axis) = if horizontal {
            (
                &mut inputs.known_dimensions.height,
                taffy::RequestedAxis::Vertical,
            )
        } else {
            (
                &mut inputs.known_dimensions.width,
                taffy::RequestedAxis::Horizontal,
            )
        };
        if known.is_some()
            && !is_definite
            && self.lines_wrap_across(id, horizontal)
            && self.is_asked_along_flex_line(id, axis) == Some(false)
        {
            *known = None;
        }
        inputs
    }

    pub(super) fn lay_out_container(
        &mut self,
        id: AlgorithmNodeId,
        inputs: LayoutInput,
    ) -> LayoutOutput {
        let node = &mut self.tree.nodes[id.index()];
        let limits = node.style.max_size;
        let in_blocks = !node.block_style.flow.is_horizontal();
        if node.block_style.min_size.along(in_blocks).is_keyword() {
            let unlimited = taffy::LengthPercentageAuto::auto();
            set_along(&mut node.style.max_size, in_blocks, unlimited);
        }
        let kind = node.kind;
        let output = self.with_quirks(super::super::quirks::QuirksSpace::default(), |run| {
            if kind == AlgorithmKind::Grid {
                run.compute_owned_grid_layout(id.into_taffy(), inputs)
            } else {
                let authored = run.settle_items(id, &inputs);
                let output = compute_flexbox_layout(run, id.into_taffy(), inputs);
                for (item, edges) in authored {
                    run.set_backend_edges(item, edges);
                }
                output
            }
        });
        let node = &mut self.tree.nodes[id.index()];
        node.style.max_size = limits;
        if inputs.run_mode == RunMode::PerformLayout {
            let first = output.baselines.first;
            node.line_baselines = Baselines { first, last: first };
        }
        output
    }
}
