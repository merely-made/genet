use taffy::style::AlignItemsKeyword;
use taffy::{Dimension, LengthPercentageAuto, RequestedAxis};

use super::block_children::BackendEdges;
use super::block_layout::known_block_is_definite;
use super::sizes::{AxisBasis, NO_CONTENT, UsedEdges};
use super::*;

type Sizes = crate::BlockDimensions<BlockSizeValue>;

pub(super) fn set_along<T>(size: &mut taffy::Size<T>, horizontal: bool, value: T) {
    if horizontal {
        size.width = value;
    } else {
        size.height = value;
    }
}

pub(in crate::taffy_adapter) fn in_columns(container: &AlgorithmNode) -> bool {
    matches!(
        container.style.flex_direction,
        taffy::FlexDirection::Column | taffy::FlexDirection::ColumnReverse
    )
}

fn main_axis(container: &AlgorithmNode) -> RequestedAxis {
    if in_columns(container) {
        RequestedAxis::Vertical
    } else {
        RequestedAxis::Horizontal
    }
}

impl AlgorithmRun<'_> {
    pub(super) fn is_asked_along_flex_line(
        &self,
        item: AlgorithmNodeId,
        axis: RequestedAxis,
    ) -> Option<bool> {
        let container = self.tree.nodes[item.index()].parent?;
        let container = &self.tree.nodes[container.index()];
        (container.kind == AlgorithmKind::Flex).then(|| main_axis(container) == axis)
    }

    pub(super) fn lines_wrap_across(&self, container: AlgorithmNodeId, horizontal: bool) -> bool {
        let container = &self.tree.nodes[container.index()];
        container.kind == AlgorithmKind::Flex
            && container.style.flex_wrap != taffy::FlexWrap::NoWrap
            && in_columns(container) == horizontal
    }

    pub(super) fn settle_items(
        &mut self,
        container: AlgorithmNodeId,
        inputs: &LayoutInput,
    ) -> Vec<(AlgorithmNodeId, BackendEdges)> {
        let node = &self.tree.nodes[container.index()];
        let in_columns = in_columns(node);
        let in_one_line = node.style.flex_wrap == taffy::FlexWrap::NoWrap;
        let flow = node.block_style.flow;
        let inner = self.definite_inner_size(container, inputs);
        let basis = logical_optional_size(flow, inner).inline;
        self.tree.nodes[container.index()].item_basis = inner;
        let mut authored = Vec::new();
        for index in 0..self.tree.nodes[container.index()].children.len() {
            let item = self.tree.nodes[container.index()].children[index];
            if self.tree.nodes[item.index()].block_style.is_out_of_flow() {
                continue;
            }
            let style = self.tree.nodes[item.index()].block_style;
            let mut edges = self.used_edges(item, basis.unwrap_or(0.0));
            let fills_line = style.size.along(in_columns) == BlockSizeValue::Stretch
                && edges.close_margins(in_columns);
            if fills_line || !flow.is_horizontal() {
                authored.push((item, self.settle_backend_edges(item, &edges)));
            }
            for horizontal in [true, false] {
                self.settle_least_share(item, horizontal, inner);
                if style.stretches(horizontal) {
                    self.stretch_item(item, &edges, horizontal, in_columns == horizontal, inner);
                }
            }
            let horizontal = style.flow.is_horizontal();
            let inline_is_cross = in_columns == horizontal;
            let keyword = |size: Sizes, horizontal| size.along(horizontal).is_keyword();
            let limited = |horizontal| {
                keyword(style.min_size, horizontal) || keyword(style.max_size, horizontal)
            };
            if limited(horizontal)
                || (inline_is_cross && (keyword(style.size, horizontal) || limited(!horizontal)))
            {
                let known = logical_optional_size(style.flow, inner).block;
                self.settle_item(container, item, inline_is_cross, inputs, known);
            }
            let fills = match style.size.along(!horizontal) {
                BlockSizeValue::Stretch => true,
                BlockSizeValue::Auto => {
                    let line = logical_optional_size(style.flow, inner).block;
                    line.filter(|_| in_one_line).is_some()
                        && self.stretches(container, item, &edges, !horizontal)
                },
                _ => false,
            };
            if !inline_is_cross && !fills && style.is_limited_by_content(!horizontal) {
                let lowered = &mut self.tree.nodes[item.index()].style;
                set_along(&mut lowered.size, !horizontal, Dimension::max_content());
                let unlimited = LengthPercentageAuto::auto();
                set_along(&mut lowered.min_size, !horizontal, unlimited);
                set_along(&mut lowered.max_size, !horizontal, unlimited);
            }
        }
        authored
    }

    fn definite_inner_size(
        &self,
        container: AlgorithmNodeId,
        inputs: &LayoutInput,
    ) -> PhysicalOptionalSize {
        let style = self.tree.nodes[container.index()].block_style;
        let flow = style.flow;
        let parent = PhysicalOptionalSize::from_taffy(inputs.parent_size);
        let around = logical_optional_size(style.containing_flow, parent).inline;
        let edges = self.used_edges(container, around.unwrap_or(0.0));
        let known = PhysicalOptionalSize::from_taffy(inputs.known_dimensions);
        let along = |horizontal| {
            let (known, own, cross) = if horizontal {
                (known.width, parent.width, parent.height)
            } else {
                (known.height, parent.height, parent.width)
            };
            let in_blocks = horizontal != flow.is_horizontal();
            let known = known.filter(|_| !in_blocks || known_block_is_definite(flow, inputs));
            let size = known.or_else(|| {
                let axis = AxisBasis {
                    horizontal,
                    own,
                    cross,
                    known_cross: None,
                };
                let extents = self.asked_extents(container, axis, &edges, inputs);
                extents.percentage_basis()
            });
            size.map(|size| (size - edges.inside(horizontal)).max(0.0))
        };
        PhysicalOptionalSize {
            width: along(true),
            height: along(false),
        }
    }

    fn settle_least_share(
        &mut self,
        item: AlgorithmNodeId,
        horizontal: bool,
        inner: PhysicalOptionalSize,
    ) {
        let node = &mut self.tree.nodes[item.index()];
        let BlockSizeValue::Length(least) = node.block_style.min_size.along(horizontal) else {
            return;
        };
        if !least.has_percentage() || node.block_style.has_nonlinear_lengths {
            return;
        }
        let basis = if horizontal {
            inner.width
        } else {
            inner.height
        };
        let least = basis.map_or(0.0, |basis| least.resolve(basis).max(0.0));
        let least = LengthPercentageAuto::length(least);
        set_along(&mut node.style.min_size, horizontal, least);
    }

    fn stretch_item(
        &mut self,
        item: AlgorithmNodeId,
        edges: &UsedEdges,
        horizontal: bool,
        is_across: bool,
        inner: PhysicalOptionalSize,
    ) {
        let axis = AxisBasis {
            horizontal,
            own: if horizontal {
                inner.width
            } else {
                inner.height
            },
            cross: None,
            known_cross: None,
        };
        let extents = self.extents(item, axis, edges);
        let sizes = extents.border_boxes(0.0, NO_CONTENT);
        let node = &mut self.tree.nodes[item.index()];
        let style = node.block_style;
        let inset = match style.box_sizing {
            BlockBoxSizing::ContentBox => extents.padding_border,
            BlockBoxSizing::BorderBox => 0.0,
        };
        let [size, minimum, maximum] = sizes.map(|size| size.map(|size| (size - inset).max(0.0)));
        let limit = |size: Option<f32>| {
            size.map_or_else(LengthPercentageAuto::auto, LengthPercentageAuto::length)
        };
        let stretches = |sizes: Sizes| sizes.along(horizontal) == BlockSizeValue::Stretch;
        if stretches(style.size) {
            let size = size
                .filter(|_| !is_across)
                .map_or_else(Dimension::stretch, Dimension::length);
            set_along(&mut node.style.size, horizontal, size);
        }
        if stretches(style.min_size) {
            set_along(&mut node.style.min_size, horizontal, limit(minimum));
        }
        if stretches(style.max_size) {
            set_along(&mut node.style.max_size, horizontal, limit(maximum));
        }
    }

    pub(super) fn with_item_basis(
        &self,
        item: AlgorithmNodeId,
        mut inputs: LayoutInput,
    ) -> LayoutInput {
        let node = &self.tree.nodes[item.index()];
        let style = node.block_style;
        let container = node.parent.map(|parent| &self.tree.nodes[parent.index()]);
        if let Some(container) = container.filter(|node| node.kind == AlgorithmKind::Flex) {
            if style.aspect_ratio.is_some() && in_columns(container) == style.flow.is_horizontal() {
                let is_definite = &mut inputs.known_dimensions_are_definite;
                set_along(is_definite, !in_columns(container), true);
            }
            if is_content_sizing_mode(inputs.sizing_mode) && inputs.axis == main_axis(container) {
                let in_rows = !in_columns(container);
                let (known, around) = if in_rows {
                    (
                        &mut inputs.known_dimensions.height,
                        inputs.parent_size.height,
                    )
                } else {
                    (&mut inputs.known_dimensions.width, inputs.parent_size.width)
                };
                let is_stretched = node.block_style.size.along(!in_rows) == BlockSizeValue::Auto
                    && container.style.flex_wrap == taffy::FlexWrap::NoWrap;
                *known = known.filter(|_| is_stretched && around.is_some());
            }
            let taffy::Size { width, height } = &mut inputs.parent_size;
            let basis = container.item_basis;
            if container.block_style.flow.is_horizontal() {
                *width = width.or(basis.width);
                *height = height.and(basis.height);
            } else {
                *height = height.or(basis.height);
                *width = width.and(basis.width);
            }
        }
        inputs
    }

    fn settle_item(
        &mut self,
        container: AlgorithmNodeId,
        item: AlgorithmNodeId,
        inline_is_cross: bool,
        inputs: &LayoutInput,
        known_block: Option<f32>,
    ) {
        let around = self.tree.nodes[container.index()].block_style;
        let style = self.tree.nodes[item.index()].block_style;
        let flow = style.flow;
        let horizontal = flow.is_horizontal();
        let parent = PhysicalOptionalSize::from_taffy(inputs.parent_size);
        let basis = logical_optional_size(around.containing_flow, parent).inline;
        let around_edges = self.used_edges(container, basis.unwrap_or(0.0));
        let inner = |known: Option<f32>, available: taffy::AvailableSpace, horizontal| {
            let outer = known.or(available.into_option());
            outer.map(|outer| (outer - around_edges.inside(horizontal)).max(0.0))
        };
        let inner = PhysicalOptionalSize {
            width: inner(
                inputs.known_dimensions.width,
                inputs.available_space.width,
                true,
            ),
            height: inner(
                inputs.known_dimensions.height,
                inputs.available_space.height,
                false,
            ),
        };
        let basis = logical_optional_size(around.flow, inner).inline;
        let edges = self.used_edges(item, basis.unwrap_or(0.0));
        let space = logical_optional_size(flow, inner);
        let axis = AxisBasis {
            horizontal,
            own: space.inline,
            cross: space.block,
            known_cross: None,
        };
        let extents = self.extents(item, axis, &edges);
        let content_basis = self.content_basis(item, known_block, &edges);
        let content = self.own_content_sizes(item, content_basis, &extents);
        let room = space.inline.map_or(f32::INFINITY, |inline| {
            (inline - edges.outside(horizontal) - extents.padding_border).max(0.0)
        });
        let settled = extents.border_boxes(room, content);
        self.write_item_sizes(
            item,
            &edges,
            horizontal,
            [
                settled[0].filter(|_| inline_is_cross),
                settled[1],
                settled[2],
            ],
        );
        let limits = [style.min_size, style.max_size];
        if inline_is_cross
            && limits
                .iter()
                .any(|size| size.along(!horizontal).is_keyword())
        {
            let fills = room.is_finite() && self.stretches(container, item, &edges, horizontal);
            let inline = Some(extents.used(room, fills, content));
            let block = Some(self.content_block_size(item, inline, None, inner));
            self.write_item_sizes(item, &edges, !horizontal, [None, block, block]);
        }
    }

    pub(super) fn stretches(
        &self,
        container: AlgorithmNodeId,
        item: AlgorithmNodeId,
        edges: &UsedEdges,
        horizontal: bool,
    ) -> bool {
        let sides = if horizontal {
            [edges.margin.left, edges.margin.right]
        } else {
            [edges.margin.top, edges.margin.bottom]
        };
        let own = self.tree.nodes[item.index()].style.align_self;
        let alignment = own.unwrap_or(self.tree.nodes[container.index()].style.align_items);
        sides.iter().all(Option::is_some)
            && matches!(
                alignment.keyword,
                AlignItemsKeyword::Normal | AlignItemsKeyword::Stretch
            )
    }

    fn write_item_sizes(
        &mut self,
        item: AlgorithmNodeId,
        edges: &UsedEdges,
        horizontal: bool,
        [size, minimum, maximum]: [Option<f32>; 3],
    ) {
        let node = &mut self.tree.nodes[item.index()];
        let inset = match node.block_style.box_sizing {
            BlockBoxSizing::ContentBox => edges.inside(horizontal),
            BlockBoxSizing::BorderBox => 0.0,
        };
        let written = |value: Sizes, size: Option<f32>| {
            size.filter(|_| value.along(horizontal).is_keyword())
                .map(|size| (size - inset).max(0.0))
        };
        if let Some(size) = written(node.block_style.size, size) {
            set_along(&mut node.style.size, horizontal, Dimension::length(size));
        }
        if let Some(size) = written(node.block_style.min_size, minimum) {
            let size = LengthPercentageAuto::length(size);
            set_along(&mut node.style.min_size, horizontal, size);
        }
        if let Some(size) = written(node.block_style.max_size, maximum) {
            let size = LengthPercentageAuto::length(size);
            set_along(&mut node.style.max_size, horizontal, size);
        }
    }
}
