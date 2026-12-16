// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Block containers that are grid items, formatted by Buckram.
//!
//! The grid asks for a size or a layout at a grid area. The item's inline
//! size is settled first, in the item's own flow, and the block formatter
//! runs at that size. A shape this cannot answer returns its deferral, and
//! the backend's block layout answers that one query.

use super::*;

/// What the parent's algorithm settled about a block formatting root.
#[derive(Clone, Copy)]
pub(super) struct BlockRoot {
    /// The containing block's inline size, for percentage edges.
    pub(super) containing_inline: f32,
    /// The deferral to return when an orthogonal shrink-to-fit root has no
    /// intrinsic answer.
    pub(super) orthogonal_shrink_to_fit: Option<BlockDeferral>,
    /// Whether percentages inside resolve against a known block size. One
    /// measured from content is used but not definite.
    pub(super) block_size_is_definite: bool,
}

impl AlgorithmRun<'_> {
    /// Whether the node is a grid container's child: an item, or a
    /// positioned box the grid pass gives a static size.
    pub(super) fn is_grid_child(&self, node: AlgorithmNodeId) -> bool {
        self.tree.nodes[node.index()]
            .parent
            .is_some_and(|parent| self.tree.nodes[parent.index()].kind == AlgorithmKind::Grid)
    }

    pub(super) fn compute_grid_item_block(
        &mut self,
        node: AlgorithmNodeId,
        inputs: LayoutInput,
    ) -> Result<LayoutOutput, BlockDeferral> {
        if self.table_wrapper_inline_size(node).is_some() {
            return Err(BlockDeferral::BackendSizingMode);
        }
        let authored = self.tree.nodes[node.index()].block_style;
        let flow = authored.flow;
        let known = logical_optional_size(
            flow,
            PhysicalOptionalSize::from_taffy(inputs.known_dimensions),
        );
        let style = grid_item_style(authored, known);
        if let Some(deferral) = style.deferral() {
            return Err(deferral);
        }
        let parent = PhysicalOptionalSize::from_taffy(inputs.parent_size);
        // An indefinite area resolves percentage edges to zero, as the
        // grid's own contributions do.
        let containing_inline = logical_optional_size(style.containing_flow, parent)
            .inline
            .unwrap_or(0.0);
        let own_inline_axis = if flow.is_horizontal() {
            taffy::RequestedAxis::Horizontal
        } else {
            taffy::RequestedAxis::Vertical
        };
        let available = match logical_available_size(flow, inputs.available_space).width {
            // An inline size is open under a block-size query only when the
            // item is orthogonal: the grid sizes the inline axis first.
            // Min-content space is then the item's own keyword, or else the
            // grid's marker for whose contribution it wants, which does not
            // limit the item's lines.
            AlgorithmAvailableSpace::MinContent
                if inputs.axis != own_inline_axis
                    && intrinsic_inline_dimension(authored.size, flow)
                        != BlockSizeValue::MinContent =>
            {
                AlgorithmAvailableSpace::MaxContent
            },
            available => available,
        };
        let inline = match known.inline {
            Some(inline) => inline,
            None => {
                let basis = logical_optional_size(flow, parent);
                let definite_block = known.block.is_some()
                    || block_dimension(style.size, flow)
                        .resolve_definite(basis.block)
                        .is_some();
                if definite_block && self.ratio_follows_block_percentage(node, flow) {
                    return Err(BlockDeferral::IntrinsicSize);
                }
                self.grid_item_inline_size(node, style, basis.inline, available, containing_inline)?
            },
        };
        if inputs.run_mode == RunMode::ComputeSize && inputs.axis == own_inline_axis {
            let size = LogicalOptionalSize {
                inline: Some(inline),
                block: Some(known.block.unwrap_or(0.0)),
            };
            return Ok(LayoutOutput::from_outer_size(
                physical_optional_size(flow, size)
                    .into_taffy()
                    .map(|size| size.unwrap_or(0.0)),
            ));
        }

        let definite = inputs.known_dimensions_are_definite;
        let root = BlockRoot {
            containing_inline,
            orthogonal_shrink_to_fit: None,
            block_size_is_definite: known.block.is_none()
                || if flow.is_horizontal() {
                    definite.height
                } else {
                    definite.width
                },
        };
        let known_dimensions = physical_optional_size(
            flow,
            LogicalOptionalSize {
                inline: Some(inline),
                block: known.block,
            },
        )
        .into_taffy();
        // Min-content space in the block axis only marks whose contribution
        // the grid wants; content stacks there without a limit.
        let mut available_space = inputs.available_space;
        let block_space = if flow.is_horizontal() {
            &mut available_space.height
        } else {
            &mut available_space.width
        };
        if *block_space == taffy::AvailableSpace::MinContent {
            *block_space = taffy::AvailableSpace::MaxContent;
        }
        if inputs.run_mode == RunMode::ComputeSize {
            self.mark_layouts_stale(node);
        }
        self.format_owned_block(
            node,
            style,
            LayoutInput {
                known_dimensions,
                available_space,
                ..inputs
            },
            root,
        )
    }

    /// Formatting writes the children's rectangles even for a size query, so
    /// no layout cached at the item or above it describes them any more.
    fn mark_layouts_stale(&mut self, node: AlgorithmNodeId) {
        let mut next = Some(node);
        while let Some(node) = next {
            let node = &mut self.tree.nodes[node.index()];
            node.layout_is_stale = true;
            next = node.parent;
        }
    }

    /// Run `layout` for a grid's contents. They are formatting contexts of
    /// their own: no float or line state from around the grid reaches them,
    /// and an enclosing column's limit does not fragment them.
    pub(in crate::taffy_adapter) fn inside_grid<T>(
        &mut self,
        layout: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let line_constraints = self.line_constraints.take();
        let nested_float_state = self.nested_float_state.take();
        let column_block_limit = self.column_block_limit.take();
        let column_block_start = std::mem::take(&mut self.column_block_start);
        let result = layout(self);
        self.line_constraints = line_constraints;
        self.nested_float_state = nested_float_state;
        self.column_block_limit = column_block_limit;
        self.column_block_start = column_block_start;
        result
    }

    /// The border-box inline size of an item the grid left unsized in its
    /// own inline axis: the preferred size, else its content at the offered
    /// space, clamped.
    fn grid_item_inline_size(
        &mut self,
        node: AlgorithmNodeId,
        style: BlockStyle,
        basis: Option<f32>,
        available: AlgorithmAvailableSpace,
        containing_inline: f32,
    ) -> Result<f32, BlockDeferral> {
        let flow = style.flow;
        let edges = style.content_logical_padding_border(containing_inline);
        let padding_border = edges.inline_start + edges.inline_end;
        let minimum = intrinsic_inline_dimension(style.min_size, flow);
        let maximum = intrinsic_inline_dimension(style.max_size, flow);
        let preferred = resolve_outer_dimension(
            intrinsic_inline_dimension(style.size, flow),
            minimum,
            maximum,
            basis,
            padding_border,
            style.box_sizing,
        );
        if let Some(preferred) = preferred {
            return Ok(preferred);
        }
        let content = self.grid_item_intrinsic_sizes(node, style, containing_inline)?;
        let min_content = content.min_content + padding_border;
        let max_content = content.max_content + padding_border;
        let size = match available {
            AlgorithmAvailableSpace::MinContent => min_content,
            AlgorithmAvailableSpace::MaxContent => max_content,
            AlgorithmAvailableSpace::Definite(space) => space.max(min_content).min(max_content),
        };
        Ok(clamp_outer_dimension(
            size,
            minimum,
            maximum,
            basis,
            padding_border,
            style.box_sizing,
        ))
    }

    /// Whether a box inside turns a percentage block size into an inline size
    /// through its ratio. The intrinsic query does not carry the item's
    /// definite block size down to it.
    fn ratio_follows_block_percentage(&self, node: AlgorithmNodeId, flow: FlowAxes) -> bool {
        self.tree.nodes[node.index()].children.iter().any(|&child| {
            let style = self.tree.nodes[child.index()].block_style;
            if style.is_out_of_flow() {
                return false;
            }
            let percentage = [style.size, style.min_size, style.max_size]
                .into_iter()
                .any(|size| {
                    matches!(block_dimension(size, flow),
                        BlockSizeValue::Length(length) if length.percentage != 0.0)
                });
            ((style.replaced || style.aspect_ratio.is_some()) && percentage)
                || self.ratio_follows_block_percentage(child, flow)
        })
    }

    /// The item's min-content and max-content inline sizes in its own flow.
    fn grid_item_intrinsic_sizes(
        &mut self,
        node: AlgorithmNodeId,
        style: BlockStyle,
        containing_inline: f32,
    ) -> Result<IntrinsicSizes, BlockDeferral> {
        if self.tree.nodes[node.index()].columns.is_some() {
            return Err(BlockDeferral::IntrinsicSize);
        }
        let mut query = with_percentage_edges_resolved(style, containing_inline);
        query.containing_flow = query.flow;
        if query.flow.is_horizontal() {
            query.size.width = BlockSizeValue::Auto;
        } else {
            query.size.height = BlockSizeValue::Auto;
        }
        // The node briefly holds the query's style, so an answer measured
        // under its authored style must not be read, nor this one kept.
        let state = &mut self.tree.nodes[node.index()];
        let authored = std::mem::replace(&mut state.block_style, query);
        let cached = state.intrinsic_inline_sizes.take();
        let result = if self.tree.intrinsic_subtree_admitted(node, true, false) {
            let leaves = std::mem::replace(&mut self.fixed_leaf_intrinsics_enabled, true);
            let sizes = self.measure_intrinsic_inline_subtree(node, None);
            self.fixed_leaf_intrinsics_enabled = leaves;
            sizes
        } else {
            Err(BlockDeferral::IntrinsicSize)
        };
        let state = &mut self.tree.nodes[node.index()];
        state.block_style = authored;
        state.intrinsic_inline_sizes = cached;
        result
    }
}

fn block_dimension(
    dimensions: crate::BlockDimensions<BlockSizeValue>,
    flow: FlowAxes,
) -> BlockSizeValue {
    if flow.is_horizontal() {
        dimensions.height
    } else {
        dimensions.width
    }
}

/// `style` as a grid item's formatting root. `float` and `clear` do not
/// apply to a grid item, and its sizing keywords reach it as the space the
/// grid offers.
fn grid_item_style(mut style: BlockStyle, known: LogicalOptionalSize) -> BlockStyle {
    let without_keyword = |value: BlockSizeValue, initial: BlockSizeValue| match value {
        BlockSizeValue::MinContent | BlockSizeValue::MaxContent | BlockSizeValue::FitContent(_) => {
            initial
        },
        value => value,
    };
    for (dimensions, initial) in [
        (&mut style.size, BlockSizeValue::Auto),
        (&mut style.min_size, BlockSizeValue::Auto),
        (&mut style.max_size, BlockSizeValue::None),
    ] {
        dimensions.width = without_keyword(dimensions.width, initial);
        dimensions.height = without_keyword(dimensions.height, initial);
    }
    style.establishes_bfc = true;
    style.shrink_to_fit = false;
    style.float = FloatSide::None;
    style.clear = ClearSide::None;
    // Positioning moves the box after this layout sizes it.
    style.position = crate::BlockPosition::Static;
    // The ratio has already sized the item when both axes are known.
    if known.inline.is_some() && known.block.is_some() {
        style.aspect_ratio = None;
    }
    style
}
