use taffy::{Dimension, FlexWrap, LayoutPartialTree, LengthPercentageAuto};

use super::content_sizes::ordered;
use super::flex_items::in_columns;
use super::sizes::{AxisBasis, NO_CONTENT, UsedEdges};
use super::*;

#[derive(Clone, Copy, Default)]
struct Widths {
    sum: f32,
    widest: f32,
    items: usize,
}

impl Widths {
    fn add(&mut self, size: f32, gap: f32) {
        self.sum += if self.items > 0 { size + gap } else { size };
        self.widest = self.widest.max(size);
        self.items += 1;
    }
}

fn holding(size: f32, inside: f32) -> f32 {
    let short = size - ((size + inside) - inside);
    if short > 0.0 {
        size + short * 2.0
    } else {
        size
    }
}

impl AlgorithmRun<'_> {
    pub(super) fn flex_content_sizes(
        &mut self,
        id: AlgorithmNodeId,
        basis: Option<f32>,
    ) -> IntrinsicSizes {
        let node = &self.tree.nodes[id.index()];
        let flow = node.block_style.flow;
        let horizontal = flow.is_horizontal();
        let along_lines = in_columns(node) != horizontal;
        let wraps = node.style.flex_wrap != FlexWrap::NoWrap;
        let gap = if horizontal {
            node.style.gap.width
        } else {
            node.style.gap.height
        };
        let gap = Dimension::from(LengthPercentageAuto::from(gap));
        let gap = self.length(gap, Some(0.0)).unwrap_or(0.0);
        let children = self.tree.nodes[id.index()].children.clone();
        let [mut min_content, mut max_content] = [Widths::default(); 2];
        for item in children {
            let node = &self.tree.nodes[item.index()];
            if node.block_style.is_out_of_flow() || node.kind == AlgorithmKind::Hidden {
                continue;
            }
            let size = if along_lines {
                self.contribution_along_line(id, item, basis)
            } else {
                self.contribution(item, flow, basis)
            };
            let (left, right) = self.line_margins(item, flow);
            min_content.add(size.min_content + (left + right), gap);
            max_content.add(size.max_content + (left + right), gap);
        }
        let inside = self.used_edges(id, 0.0).inside(horizontal);
        let holding = |size| holding(size, inside);
        match (along_lines, wraps) {
            (true, false) => ordered(min_content.sum, max_content.sum),
            (true, true) => ordered(holding(min_content.widest), holding(max_content.sum)),
            (false, false) => ordered(min_content.widest, max_content.widest),
            (false, true) => {
                let space = AlgorithmAvailableSpace::MaxContent;
                ordered(
                    min_content.widest,
                    self.backend_content_size(id, basis, space),
                )
            },
        }
    }

    fn contribution_along_line(
        &mut self,
        container: AlgorithmNodeId,
        item: AlgorithmNodeId,
        basis: Option<f32>,
    ) -> IntrinsicSizes {
        let flow = self.tree.nodes[container.index()].block_style.flow;
        let horizontal = flow.is_horizontal();
        let edges = self.used_edges(item, 0.0);
        let cross = basis.and_then(|basis| self.stretched_size(container, item, basis, &edges));
        let size = match cross {
            Some(_) => self.contribution_beside(item, flow, basis, cross),
            None => self.contribution(item, flow, basis),
        };
        let node = &self.tree.nodes[item.index()];
        let (grows, shrinks) = (node.style.flex_grow > 0.0, node.style.flex_shrink > 0.0);
        let inside = edges.inside(horizontal);
        let Some(base) = self
            .length(node.style.flex_basis, None)
            .map(|size| specified_outer_size(size, inside, node.block_style.box_sizing))
        else {
            return size;
        };
        let is_stuck = |size: f32| (!shrinks && base > size) || (!grows && base < size);
        if !is_stuck(size.min_content) && !is_stuck(size.max_content) {
            return size;
        }
        let axis = AxisBasis {
            horizontal,
            own: None,
            cross: basis,
            known_cross: cross,
        };
        let extents = self.extents(item, axis, &edges);
        let content = if extents.limits_follow_content() {
            self.content_extent(item, flow)
        } else {
            NO_CONTENT
        };
        let least = if extents.content_is_least() {
            let least = self.automatic_minimum(item, flow, basis, cross);
            let caps = [extents.definite(), extents.definite_limits().end];
            caps.into_iter().flatten().fold(least, f32::min)
        } else {
            0.0
        };
        let base = extents.limited(base, f32::INFINITY, content).max(least);
        let settled = |size| if is_stuck(size) { base } else { size };
        ordered(settled(size.min_content), settled(size.max_content))
    }

    fn stretched_size(
        &self,
        container: AlgorithmNodeId,
        item: AlgorithmNodeId,
        basis: f32,
        edges: &UsedEdges,
    ) -> Option<f32> {
        let node = &self.tree.nodes[container.index()];
        let across = !node.block_style.flow.is_horizontal();
        let is_automatic =
            self.tree.nodes[item.index()].block_style.size.along(across) == BlockSizeValue::Auto;
        if node.style.flex_wrap != FlexWrap::NoWrap
            || !is_automatic
            || !self.stretches(container, item, edges, across)
        {
            return None;
        }
        let axis = AxisBasis {
            horizontal: across,
            own: Some(basis),
            cross: None,
            known_cross: None,
        };
        let size = (basis - edges.outside(across)).max(0.0);
        let extents = self.extents(item, axis, edges);
        Some(extents.limited(size, basis, NO_CONTENT))
    }

    fn automatic_minimum(
        &mut self,
        item: AlgorithmNodeId,
        flow: FlowAxes,
        basis: Option<f32>,
        cross: Option<f32>,
    ) -> f32 {
        let logical = |block| {
            let size = LogicalOptionalSize {
                inline: None,
                block,
            };
            physical_optional_size(flow, size).into_taffy()
        };
        let output = self.compute_child_layout(
            item.into_taffy(),
            LayoutInput {
                run_mode: RunMode::ComputeSize,
                sizing_mode: SizingMode::ContentSizeForAutomaticMinimum,
                axis: inline_axis(flow),
                known_dimensions: logical(cross),
                known_dimensions_are_definite: DEFINITE,
                parent_size: logical(basis),
                available_space: physical_available_size(
                    flow,
                    AlgorithmSize::new(
                        AlgorithmAvailableSpace::MinContent,
                        AlgorithmAvailableSpace::MaxContent,
                    ),
                ),
                vertical_margins_are_collapsible: taffy::Line::FALSE,
            },
        );
        flow.logical_size(border_box_size(&output)).inline
    }
}
